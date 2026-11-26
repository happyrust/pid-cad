//! 原图里没被识别用掉的图形：罐体轮廓、说明、引线这些，照原样按普通线条和文字带进 `.pid`。
//!
//! 图框和标题栏：原图自己画了的照样带，模板自带的那套拿掉，页面就是原图的图纸；原图没画的用模板的
//! （[`SheetBorder`]）。原图里看不见的（图层关着、冻结、不打印）不带；已经写成符号、管线的不再带一遍。
//! 文字由 [`super::sheet_layout::LabelWriter`] 写，这里只管线条和“哪些算图框”。

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::TAU;

use document::entities::BoundaryEdge;
use document::types::LineWeight;
use document::{Document, EntityType, Handle};
use pid_parse::parsers::sheet_records::{decode_iglines, decode_iglinestrings};
use pid_parse::{build_normalized_geometry, PidPackage};
use serde::Serialize;

use super::sheet_layout::{
    insert_box, placed, rectangle_of, LabelWriter, Rect, SheetLayout, SourceLetter, SourcePaper,
};
use crate::io::pid_write::styles::LINE_WIDTH_MIN_MM;
use crate::io::pid_write::{
    drop_template_frame, AddedLineSpec, AddedPolylineSpec, LineLook, PidWriteIncrements,
};

/// 一条折线。
pub(super) type Stroke = Vec<(f64, f64)>;

/// 一条折线最多写这么多个点，再长的拆开写。读图的一方认到一万个点。
const MAX_STROKE_POINTS: usize = 2000;

/// 顺着管线走：和管线的夹角的正弦不到这么多，约 6 度。交叉的、只搭一头的不算。
const ALONG_SIN: f64 = 0.1;
/// 查一段线有没有顺着管线走，沿线最多取这么多个点。
const OFF_RUN_STEPS: usize = 4096;
/// 一段直线上有一截顺着管线走的，剩下没顺着的各截里不到这么多倍“贴着”距离长的不带。贴着距离是半毫米，这就是 2 毫米。
const OFF_RUN_MIN: f64 = 4.0;
/// 两条线写进 `.pid` 的线宽差在这以内算一样粗，毫米。
const SAME_WIDTH_MM: f64 = 0.02;

fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn inside(rect: Rect, p: (f64, f64), slack: f64) -> bool {
    p.0 >= rect.0 - slack && p.0 <= rect.2 + slack && p.1 >= rect.1 - slack && p.1 <= rect.3 + slack
}

fn area(rect: Rect) -> f64 {
    (rect.2 - rect.0).max(0.0) * (rect.3 - rect.1).max(0.0)
}

/// 一段圆弧化成的折线。`sweep` 带正负，正的是逆时针。
pub(super) fn arc_stroke(center: (f64, f64), radius: f64, from: f64, sweep: f64) -> Stroke {
    let steps = ((sweep.abs() / (TAU / 48.0)).ceil() as usize).max(1);
    (0..=steps)
        .map(|k| {
            let angle = from + sweep * (k as f64) / (steps as f64);
            (
                center.0 + radius * angle.cos(),
                center.1 + radius * angle.sin(),
            )
        })
        .collect()
}

/// 多段线上带凸度的一段化成点，不含起点。
pub(super) fn bulge_points(a: (f64, f64), b: (f64, f64), bulge: f64, out: &mut Stroke) {
    if bulge.abs() < 1e-9 {
        out.push(b);
        return;
    }
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let k = (1.0 - bulge * bulge) / (4.0 * bulge);
    let center = ((a.0 + b.0) * 0.5 - dy * k, (a.1 + b.1) * 0.5 + dx * k);
    let radius = distance(a, center);
    let from = (a.1 - center.1).atan2(a.0 - center.0);
    let arc = arc_stroke(center, radius, from, 4.0 * bulge.atan());
    out.extend(arc.into_iter().skip(1));
}

/// 原图上这个实体看不看得见：自己没被隐藏，所在的图层开着、没冻结、要打印。
pub(super) fn is_shown(doc: &Document, entity: &EntityType) -> bool {
    let common = entity.common();
    if common.invisible {
        return false;
    }
    // Defpoints 是 AutoCAD 放标注定义点的图层，从不打印
    if common.layer.eq_ignore_ascii_case("Defpoints") {
        return false;
    }
    doc.layers
        .get(&common.layer)
        .is_none_or(|layer| layer.is_visible() && layer.is_plottable)
}

/// 没记线宽的线按这么宽画，毫米：AutoCAD 的默认线宽。
const DEFAULT_WEIGHT_MM: f64 = 0.25;

/// 原图上一条线的样子。多段线的宽度和虚线各段的长度是图纸单位，写进 `.pid` 时再按版面的比例换成毫米。
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct SourceLook {
    /// 实体或图层记的线宽，毫米。没记（用默认线宽）是空。
    pub weight_mm: Option<f64>,
    /// 多段线自己的宽度，图纸单位。没有是 0。
    pub width: f64,
    /// 虚线：一划一空交替的长度，图纸单位，从划起，已经乘上线型比例。实线是空的。
    pub dash: Vec<f64>,
    /// 是不是一块实心图形的替身：填充的边界，或者一头粗一头细的多段线（实心的箭头）的中线。
    /// 原图上那里画的不是线。
    pub fill: bool,
}

impl SourceLook {
    /// 写进 `.pid` 的样子。`mm_per_unit` 是原图的一个图纸单位在页面上有几毫米。
    /// 多段线有宽度的按宽度画，没有的按线宽画；记的线宽是 0（最细）的按最细的线画。颜色不带，都是黑的。
    pub(super) fn written(&self, mm_per_unit: f64) -> LineLook {
        let width_mm = if self.width > 0.0 {
            self.width * mm_per_unit
        } else {
            self.weight_mm.unwrap_or(DEFAULT_WEIGHT_MM)
        };
        LineLook {
            width_mm: Some(width_mm.max(LINE_WIDTH_MIN_MM)),
            dash_mm: self.dash.iter().map(|part| part * mm_per_unit).collect(),
            colour: None,
        }
    }
}

/// 外层块引用交给块里实体的东西：块里“随块”的线宽和虚线，块引用所在的图层（块里画在 0 层的实体跟着它），
/// 和累计的放大倍数（多段线的宽度、虚线各段的长度跟着放大）。
#[derive(Debug, Clone)]
pub(super) struct Outer<'a> {
    weight_mm: Option<f64>,
    dash: Vec<f64>,
    layer: Option<&'a str>,
    scale: f64,
}

impl Outer<'_> {
    /// 模型空间里的实体：外面没有块引用。
    pub(super) const TOP: Outer<'static> = Outer {
        weight_mm: None,
        dash: Vec::new(),
        layer: None,
        scale: 1.0,
    };
}

/// 一种线型的虚线图案：一划一空交替的长度，图纸单位，从划起。实线、图上没有的线型、从空起头的图案返回空。
/// `scale` 是这个实体的线型比例；全图的线型比例在这里乘。
fn dashes_of(doc: &Document, name: &str, scale: f64) -> Vec<f64> {
    let scale = scale * doc.header.linetype_scale;
    // 线型表按名字查不分大小写
    let linetype = doc.line_types.get(name);
    let Some(linetype) = linetype.filter(|_| scale.is_finite() && scale > 0.0) else {
        return Vec::new();
    };
    // 划和点是画的，空是不画的。连着的画的并成一段，连着的空也并成一段（线型里嵌的形和字不带）
    let mut parts: Vec<f64> = Vec::new();
    for element in &linetype.elements {
        let drawn = element.length >= 0.0;
        let length = element.length.abs() * scale;
        if drawn == (parts.len() % 2 == 0) {
            parts.push(length);
        } else if let Some(last) = parts.last_mut() {
            *last += length;
        } else {
            return Vec::new();
        }
    }
    // 以划收尾的：下一个周期的头一划紧接着它，并进头一划
    if parts.len() % 2 == 1 {
        let tail = parts.pop().unwrap_or(0.0);
        if let Some(first) = parts.first_mut() {
            *first += tail;
        }
    }
    parts
}

/// 整条一样宽的宽度：各段起止宽度都是同一个正数才算，没有宽度、一头粗一头细的是 0。
fn even_width(widths: impl Iterator<Item = (f64, f64)>) -> f64 {
    let mut width: Option<f64> = None;
    for (start, end) in widths {
        let uneven = start <= 0.0
            || (start - end).abs() > 1e-9
            || width.is_some_and(|known| (known - start).abs() > 1e-9);
        if uneven {
            return 0.0;
        }
        width = Some(start);
    }
    width.unwrap_or(0.0)
}

/// 多段线各段的起止宽度，图纸单位。不闭合的多段线，最后一个顶点后面没有线段，它记的宽度不算。
/// 老式多段线的顶点没记宽度的，用多段线记的默认宽度。不是多段线返回空。
fn segment_widths(entity: &EntityType) -> Vec<(f64, f64)> {
    match entity {
        EntityType::LwPolyline(pl) if pl.constant_width > 0.0 => {
            vec![(pl.constant_width, pl.constant_width)]
        }
        EntityType::LwPolyline(pl) => {
            let segments =
                pl.vertices.len() - usize::from(!pl.is_closed && !pl.vertices.is_empty());
            pl.vertices
                .iter()
                .take(segments)
                .map(|vertex| (vertex.start_width, vertex.end_width))
                .collect()
        }
        EntityType::Polyline2D(pl) => {
            let closed = pl.flags.is_closed();
            let segments = pl.vertices.len() - usize::from(!closed && !pl.vertices.is_empty());
            pl.vertices
                .iter()
                .take(segments)
                .map(|vertex| {
                    if vertex.start_width > 0.0 || vertex.end_width > 0.0 {
                        (vertex.start_width, vertex.end_width)
                    } else {
                        (pl.start_width, pl.end_width)
                    }
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// 一个实体算在哪个图层上：块里画在 0 层的实体跟着块引用所在的图层。
fn layer_of<'a>(entity: &'a EntityType, outer: &Outer<'a>) -> &'a str {
    let own = entity.common().layer.as_str();
    match outer.layer {
        Some(of_insert) if own == "0" => of_insert,
        _ => own,
    }
}

/// 一个实体的样子：线宽、多段线的宽度、虚线。实体自己没说的（随层、随块）按图层、按外层块引用的来。
fn look_of(doc: &Document, entity: &EntityType, outer: &Outer<'_>) -> SourceLook {
    let common = entity.common();
    let layer = doc.layers.get(layer_of(entity, outer));
    let weight_mm = match common.line_weight {
        LineWeight::ByLayer => layer.and_then(|layer| layer.line_weight.millimeters()),
        LineWeight::ByBlock => outer.weight_mm,
        stated => stated.millimeters(),
    };
    let named = common.linetype.trim();
    let own_scale = if common.linetype_scale > 0.0 {
        common.linetype_scale
    } else {
        1.0
    };
    let scale = own_scale * outer.scale;
    let dash = if named.is_empty() || named.eq_ignore_ascii_case("ByLayer") {
        layer.map_or_else(Vec::new, |layer| dashes_of(doc, &layer.line_type, scale))
    } else if named.eq_ignore_ascii_case("ByBlock") {
        outer.dash.clone()
    } else {
        dashes_of(doc, named, scale)
    };
    let widths = segment_widths(entity);
    let width = even_width(widths.iter().copied());
    // 填充的线型管的是里面的图案，它的边界原图上没有线；一头粗一头细的多段线是个实心的箭头，带进去的只是
    // 它的中线。这两样带进去的都是实线
    let tapered = width == 0.0 && widths.iter().any(|(start, end)| *start > 0.0 || *end > 0.0);
    let fill = tapered || matches!(entity, EntityType::Hatch(_));
    SourceLook {
        weight_mm,
        width: width * outer.scale,
        dash: if fill { Vec::new() } else { dash },
        fill,
    }
}

/// 原图一个实体画出来的线，图纸单位。块引用展开到块里看得见的实体；填充只算它的边界。
/// 不会化成线的实体（标注、样条等）记到 `unknown` 里。
pub(super) fn entity_strokes(
    doc: &Document,
    entity: &EntityType,
    depth: usize,
    out: &mut Vec<Stroke>,
    unknown: &mut usize,
) {
    let mut drawn = Vec::new();
    entity_drawn(doc, entity, depth, &Outer::TOP, &mut drawn, unknown);
    out.extend(drawn.into_iter().map(|(stroke, _)| stroke));
}

/// 和 [`entity_strokes`] 一样，每条线连同它的样子。`outer` 是外层块引用交下来的东西，模型空间里的实体给
/// [`Outer::TOP`]。
pub(super) fn entity_drawn(
    doc: &Document,
    entity: &EntityType,
    depth: usize,
    outer: &Outer<'_>,
    out: &mut Vec<(Stroke, SourceLook)>,
    unknown: &mut usize,
) {
    let look = look_of(doc, entity, outer);
    let EntityType::Insert(insert) = entity else {
        let mut strokes = Vec::new();
        plain_strokes(entity, &mut strokes, unknown);
        out.extend(strokes.into_iter().map(|stroke| (stroke, look.clone())));
        return;
    };
    if depth >= 4 {
        return;
    }
    let Some(record) = doc.block_records.get(&insert.block_name) else {
        return;
    };
    let base = (record.base_point.x, record.base_point.y);
    let within = Outer {
        weight_mm: look.weight_mm,
        dash: look.dash,
        layer: Some(layer_of(entity, outer)),
        scale: outer.scale * insert.x_scale().abs().max(insert.y_scale().abs()),
    };
    let mut inner = Vec::new();
    for member in doc.entities_in_block(&insert.block_name) {
        if is_shown(doc, member) {
            entity_drawn(doc, member, depth + 1, &within, &mut inner, unknown);
        }
    }
    // 块里一段接一段画的线接成一条折线：签名、徽标这样的块是成千上万段小线拼的，一段一个对象
    // 会把图纸的编号占满。画出来的线一根不多一根不少
    for (stroke, look) in chained(inner) {
        let placed_stroke = stroke.into_iter().map(|p| placed(p, base, insert));
        out.push((placed_stroke.collect(), look));
    }
}

/// 一个不是块引用的实体画出来的线，图纸单位。块引用在 [`entity_drawn`] 里展开。
fn plain_strokes(entity: &EntityType, out: &mut Vec<Stroke>, unknown: &mut usize) {
    match entity {
        EntityType::Line(line) => {
            out.push(vec![(line.start.x, line.start.y), (line.end.x, line.end.y)]);
        }
        EntityType::Circle(circle) => {
            out.push(arc_stroke(
                (circle.center.x, circle.center.y),
                circle.radius.abs(),
                0.0,
                TAU,
            ));
        }
        EntityType::Arc(arc) => {
            let mut sweep = (arc.end_angle - arc.start_angle).rem_euclid(TAU);
            if sweep == 0.0 {
                sweep = TAU;
            }
            out.push(arc_stroke(
                (arc.center.x, arc.center.y),
                arc.radius.abs(),
                arc.start_angle,
                sweep,
            ));
        }
        EntityType::Ellipse(ellipse) => {
            let (mx, my) = (ellipse.major_axis.x, ellipse.major_axis.y);
            let (nx, ny) = (
                -my * ellipse.minor_axis_ratio,
                mx * ellipse.minor_axis_ratio,
            );
            let mut sweep = (ellipse.end_parameter - ellipse.start_parameter).rem_euclid(TAU);
            if sweep == 0.0 {
                sweep = TAU;
            }
            let steps = ((sweep / (TAU / 48.0)).ceil() as usize).max(1);
            out.push(
                (0..=steps)
                    .map(|k| {
                        let t = ellipse.start_parameter + sweep * (k as f64) / (steps as f64);
                        (
                            ellipse.center.x + mx * t.cos() + nx * t.sin(),
                            ellipse.center.y + my * t.cos() + ny * t.sin(),
                        )
                    })
                    .collect(),
            );
        }
        EntityType::LwPolyline(pl) => {
            let Some(first) = pl.vertices.first() else {
                return;
            };
            let start = (first.location.x, first.location.y);
            let mut stroke = vec![start];
            for pair in pl.vertices.windows(2) {
                bulge_points(
                    (pair[0].location.x, pair[0].location.y),
                    (pair[1].location.x, pair[1].location.y),
                    pair[0].bulge,
                    &mut stroke,
                );
            }
            if pl.is_closed && pl.vertices.len() > 2 {
                let last = &pl.vertices[pl.vertices.len() - 1];
                bulge_points(
                    (last.location.x, last.location.y),
                    start,
                    last.bulge,
                    &mut stroke,
                );
            }
            out.push(stroke);
        }
        EntityType::Polyline2D(pl) => {
            let Some(first) = pl.vertices.first() else {
                return;
            };
            let start = (first.location.x, first.location.y);
            let mut stroke = vec![start];
            for pair in pl.vertices.windows(2) {
                bulge_points(
                    (pair[0].location.x, pair[0].location.y),
                    (pair[1].location.x, pair[1].location.y),
                    pair[0].bulge,
                    &mut stroke,
                );
            }
            if pl.flags.is_closed() && pl.vertices.len() > 2 {
                let last = &pl.vertices[pl.vertices.len() - 1];
                bulge_points(
                    (last.location.x, last.location.y),
                    start,
                    last.bulge,
                    &mut stroke,
                );
            }
            out.push(stroke);
        }
        EntityType::Insert(_) => {}
        // 填充只带边界：实心的箭头带进去是空心的。一条条边首尾相接的接成一圈
        EntityType::Hatch(hatch) => {
            for path in &hatch.paths {
                let mut ring: Stroke = Vec::new();
                for edge in &path.edges {
                    let piece: Stroke = match edge {
                        BoundaryEdge::Line(line) => {
                            vec![(line.start.x, line.start.y), (line.end.x, line.end.y)]
                        }
                        BoundaryEdge::CircularArc(arc) => {
                            let mut span = (arc.end_angle - arc.start_angle).rem_euclid(TAU);
                            if span == 0.0 {
                                span = TAU;
                            }
                            let center = (arc.center.x, arc.center.y);
                            if arc.counter_clockwise {
                                arc_stroke(center, arc.radius.abs(), arc.start_angle, span)
                            } else {
                                // 顺时针的边按负角存：从 -start 顺时针走到 -end
                                arc_stroke(center, arc.radius.abs(), -arc.start_angle, -span)
                            }
                        }
                        BoundaryEdge::Polyline(pl) => {
                            let Some(first) = pl.vertices.first() else {
                                continue;
                            };
                            // 顶点的 z 是凸度
                            let mut stroke = vec![(first.x, first.y)];
                            for pair in pl.vertices.windows(2) {
                                bulge_points(
                                    (pair[0].x, pair[0].y),
                                    (pair[1].x, pair[1].y),
                                    pair[0].z,
                                    &mut stroke,
                                );
                            }
                            if pl.is_closed && pl.vertices.len() > 2 {
                                let last = &pl.vertices[pl.vertices.len() - 1];
                                bulge_points(
                                    (last.x, last.y),
                                    (first.x, first.y),
                                    last.z,
                                    &mut stroke,
                                );
                            }
                            stroke
                        }
                        // 椭圆弧、样条的边不带
                        BoundaryEdge::EllipticArc(_) | BoundaryEdge::Spline(_) => {
                            *unknown += 1;
                            continue;
                        }
                    };
                    if ring
                        .last()
                        .is_some_and(|last| distance(*last, piece[0]) <= 1e-6)
                    {
                        ring.extend(piece.into_iter().skip(1));
                    } else {
                        if ring.len() >= 2 {
                            out.push(std::mem::take(&mut ring));
                        }
                        ring = piece;
                    }
                }
                if ring.len() >= 2 {
                    out.push(ring);
                }
            }
        }
        // 文字另外写；这几种本来就不画线
        EntityType::Text(_)
        | EntityType::MText(_)
        | EntityType::AttributeDefinition(_)
        | EntityType::AttributeEntity(_)
        | EntityType::Block(_)
        | EntityType::BlockEnd(_)
        | EntityType::Seqend(_)
        | EntityType::Point(_)
        | EntityType::Viewport(_) => {}
        _ => *unknown += 1,
    }
}

/// 把一段接一段画的线接成折线：后一条的起点（或者终点）正好是前一条的终点就接上去，次序不变。
/// 接起来的折线不超过 [`MAX_STROKE_POINTS`] 个点。
fn chained(strokes: Vec<(Stroke, SourceLook)>) -> Vec<(Stroke, SourceLook)> {
    let mut out: Vec<(Stroke, SourceLook)> = Vec::new();
    for (stroke, look) in strokes {
        let joined = out.last_mut().is_some_and(|(run, drawn)| {
            let (Some(&tail), Some(&first), Some(&last)) =
                (run.last(), stroke.first(), stroke.last())
            else {
                return false;
            };
            // 样子不一样的不接：一条折线只有一种粗细、一种虚实
            if *drawn != look || stroke.len() < 2 || run.len() + stroke.len() > MAX_STROKE_POINTS {
                return false;
            }
            if tail == first {
                run.extend(stroke.iter().skip(1));
                true
            } else if tail == last {
                run.extend(stroke.iter().rev().skip(1));
                true
            } else {
                false
            }
        });
        if !joined {
            out.push((stroke, look));
        }
    }
    out
}

fn distance_to_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let len2 = vx * vx + vy * vy;
    if len2 <= 1e-18 {
        return distance(p, a);
    }
    let t = (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / len2).clamp(0.0, 1.0);
    distance(p, (a.0 + t * vx, a.1 + t * vy))
}

/// 一段直线的两个端点。
type Span = ((f64, f64), (f64, f64));

/// 线段挨不挨得着 `low`、`high` 围的这块地方，四边各放宽 `slack`。
fn reaches(span: &Span, low: (f64, f64), high: (f64, f64), slack: f64) -> bool {
    let (p, q) = *span;
    p.0.max(q.0) >= low.0 - slack
        && p.0.min(q.0) <= high.0 + slack
        && p.1.max(q.1) >= low.1 - slack
        && p.1.min(q.1) <= high.1 + slack
}

/// 点 `p` 是不是贴在线段的边上：离线段所在的直线不到 `slack`，垂足又落在线段里。只挨着线段的端点、
/// 垂足落在延长线上的不算：那里线段并没有画到。
fn beside(p: (f64, f64), span: &Span, slack: f64) -> bool {
    let (a, b) = *span;
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let len2 = vx * vx + vy * vy;
    if len2 <= 0.0 {
        return false;
    }
    let t = ((p.0 - a.0) * vx + (p.1 - a.1) * vy) / len2;
    // 正好在端点上的点，垂足会因为舍入落到线段外面一丝
    (-1e-6..=1.0 + 1e-6).contains(&t) && distance(p, (a.0 + t * vx, a.1 + t * vy)) <= slack
}

/// 这条线是不是画在管线上：各个折点都贴着某条管线。
pub(super) fn lies_on_runs(stroke: &[(f64, f64)], runs: &[Span], slack: f64) -> bool {
    !stroke.is_empty()
        && stroke.iter().all(|p| {
            runs.iter()
                .any(|(a, b)| distance_to_segment(*p, *a, *b) <= slack)
        })
}

/// 线段落在矩形里的那一截，用参数表示：点是 `a + t·(b - a)`，`t` 从 `.0` 到 `.1`。不进矩形的返回空。
fn span_inside(a: (f64, f64), b: (f64, f64), rect: Rect) -> Option<(f64, f64)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for (step, room) in [
        (-dx, a.0 - rect.0),
        (dx, rect.2 - a.0),
        (-dy, a.1 - rect.1),
        (dy, rect.3 - a.1),
    ] {
        if step == 0.0 {
            if room < 0.0 {
                return None;
            }
        } else if step < 0.0 {
            from = from.max(room / step);
        } else {
            to = to.min(room / step);
        }
    }
    (from <= to).then_some((from, to))
}

/// 这行字是不是一张表的表头：设备材料表、设备一览表、管口表这些。字间的空格不算。
fn heads_a_table(text: &str) -> bool {
    let squeezed: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    squeezed.chars().count() <= 10
        && squeezed.ends_with('表')
        && ["设备", "材料", "管口", "明细", "一览", "仪表", "阀门"]
            .iter()
            .any(|kind| squeezed.contains(kind))
}

/// 横平竖直的一段线，连同画它的实体和图层。图框和标题栏就是这样的线画的。
#[derive(Debug, Clone, Copy)]
struct Rule {
    low: (f64, f64),
    high: (f64, f64),
    handle: u64,
    layer: usize,
}

impl Rule {
    /// 两点连成的线段是横平竖直的就记下来，不是的返回空。
    fn between(
        a: (f64, f64),
        b: (f64, f64),
        slack: f64,
        handle: u64,
        layer: usize,
    ) -> Option<Self> {
        let (dx, dy) = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
        (dx.min(dy) <= 0.1 * slack && dx.max(dy) > slack).then_some(Self {
            low: (a.0.min(b.0), a.1.min(b.1)),
            high: (a.0.max(b.0), a.1.max(b.1)),
            handle,
            layer,
        })
    }

    fn length(&self) -> f64 {
        (self.high.0 - self.low.0).max(self.high.1 - self.low.1)
    }

    fn lies_flat(&self) -> bool {
        self.high.0 - self.low.0 >= self.high.1 - self.low.1
    }

    /// 两段线碰着：相交，或者一段的端点落在另一段上。
    fn touches(&self, other: &Rule, slack: f64) -> bool {
        self.low.0 - slack <= other.high.0
            && other.low.0 - slack <= self.high.0
            && self.low.1 - slack <= other.high.1
            && other.low.1 - slack <= self.high.1
    }
}

/// 原图的图框：图框线、图框块、标题栏，连同它们占的地方。导出的图纸用模板自带的图框和标题栏时，
/// 这些不带进 `.pid`；用原图的时照样带（[`Frame::carry`]）。
#[derive(Debug, Clone)]
pub(super) struct Frame {
    /// 图纸的边。
    sheet: Rect,
    /// 内框：图画在它里面。没找到内框时就是图纸的边。
    inner: Rect,
    /// 画图框、标题栏的实体。
    members: BTreeSet<u64>,
    /// 标题栏占的地方。
    title_block: Option<Rect>,
    /// 多近算贴着，图纸单位。
    slack: f64,
    /// 原图上画没画图框：有盖住整张图纸的图框块或矩形，或者四边都有贴着纸边、通长的图框线。
    /// 只有一两根贴着纸边的长线不算：那可能是沿着图边走的管线。
    drawn: bool,
    /// 图框和标题栏也照样带进 `.pid`。这时没有哪个实体、哪块地方算图框的：图纸上画的都带，只有画到
    /// 图纸外面的裁掉。
    carried: bool,
}

impl Frame {
    pub(super) fn of(doc: &Document, paper: &SourcePaper) -> Self {
        let sheet = paper.rect;
        let slack = 0.5 * paper.upm;
        let mut frame = Self {
            sheet,
            inner: sheet,
            members: BTreeSet::new(),
            title_block: None,
            slack,
            drawn: false,
            carried: false,
        };
        if !paper.framed {
            return frame;
        }
        let (w, h) = (sheet.2 - sheet.0, sheet.3 - sheet.1);
        // 盖住整张图纸、又不比图纸大多少的，是图框
        let spans_sheet = |rect: Rect| {
            let shared = (
                rect.0.max(sheet.0),
                rect.1.max(sheet.1),
                rect.2.min(sheet.2),
                rect.3.min(sheet.3),
            );
            area(shared) >= 0.8 * area(sheet) && area(rect) <= 1.3 * area(sheet)
        };

        // 图上横平竖直的线段，图框块里的也算
        let mut layers: Vec<&str> = Vec::new();
        let mut rules: Vec<Rule> = Vec::new();
        let mut strokes = Vec::new();
        let mut unknown = 0;
        for entity in doc.model_space_entities() {
            if !is_shown(doc, entity) {
                continue;
            }
            let handle = entity.common().handle.value();
            let whole = match entity {
                EntityType::Insert(insert) => insert_box(doc, insert, 0).is_some_and(spans_sheet),
                EntityType::LwPolyline(pl) => rectangle_of(pl).is_some_and(spans_sheet),
                _ => false,
            };
            if whole {
                frame.members.insert(handle);
                frame.drawn = true;
            }
            let name = entity.common().layer.as_str();
            let layer = layers
                .iter()
                .position(|known| *known == name)
                .unwrap_or_else(|| {
                    layers.push(name);
                    layers.len() - 1
                });
            strokes.clear();
            entity_strokes(doc, entity, 0, &mut strokes, &mut unknown);
            for stroke in &strokes {
                rules.extend(
                    stroke
                        .windows(2)
                        .filter_map(|pair| Rule::between(pair[0], pair[1], slack, handle, layer)),
                );
            }
        }
        // 表头的字：贴着标题栏往上长的表（设备表、材料表）靠它认出来
        let headings: Vec<(f64, f64)> = doc
            .model_space_entities()
            .filter(|entity| is_shown(doc, entity))
            .filter_map(|entity| match entity {
                EntityType::Text(text) if heads_a_table(&text.value) => {
                    Some((text.insertion_point.x, text.insertion_point.y))
                }
                EntityType::MText(text) if heads_a_table(&text.value) => {
                    Some((text.insertion_point.x, text.insertion_point.y))
                }
                _ => None,
            })
            .collect();

        let (on_border, ringed) = frame.find_inner(&rules, (w, h));
        frame.drawn |= ringed;
        // 整条都是图框线的实体（一根直线、一个矩形）算图框
        let mut drawn_by: BTreeMap<u64, (usize, usize)> = BTreeMap::new();
        for (index, rule) in rules.iter().enumerate() {
            let count = drawn_by.entry(rule.handle).or_default();
            count.0 += 1;
            if on_border.contains(&index) {
                count.1 += 1;
            }
        }
        for (handle, (all, border)) in drawn_by {
            let straight = doc
                .get_entity(Handle::new(handle))
                .is_some_and(|entity| !matches!(entity, EntityType::Insert(_)));
            if straight && all == border {
                frame.members.insert(handle);
            }
        }

        frame.find_title_block(&rules, &on_border, (w, h), &headings);
        frame
    }

    /// 模板页面自己的图框和标题栏，页面毫米。原图没画标题栏（图框块是空的）时，标题栏里的字
    /// 散在图上，靠模板标题栏占的地方把它们挑出来。
    pub(super) fn of_template(seed: &PidPackage, page_mm: (f64, f64)) -> Self {
        let slack = 0.5;
        let on_page = |p: (f64, f64)| (p.0 * 1000.0, p.1 * 1000.0);
        let mut rules: Vec<Rule> = Vec::new();
        for (path, raw) in &seed.streams {
            // 模板的图框画在嵌在图纸里的图框文档（/JSite<N>/Sheet<M>）里，读图时原样画到页面上
            if !path
                .rsplit('/')
                .next()
                .is_some_and(|leaf| leaf.starts_with("Sheet"))
            {
                continue;
            }
            for line in decode_iglines(&raw.data) {
                rules.extend(Rule::between(
                    on_page(line.start),
                    on_page(line.end),
                    slack,
                    0,
                    0,
                ));
            }
            for string in decode_iglinestrings(&raw.data) {
                rules.extend(string.vertices.windows(2).filter_map(|pair| {
                    Rule::between(on_page(pair[0]), on_page(pair[1]), slack, 0, 0)
                }));
            }
        }
        let sheet = (0.0, 0.0, page_mm.0, page_mm.1);
        let mut frame = Self {
            sheet,
            inner: sheet,
            members: BTreeSet::new(),
            title_block: None,
            slack,
            drawn: false,
            carried: false,
        };
        let (on_border, ringed) = frame.find_inner(&rules, page_mm);
        frame.drawn = ringed;
        frame.find_title_block(&rules, &on_border, page_mm, &[]);
        frame
    }

    /// 内框：贴着纸边、几乎和图纸一样长的线里，最靠里的四条。返回哪些线段是图框线，和四边是不是都有。
    fn find_inner(&mut self, rules: &[Rule], size: (f64, f64)) -> (BTreeSet<usize>, bool) {
        let (w, h) = size;
        let (sheet, slack) = (self.sheet, self.slack);
        let near = (0.08 * w, 0.08 * h);
        let mut on_border = BTreeSet::new();
        // 下、上、左、右四边有没有图框线
        let mut sides = [false; 4];
        for (index, rule) in rules.iter().enumerate() {
            if rule.lies_flat() {
                if rule.length() < 0.8 * w {
                    continue;
                }
                let y = rule.low.1;
                if y >= sheet.1 - slack && y - sheet.1 <= near.1 {
                    self.inner.1 = self.inner.1.max(y);
                    on_border.insert(index);
                    sides[0] = true;
                } else if y <= sheet.3 + slack && sheet.3 - y <= near.1 {
                    self.inner.3 = self.inner.3.min(y);
                    on_border.insert(index);
                    sides[1] = true;
                }
            } else {
                if rule.length() < 0.8 * h {
                    continue;
                }
                let x = rule.low.0;
                if x >= sheet.0 - slack && x - sheet.0 <= near.0 {
                    self.inner.0 = self.inner.0.max(x);
                    on_border.insert(index);
                    sides[2] = true;
                } else if x <= sheet.2 + slack && sheet.2 - x <= near.0 {
                    self.inner.2 = self.inner.2.min(x);
                    on_border.insert(index);
                    sides[3] = true;
                }
            }
        }
        (on_border, sides.iter().all(|side| *side))
    }

    /// 标题栏：从内框下边的右段站起来的竖线出发，沿同一些图层上横平竖直的线连出去的那一片格子。
    /// 只在图纸右下角的范围里找；格子没到内框右边的不算。贴着标题栏往上长的表（设备材料表）
    /// 不算标题栏：画在别的图层上的连不过去；同一个图层的，从表头那行字（`headings`）
    /// 下面那条通长的横线往上都留下。
    fn find_title_block(
        &mut self,
        rules: &[Rule],
        on_border: &BTreeSet<usize>,
        size: (f64, f64),
        headings: &[(f64, f64)],
    ) {
        let (w, h) = size;
        let slack = self.slack;
        let inner = self.inner;
        let zone = (inner.2 - 0.45 * w, inner.1, inner.2, inner.1 + 0.6 * h);
        let in_zone: Vec<usize> = (0..rules.len())
            .filter(|index| {
                !on_border.contains(index)
                    && inside(zone, rules[*index].low, slack)
                    && inside(zone, rules[*index].high, slack)
            })
            .collect();
        let mut taken: BTreeSet<usize> = in_zone
            .iter()
            .copied()
            .filter(|index| {
                let rule = &rules[*index];
                !rule.lies_flat() && (rule.low.1 - inner.1).abs() <= slack
            })
            .collect();
        if taken.is_empty() {
            return;
        }
        let layers: BTreeSet<usize> = taken.iter().map(|index| rules[*index].layer).collect();
        let mut queue: Vec<usize> = taken.iter().copied().collect();
        while let Some(from) = queue.pop() {
            for &index in &in_zone {
                if !taken.contains(&index)
                    && layers.contains(&rules[index].layer)
                    && rules[index].touches(&rules[from], slack)
                {
                    taken.insert(index);
                    queue.push(index);
                }
            }
        }
        let mut extent: Option<Rect> = None;
        for index in &taken {
            let rule = &rules[*index];
            extent = Some(match extent {
                None => (rule.low.0, rule.low.1, rule.high.0, rule.high.1),
                Some((x0, y0, x1, y1)) => (
                    x0.min(rule.low.0),
                    y0.min(rule.low.1),
                    x1.max(rule.high.0),
                    y1.max(rule.high.1),
                ),
            });
        }
        let Some(mut extent) = extent else {
            return;
        };
        if (extent.2 - inner.2).abs() > 2.0 * slack {
            return;
        }
        let heading = headings
            .iter()
            .filter(|p| inside(extent, **p, slack))
            .map(|p| p.1)
            .fold(f64::INFINITY, f64::min);
        if heading.is_finite() {
            let across = 0.8 * (extent.2 - extent.0);
            let cut = taken
                .iter()
                .map(|index| &rules[*index])
                .filter(|rule| rule.lies_flat() && rule.length() >= across && rule.low.1 < heading)
                .map(|rule| rule.low.1)
                .fold(f64::NEG_INFINITY, f64::max);
            if cut > extent.1 + slack {
                // 分界的那条横线归表：标题栏只到它下面一点
                extent.3 = cut - slack;
            }
        }
        self.title_block = Some(extent);
    }

    /// 原图上画没画图框：有盖住整张图纸的图框块或矩形，或者四边都有图框线。图纸范围是从文件头读来的、
    /// 图框块是空的那种图没有。
    pub(super) fn is_drawn(&self) -> bool {
        self.drawn
    }

    /// 图框和标题栏也照样带进 `.pid`：导出的图纸用原图的图框、模板自带的图框拿掉的时候。
    pub(super) fn carry(&mut self) {
        self.carried = true;
    }

    /// 图框和标题栏是不是照样带进 `.pid`。
    pub(super) fn is_carried(&self) -> bool {
        self.carried
    }

    /// 裁线的界线：线留在第一个矩形里面、第二个矩形（标题栏）外面的部分。
    /// 画在标题栏边上的线也算标题栏的，留一点余量免得差一丝没裁到。
    /// 图框也带的时候，界线是图纸的边，没有标题栏这块不带的地方。
    fn bounds(&self) -> (Rect, Option<Rect>) {
        let slack = self.slack;
        if self.carried {
            let sheet = self.sheet;
            let within = (
                sheet.0 - slack,
                sheet.1 - slack,
                sheet.2 + slack,
                sheet.3 + slack,
            );
            return (within, None);
        }
        let within = (
            self.inner.0 - slack,
            self.inner.1 - slack,
            self.inner.2 + slack,
            self.inner.3 + slack,
        );
        let edge = 0.1 * slack;
        let panel = self.title_block.map(|panel| {
            (
                panel.0 - edge,
                panel.1 - edge,
                panel.2 + edge,
                panel.3 + edge,
            )
        });
        (within, panel)
    }

    /// 画在这个点上的线带不带：在内框里面、又不在标题栏里的带。和 [`Self::trim`] 是同一条界线。
    pub(super) fn keeps(&self, p: (f64, f64)) -> bool {
        let (within, panel) = self.bounds();
        inside(within, p, 0.0) && !panel.is_some_and(|panel| inside(panel, p, 0.0))
    }

    /// 一条线里不在图框自己地方的部分：内框外面的、标题栏里面的（连标题栏的边）都裁掉，
    /// 剩下的可能断成几条。
    pub(super) fn trim(&self, stroke: &[(f64, f64)]) -> Vec<Stroke> {
        let slack = self.slack;
        let (within, panel) = self.bounds();
        let mut out: Vec<Stroke> = Vec::new();
        let mut open: Stroke = Vec::new();
        let mut keep = |a: (f64, f64), b: (f64, f64), open: &mut Stroke| {
            if distance(a, b) <= 1e-9 {
                return;
            }
            if open.last().is_some_and(|last| distance(*last, a) <= 1e-9) {
                open.push(b);
            } else {
                if open.len() >= 2 {
                    out.push(std::mem::take(open));
                }
                *open = vec![a, b];
            }
        };
        for pair in stroke.windows(2) {
            let along = |a: (f64, f64), b: (f64, f64), t: f64| {
                (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
            };
            // 先留内框里面的一截
            let Some((from, to)) = span_inside(pair[0], pair[1], within) else {
                continue;
            };
            let (a, b) = (along(pair[0], pair[1], from), along(pair[0], pair[1], to));
            // 再去掉标题栏里面的一截；裁完剩下不到半毫米的碎段不要
            match panel.and_then(|panel| span_inside(a, b, panel)) {
                None => keep(a, b, &mut open),
                Some((enter, leave)) => {
                    let (before, after) = (along(a, b, enter), along(a, b, leave));
                    if distance(a, before) > slack {
                        keep(a, before, &mut open);
                    }
                    if distance(after, b) > slack {
                        keep(after, b, &mut open);
                    }
                }
            }
        }
        if open.len() >= 2 {
            out.push(open);
        }
        out
    }

    /// 这个实体是不是图框、标题栏的一部分，不带进 `.pid` 的。图框也带的时候没有这样的实体。
    pub(super) fn draws(&self, handle: u64) -> bool {
        !self.carried && self.members.contains(&handle)
    }

    /// 这个点是不是落在图框自己的地方：标题栏里，或者内框外面的边条上。图框也带的时候，只有图纸外面算。
    pub(super) fn holds(&self, p: (f64, f64)) -> bool {
        if self.carried {
            return !inside(self.sheet, p, self.slack);
        }
        self.in_own_area(p)
    }

    /// 这个点是不是在图框占的地方：标题栏里，或者内框外面。图框带不带都一样。
    fn in_own_area(&self, p: (f64, f64)) -> bool {
        !inside(self.inner, p, self.slack)
            || self
                .title_block
                .is_some_and(|panel| inside(panel, p, self.slack))
    }

    /// 这条线是不是图框自己的：画它的实体是图框线、图框块，或者它整条画在图框占的地方。图框带不带都一样。
    fn owns(&self, handle: u64, stroke: &[(f64, f64)]) -> bool {
        self.members.contains(&handle) || stroke.iter().all(|p| self.in_own_area(*p))
    }

    /// 这个点在不在图纸上。
    pub(super) fn on_sheet(&self, p: (f64, f64)) -> bool {
        let margin = 0.005 * (self.sheet.2 - self.sheet.0);
        inside(self.sheet, p, margin)
    }
}

/// 导出的图纸上，图框和标题栏用谁的，页面多大。
pub(super) struct SheetBorder {
    /// 原图的图框。用原图的图框时它是照样带进去的（[`Frame::is_carried`]）。
    pub frame: Frame,
    /// 页面的宽高，毫米。
    pub page_mm: (f64, f64),
}

impl SheetBorder {
    /// 定下来，并把种子包改成那样。
    ///
    /// 原图自己画了图框、图纸又像一张图纸那么大的：模板自带的图框从种子包里拿掉，原图的图框和标题栏照样带进来，
    /// 页面就是原图的图纸，加长的图幅也是（[`SourcePaper::own_page_mm`]）。别的图（没画图框的、图框块是空的、
    /// 大得不像图纸的、种子包里的图框拿不干净的）还用模板的图框和图幅，原图的图框不带。
    ///
    /// 要在往种子包里写东西、给新对象排编号之前调。
    pub(super) fn settle(doc: &Document, paper: &SourcePaper, seed: &mut PidPackage) -> Self {
        let mut frame = Frame::of(doc, paper);
        let template_page = build_normalized_geometry(&seed.parsed)
            .page_dimensions_mm
            .unwrap_or((841.0, 594.0));
        if let Some(page_mm) = paper.own_page_mm().filter(|_| frame.is_drawn()) {
            match drop_template_frame(seed) {
                Ok(_) => {
                    frame.carry();
                    return Self { frame, page_mm };
                }
                Err(why) => {
                    log::warn!("the template's border frame stays on the sheet: {why}");
                }
            }
        }
        Self {
            frame,
            page_mm: template_page,
        }
    }

    /// 写进 `.pid` 的纸张：用原图的图框时是原图的图纸，否则不改种子包里的。
    pub(super) fn paper_mm(&self) -> Option<(f64, f64)> {
        self.frame.is_carried().then_some(self.page_mm)
    }
}

/// 原图上一个实体带不带进 `.pid`，不带的话是为什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fate {
    /// 照原样带进去。
    Carried,
    /// 原图里看不见。
    Hidden,
    /// 图框、标题栏，或者画在它们的地方。
    Frame,
    /// 不在图纸上。
    OffSheet,
    /// 已经写成符号或管线了。
    Used,
}

/// 没识别的图形带进去多少、哪些没带。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct LooseCensus {
    /// 带进去的线条（一条折线算一条）和文字。
    pub strokes: usize,
    pub texts: usize,
    /// 带进去的文字里，块引用画出来的（块里的文字、块引用带的属性）有多少。
    #[serde(default)]
    pub block_texts: usize,
    /// 原图上有没有认出标题栏。
    pub title_block_found: bool,
    /// 原图的图框和标题栏是不是照样带进去了（模板自带的图框拿掉，页面就是原图的图纸）。
    #[serde(default)]
    pub frame_carried: bool,
    /// 没带的实体：图框标题栏的、原图里看不见的、不在图纸上的。
    pub frame_entities: usize,
    pub hidden_entities: usize,
    pub off_sheet_entities: usize,
    /// 原图没画标题栏时，落在模板标题栏里、当作标题栏的字没带的文字。
    pub title_texts: usize,
    /// 化不成线的实体（填充、标注、样条等），没带。
    pub unsampled_entities: usize,
    /// 编号不够用、没带进去的线条和文字。
    pub no_room: usize,
}

/// 一条线写进 `.pid` 的笔：线宽（毫米）和是不是虚线。
type Pen = (f64, bool);

/// 原图里没被用掉、要照原样带进去的线条。
pub(super) struct LooseStrokes<'a> {
    doc: &'a Document,
    frame: &'a Frame,
    /// 已经写成符号的实体。
    used: &'a BTreeSet<u64>,
    /// 已经写进去的管线，一段一段，图纸单位。
    runs: Vec<Span>,
    /// 各条管线有几段，按给进来的次序。
    run_sizes: Vec<usize>,
    /// `runs` 里每一段是原图的哪个实体画的（[`Self::made_from`]），不知道是空。
    owners: Vec<Option<u64>>,
    /// `runs` 里每一段，画它的那个实体的样子。不知道是哪个实体、那个实体是块引用或者实心图形的替身，是空。
    own_looks: Vec<Option<SourceLook>>,
    /// 多近算画在管线上，图纸单位。
    on_run: f64,
    /// 原图的一个图纸单位在页面上有几毫米，比线的粗细用（[`Self::scaled`]）。
    mm_per_unit: f64,
    /// `runs` 里每一段定下来的样子和笔（[`Self::run_looks`]），走一遍原图定，只定一次。
    settled: OnceCell<Vec<Option<(SourceLook, Pen)>>>,
    /// 整张图要带的线（[`Self::drawn`]），只走一遍。
    walk: OnceCell<(Vec<(Stroke, SourceLook)>, LooseCensus)>,
}

impl<'a> LooseStrokes<'a> {
    /// `used` 是已经写成符号的实体，`runs` 是已经写进去的管线。
    pub(super) fn new(
        doc: &'a Document,
        paper: &SourcePaper,
        frame: &'a Frame,
        used: &'a BTreeSet<u64>,
        runs: &[Stroke],
    ) -> Self {
        let spans: Vec<Span> = runs
            .iter()
            .flat_map(|run| run.windows(2).map(|pair| (pair[0], pair[1])))
            .collect();
        Self {
            doc,
            frame,
            used,
            run_sizes: runs.iter().map(|run| run.len().saturating_sub(1)).collect(),
            owners: vec![None; spans.len()],
            own_looks: vec![None; spans.len()],
            runs: spans,
            on_run: 0.5 * paper.upm,
            mm_per_unit: 1.0 / paper.upm.max(1e-9),
            settled: OnceCell::new(),
            walk: OnceCell::new(),
        }
    }

    /// 原图画到页面上缩放过的：原图的一个图纸单位在页面上有 `mm_per_unit` 毫米。不说就按原图自己的毫米数。
    pub(super) fn scaled(mut self, mm_per_unit: f64) -> Self {
        self.mm_per_unit = mm_per_unit;
        self
    }

    /// 认管线时记下了各条管线的每一段是原图的哪个实体画的（`entities`，和给 [`Self::new`] 的管线一一对应，
    /// 一条管线一段一个，不知道的是空）：那一段照那个实体的样子画（[`Self::run_looks`]）。块引用和实心图形的替身
    /// （填充、实心箭头）的样子不算：块引用自己的样子不是里面那条线的，实心图形那里原图上没有线。
    pub(super) fn made_from(mut self, entities: &[Vec<Option<u64>>]) -> Self {
        let mut segments_of: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
        let mut first = 0;
        for (size, of_run) in self.run_sizes.iter().zip(entities) {
            for (segment, entity) in (first..first + size).zip(of_run) {
                self.owners[segment] = *entity;
                if let Some(handle) = entity {
                    segments_of.entry(*handle).or_default().push(segment);
                }
            }
            first += size;
        }
        if !segments_of.is_empty() {
            let doc = self.doc;
            for entity in doc.model_space_entities() {
                if matches!(entity, EntityType::Insert(_)) {
                    continue;
                }
                let Some(segments) = segments_of.get(&entity.common().handle.value()) else {
                    continue;
                };
                let look = look_of(doc, entity, &Outer::TOP);
                if look.fill {
                    continue;
                }
                for segment in segments {
                    self.own_looks[*segment] = Some(look.clone());
                }
            }
        }
        self
    }

    /// 各条管线（按给进来的次序）的每一段照谁的样子画，走一遍原图定下来：
    ///
    /// - 画这一段的那个实体自己顺着它走过的，照那个实体；
    /// - 那个实体带到了、却没有顺着这一段走的（这一段其实是别的线画的，记在了它名下；那个实体是实心箭头），
    ///   照头一条顺着这一段走的别的线；
    /// - 那个实体没带到的（写成了符号、算图框、原图里看不见），照记下的那个实体；
    /// - 不知道是哪个实体画的，照头一条顺着它走的线。
    ///
    /// 都没有的是空。实心图形的替身顺着走不算：那里原图上没有线。
    pub(super) fn run_looks(&self) -> Vec<Vec<Option<SourceLook>>> {
        let settled = self.settled();
        let mut first = 0;
        let mut out = Vec::with_capacity(self.run_sizes.len());
        for size in &self.run_sizes {
            let of_run = settled[first..first + size]
                .iter()
                .map(|look| look.as_ref().map(|(look, _)| look.clone()))
                .collect();
            out.push(of_run);
            first += size;
        }
        out
    }

    /// 一条这样的线写进 `.pid` 的笔。
    fn pen_of(&self, look: &SourceLook) -> Pen {
        let written = look.written(self.mm_per_unit);
        (written.pen_width_mm().unwrap_or(0.0), written.is_dashed())
    }

    /// `runs` 里每一段定下来的样子（[`Self::run_looks`] 的规则）和它的笔。
    fn settled(&self) -> &[Option<(SourceLook, Pen)>] {
        self.settled.get_or_init(|| {
            // 走一遍原图，看哪条线顺着哪一段走：`seen` 是画那一段的实体自己走过，`other` 是头一条顺着它走的
            // 别的线，`walked` 是带到的实体
            let count = self.runs.len();
            let mut seen = vec![false; count];
            let mut other: Vec<Option<SourceLook>> = vec![None; count];
            let mut walked: BTreeSet<u64> = BTreeSet::new();
            if count > 0 {
                for entity in self.doc.model_space_entities() {
                    if matches!(entity, EntityType::Insert(_)) {
                        continue;
                    }
                    let Ok(strokes) = self.strokes_of(entity, &mut 0) else {
                        continue;
                    };
                    let handle = entity.common().handle.value();
                    walked.insert(handle);
                    for (stroke, look) in strokes.iter().filter(|(_, look)| !look.fill) {
                        let _ = self.off_runs(stroke, &|_| true, |segment| {
                            if self.owners[segment] == Some(handle) {
                                seen[segment] = true;
                            } else if other[segment].is_none() {
                                other[segment] = Some(look.clone());
                            }
                        });
                    }
                }
            }
            (0..count)
                .map(|segment| {
                    let own = self.own_looks[segment].clone();
                    let absent = self.owners[segment].is_some_and(|owner| !walked.contains(&owner));
                    let look = if seen[segment] || absent {
                        own.or_else(|| other[segment].take())
                    } else {
                        other[segment].take().or(own)
                    };
                    look.map(|look| {
                        let pen = self.pen_of(&look);
                        (look, pen)
                    })
                })
                .collect()
        })
    }

    /// 第 `segment` 段管线把不把顺着它走的一条线收下、不再另带：管线不比它细，也不是管线是虚线而它是实线。
    /// 收不下的线照样带——原图上两条线叠着画，看到的是粗的、实的那条。画这一段的实体自己、还没有样子的管线，
    /// 都收下。`handle` 是画这条线的实体，`pen` 是这条线的笔。
    fn takes(&self, segment: usize, handle: u64, pen: Pen) -> bool {
        if self.owners[segment] == Some(handle) {
            return true;
        }
        let Some((_, (run_width, run_dashed))) = &self.settled()[segment] else {
            return true;
        };
        *run_width + SAME_WIDTH_MM >= pen.0 && (!*run_dashed || pen.1)
    }

    /// 一条线里没有顺着管线走的部分。
    ///
    /// 顺着管线走的部分已经另写成管线了，不再带一遍。没有哪一截顺着管线走的线原样返回：只有两头搭在管线上的
    /// （搭在两条管线之间的设备轮廓和连线、画在管线上的阀门）、和管线交叉的，都是这样。有一截顺着管线走的，
    /// 剩下的各截照样带：管线在符号那里断开、原图的线却是通长的，符号底下的那一截原图上看得见。只有和顺着管线的
    /// 那一截在同一段直线上、又不到 2 毫米长的零头不带（取点的误差，和管线在符号接口处的出入）。
    ///
    /// 顺着管线走：和管线的夹角不到约 6 度，又贴在管线的边上（[`beside`]）。接在管线端点上往外走的不算。
    ///
    /// `taken_by` 说哪几段管线收得下这条线（[`Self::takes`]），收不下的那几段当没有。这条线顺着哪一段管线走，
    /// 就拿那一段的序号叫 `along`，定各段管线的样子用（[`Self::settled`]）。
    fn off_runs(
        &self,
        stroke: &[(f64, f64)],
        taken_by: &dyn Fn(usize) -> bool,
        mut along: impl FnMut(usize),
    ) -> Vec<Stroke> {
        let slack = self.on_run;
        // 挨得着这条线的管线。一条也没有的（图上大多数线都是）不用一段一段看
        let mut low = (f64::INFINITY, f64::INFINITY);
        let mut high = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in stroke {
            low = (low.0.min(p.0), low.1.min(p.1));
            high = (high.0.max(p.0), high.1.max(p.1));
        }
        let close: Vec<(usize, &Span)> = self
            .runs
            .iter()
            .enumerate()
            .filter(|(segment, run)| reaches(run, low, high, slack) && taken_by(*segment))
            .collect();
        if close.is_empty() {
            return vec![stroke.to_vec()];
        }
        let mut pieces: Vec<Stroke> = Vec::new();
        let mut open: Stroke = Vec::new();
        let mut along_any = false;
        for pair in stroke.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let (ux, uy) = (b.0 - a.0, b.1 - a.1);
            let length = ux.hypot(uy);
            if length <= 0.0 {
                continue;
            }
            // 只和顺着这一段走、又挨得着它的管线比
            let low = (a.0.min(b.0), a.1.min(b.1));
            let high = (a.0.max(b.0), a.1.max(b.1));
            let near: Vec<(usize, &Span)> = close
                .iter()
                .copied()
                .filter(|(_, run)| {
                    let (p, q) = **run;
                    let (vx, vy) = (q.0 - p.0, q.1 - p.1);
                    let run_length = vx.hypot(vy);
                    run_length > 0.0
                        && reaches(run, low, high, slack)
                        && (ux * vy - uy * vx).abs() <= ALONG_SIN * length * run_length
                })
                .collect();
            let steps = if near.is_empty() {
                1
            } else {
                ((length / slack).ceil() as usize).clamp(1, OFF_RUN_STEPS)
            };
            let at = |k: usize| {
                if k == 0 {
                    a
                } else if k == steps {
                    b
                } else {
                    let t = k as f64 / steps as f64;
                    (a.0 + ux * t, a.1 + uy * t)
                }
            };
            let on_a_run = |p: (f64, f64)| near.iter().any(|(_, run)| beside(p, run, slack));
            // 相邻两个取点都贴着管线，中间这一小截才算顺着管线走。`start` 是正在走的、没顺着管线的一截从哪个取点起
            // 这一段上没顺着管线的各截：从第几个取点到第几个取点
            let mut off: Vec<(usize, usize)> = Vec::new();
            let mut along_here = false;
            let mut before = on_a_run(a);
            let mut start: Option<usize> = None;
            for k in 1..=steps {
                let here = on_a_run(at(k));
                if before && here {
                    along_here = true;
                    if let Some(from) = start.take() {
                        off.push((from, k - 1));
                    }
                    // 这一小截顺着哪几段管线走。两头都贴着同一段才算顺着那一段：只搭在它端点上的不算
                    let (from, to) = (at(k - 1), at(k));
                    for (segment, run) in &near {
                        if beside(from, run, slack) && beside(to, run, slack) {
                            along(*segment);
                        }
                    }
                } else if start.is_none() {
                    start = Some(k - 1);
                }
                before = here;
            }
            // 走到这一段的末尾还没顺上管线：接着看下一段
            if let Some(from) = start {
                off.push((from, steps));
            }
            along_any |= along_here;
            for (from, to) in off {
                let (from, to) = (at(from), at(to));
                // 和顺着管线的那一截在同一段直线上的零头，不带
                if along_here && distance(from, to) <= OFF_RUN_MIN * slack {
                    continue;
                }
                // 接着上一截画的接上去，不然另起一条
                if open.last() != Some(&from) {
                    if open.len() >= 2 {
                        pieces.push(std::mem::take(&mut open));
                    }
                    open = vec![from];
                }
                open.push(to);
            }
        }
        if open.len() >= 2 {
            pieces.push(open);
        }
        if !along_any {
            return vec![stroke.to_vec()];
        }
        pieces
    }

    /// 一个实体画出来的线，图纸单位；带不到的实体（原图里看不见、算图框、写成了符号）说明是哪一种。
    /// `unknown` 记化不成线的实体。
    fn strokes_of(
        &self,
        entity: &EntityType,
        unknown: &mut usize,
    ) -> Result<Vec<(Stroke, SourceLook)>, Fate> {
        let handle = entity.common().handle.value();
        if !is_shown(self.doc, entity) {
            return Err(Fate::Hidden);
        }
        if self.frame.draws(handle) {
            return Err(Fate::Frame);
        }
        if self.used.contains(&handle) {
            return Err(Fate::Used);
        }
        let mut strokes = Vec::new();
        entity_drawn(self.doc, entity, 0, &Outer::TOP, &mut strokes, unknown);
        strokes.retain(|(stroke, _)| stroke.iter().all(|p| p.0.is_finite() && p.1.is_finite()));
        Ok(strokes)
    }

    /// 一个实体带不带，连同它画出来、要带的线（图纸单位）。`unknown` 记化不成线的实体。
    pub(super) fn of(
        &self,
        entity: &EntityType,
        unknown: &mut usize,
    ) -> (Fate, Vec<(Stroke, SourceLook)>) {
        let mut strokes = match self.strokes_of(entity, unknown) {
            Ok(strokes) => strokes,
            Err(fate) => return (fate, Vec::new()),
        };
        if strokes.is_empty() {
            return (Fate::Carried, strokes);
        }
        if !matches!(entity, EntityType::Insert(_)) {
            let handle = entity.common().handle.value();
            // 顺着管线走的部分已经另写成管线了，不再带一遍。管线收不下的（比管线粗、管线是虚线而它是实线）照样带；
            // 实心图形的替身都算收得下，那里原图上没有线
            strokes = strokes
                .iter()
                .flat_map(|(stroke, look)| {
                    let pen = self.pen_of(look);
                    let taken_by = |segment: usize| look.fill || self.takes(segment, handle, pen);
                    let pieces = self.off_runs(stroke, &taken_by, |_| {});
                    pieces.into_iter().map(move |piece| (piece, look.clone()))
                })
                .collect();
            if strokes.is_empty() {
                return (Fate::Used, Vec::new());
            }
        }
        strokes.retain(|(stroke, _)| stroke.iter().any(|p| self.frame.on_sheet(*p)));
        if strokes.is_empty() {
            return (Fate::OffSheet, strokes);
        }
        // 画进标题栏、画到内框外面的部分裁掉
        let kept: Vec<(Stroke, SourceLook)> = strokes
            .iter()
            .flat_map(|(stroke, look)| {
                let pieces = self.frame.trim(stroke);
                pieces.into_iter().map(move |piece| (piece, look.clone()))
            })
            .collect();
        if kept.is_empty() {
            return (Fate::Frame, kept);
        }
        (Fate::Carried, kept)
    }

    /// 整张图要带的线，图纸单位，连同没带的各有多少。图框也带的时候，图框自己的线（图框线、标题栏里的）
    /// 排在后面：图纸的编号不够用时，先保住图上的东西。原图只走一遍，再调还是那一遍的结果。
    pub(super) fn drawn(&self) -> (&[(Stroke, SourceLook)], &LooseCensus) {
        let (strokes, census) = self.walk.get_or_init(|| self.walk_drawing());
        (strokes, census)
    }

    fn walk_drawing(&self) -> (Vec<(Stroke, SourceLook)>, LooseCensus) {
        let mut census = LooseCensus::default();
        let mut out = Vec::new();
        let mut border = Vec::new();
        for entity in self.doc.model_space_entities() {
            let (fate, strokes) = self.of(entity, &mut census.unsampled_entities);
            match fate {
                Fate::Carried if self.frame.carried => {
                    let handle = entity.common().handle.value();
                    for stroke in strokes {
                        if self.frame.owns(handle, &stroke.0) {
                            border.push(stroke);
                        } else {
                            out.push(stroke);
                        }
                    }
                }
                Fate::Carried => out.extend(strokes),
                Fate::Hidden => census.hidden_entities += 1,
                Fate::Frame => census.frame_entities += 1,
                Fate::OffSheet => census.off_sheet_entities += 1,
                Fate::Used => {}
            }
        }
        out.extend(border);
        (out, census)
    }

    /// [`Self::drawn`] 里的线，不要样子。
    #[cfg(test)]
    pub(super) fn all(&self) -> (Vec<Stroke>, LooseCensus) {
        let (drawn, census) = self.drawn();
        let strokes = drawn.iter().map(|(stroke, _)| stroke.clone()).collect();
        (strokes, census.clone())
    }
}

/// 图纸上的新对象从 `first` 起往后编号，编号 8192 个一段。已经有 `named` 个要编，这一段里还能再放多少个，
/// 留 64 个余量。带进来的普通线条和文字不跨段：图纸的编号段（模板的簇表里根对象表名下的）只有这一段，
/// 再往后是样式表的段。
pub(super) fn oid_room(first: u32, named: usize) -> usize {
    let last = first | 0x1FFF;
    ((last - first) as usize).saturating_sub(named + 64)
}

/// 把没识别的图形带进 `.pid`：文字交给 `labels` 照原图写，线条加进 `inc`。`template` 是模板
/// 页面自己的图框。`room` 是还放得下多少个新图形，放不下的不带，记在结果里。
/// 要在位号、线号都写完以后调。
pub(super) fn carry_loose(
    loose: &LooseStrokes<'_>,
    template: &Frame,
    layout: &SheetLayout,
    labels: &mut LabelWriter<'_>,
    inc: &mut PidWriteIncrements,
    line_style: u32,
    mut room: usize,
) -> LooseCensus {
    let frame = loose.frame;
    // 原图没画标题栏（图框块是空的）时，标题栏里的字散在图上：落在模板标题栏里的当作它们，不带。
    // 原图的图框照样带进来时没有这回事：模板的图框已经拿掉了
    let title_panel = template
        .title_block
        .filter(|_| !frame.carried && frame.title_block.is_none());
    let in_title =
        |at: (f64, f64)| title_panel.is_some_and(|panel| inside(panel, layout.map(at), 0.0));
    let on_drawing = |at: (f64, f64)| frame.on_sheet(at) && !frame.holds(at);
    // 块引用画出来的字跟着块引用走：块引用写成了符号、或者算图框不带的，它的字也不带
    let of_a_loose_block = |letter: &SourceLetter| {
        letter
            .within
            .is_some_and(|insert| !loose.used.contains(&insert) && !frame.draws(insert))
    };
    let title_texts = labels.unwritten(|letter| {
        letter.within.is_none() && on_drawing(letter.at) && in_title(letter.at)
    });
    let (own_texts, own_left_out) = labels.the_rest(
        |letter| {
            letter.within.is_none()
                && on_drawing(letter.at)
                && !in_title(letter.at)
                && !frame.draws(letter.handle)
        },
        room,
    );
    room -= own_texts;
    let (block_texts, block_left_out) = labels.the_rest(
        |letter| of_a_loose_block(letter) && on_drawing(letter.at) && !in_title(letter.at),
        room,
    );
    room -= block_texts;
    let (strokes, census) = loose.drawn();
    let mut census = census.clone();
    let mm_per_unit = layout.mm_per_unit();
    census.title_block_found = frame.title_block.is_some();
    census.frame_carried = frame.carried;
    census.title_texts = title_texts;
    census.texts = own_texts + block_texts;
    census.block_texts = block_texts;
    census.no_room = own_left_out + block_left_out;
    for (stroke, look) in strokes {
        let look = Some(look.written(mm_per_unit));
        for piece in page_strokes(stroke.iter().map(|p| layout.map(*p))) {
            if room == 0 {
                census.no_room += 1;
                continue;
            }
            room -= 1;
            census.strokes += 1;
            if let [start_mm, end_mm] = piece[..] {
                inc.lines.push(AddedLineSpec {
                    preferred_oid: None,
                    start_mm,
                    end_mm,
                    style_index: line_style,
                    look: look.clone(),
                });
            } else {
                inc.polylines.push(AddedPolylineSpec {
                    preferred_oid: None,
                    vertices_mm: piece,
                    style_index: line_style,
                    look: look.clone(),
                });
            }
        }
    }
    census
}

/// 一条线在页面上的各个点（毫米）：去掉挤在一起的点，太长的拆开。每段至少两个点。
pub(super) fn page_strokes(points: impl IntoIterator<Item = (f64, f64)>) -> Vec<Stroke> {
    let mut kept: Stroke = Vec::new();
    for point in points {
        if kept.last().is_none_or(|last| distance(*last, point) > 1e-3) {
            kept.push(point);
        }
    }
    if kept.len() < 2 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut rest = kept.as_slice();
    while rest.len() > MAX_STROKE_POINTS {
        out.push(rest[..MAX_STROKE_POINTS].to_vec());
        // 拆开的两段共用一个点，线不断
        rest = &rest[MAX_STROKE_POINTS - 1..];
    }
    if rest.len() >= 2 {
        out.push(rest.to_vec());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::sheet_layout::tests::{define_block, letter_in_block};
    use super::super::sheet_layout::Lettering;
    use super::*;
    use document::entities::{Circle, Insert, Line, LwPolyline, Text};
    use document::tables::layer::Layer;
    use document::types::{Vector2, Vector3};

    /// 画一根线，返回它的句柄。`layer` 为空就画在 0 层。
    fn add_line(doc: &mut Document, a: (f64, f64), b: (f64, f64), layer: &str) -> u64 {
        let mut line = Line::from_points(Vector3::new(a.0, a.1, 0.0), Vector3::new(b.0, b.1, 0.0));
        if !layer.is_empty() {
            line.common.layer = layer.to_string();
        }
        doc.add_entity(EntityType::Line(line)).unwrap().value()
    }

    /// 线的样子：线宽是实体自己记的，没记的随图层；多段线整条一样宽的按宽度，一头粗一头细的是实心箭头的替身；
    /// 虚线的图案乘上全图和实体的线型比例。
    /// 块里“随块”的线跟着块引用，块里画在 0 层的线跟着块引用所在的图层，宽度和虚线跟着块引用放大。
    #[test]
    fn a_line_looks_as_the_drawing_its_layer_and_the_block_reference_say() {
        use document::tables::linetype::{LineType, LineTypeElement};

        let mut doc = Document::new();
        doc.header.linetype_scale = 6.0;
        let mut hidden = LineType::new("HIDDEN");
        hidden.add_element(LineTypeElement::dash(0.25));
        hidden.add_element(LineTypeElement::space(0.125));
        doc.line_types.add(hidden).unwrap();
        // 点划线，收尾的那一划并进头一划
        let mut centre = LineType::new("CENTER");
        for element in [
            LineTypeElement::dash(1.0),
            LineTypeElement::space(0.25),
            LineTypeElement::dot(),
            LineTypeElement::space(0.25),
            LineTypeElement::dash(0.5),
        ] {
            centre.add_element(element);
        }
        doc.line_types.add(centre).unwrap();
        let mut pipes = Layer::new("PIPES");
        pipes.line_weight = LineWeight::Value(50);
        pipes.line_type = "hidden".to_string();
        doc.layers.add(pipes).unwrap();

        let look = |doc: &Document, handle: u64| {
            let entity = doc.get_entity(Handle::new(handle)).unwrap();
            let mut drawn = Vec::new();
            entity_drawn(doc, entity, 0, &Outer::TOP, &mut drawn, &mut 0);
            drawn
        };
        // 没记线宽、画在 0 层：默认线宽的实线
        let plain = add_line(&mut doc, (0.0, 0.0), (10.0, 0.0), "");
        assert_eq!(look(&doc, plain)[0].1, SourceLook::default());
        assert_eq!(look(&doc, plain)[0].1.written(1.0).width_mm, Some(0.25));
        // 随层：图层的线宽和线型（线型名不分大小写），图案乘全图的比例 6
        let on_layer = add_line(&mut doc, (0.0, 10.0), (10.0, 10.0), "PIPES");
        let by_layer = look(&doc, on_layer)[0].1.clone();
        assert_eq!(by_layer.weight_mm, Some(0.5));
        assert_eq!(by_layer.dash, vec![1.5, 0.75]);
        // 实体自己记的压过图层的；实体的线型比例再乘一道
        let mut own =
            Line::from_points(Vector3::new(0.0, 20.0, 0.0), Vector3::new(10.0, 20.0, 0.0));
        own.common.layer = "PIPES".to_string();
        own.common.line_weight = LineWeight::Value(0);
        own.common.linetype = "CENTER".to_string();
        own.common.linetype_scale = 0.5;
        let own = doc.add_entity(EntityType::Line(own)).unwrap().value();
        let stated = look(&doc, own)[0].1.clone();
        assert_eq!(stated.weight_mm, Some(0.0));
        assert_eq!(stated.dash, vec![4.5, 0.75, 0.0, 0.75]);
        // 记着 0 的按最细的线写；版面缩小一半，虚线跟着缩，线宽不跟
        let written = stated.written(0.5);
        assert_eq!(written.width_mm, Some(LINE_WIDTH_MIN_MM));
        assert_eq!(written.dash_mm, vec![2.25, 0.375, 0.0, 0.375]);
        // 多段线：整条一样宽的按宽度（图纸单位，跟着版面缩放），一头粗一头细的不算
        let mut wide =
            LwPolyline::from_points(vec![Vector2::new(0.0, 30.0), Vector2::new(10.0, 30.0)]);
        wide.constant_width = 0.7;
        let wide = doc
            .add_entity(EntityType::LwPolyline(wide))
            .unwrap()
            .value();
        assert_eq!(look(&doc, wide)[0].1.width, 0.7);
        assert!(!look(&doc, wide)[0].1.fill);
        assert_eq!(look(&doc, wide)[0].1.written(0.5).width_mm, Some(0.35));
        let mut arrow =
            LwPolyline::from_points(vec![Vector2::new(0.0, 40.0), Vector2::new(3.0, 40.0)]);
        arrow.vertices[0].start_width = 1.0;
        let arrow = doc
            .add_entity(EntityType::LwPolyline(arrow))
            .unwrap()
            .value();
        assert_eq!(look(&doc, arrow)[0].1.width, 0.0);
        // 那是个实心的箭头，带进去的只是它的中线
        assert!(look(&doc, arrow)[0].1.fill);

        // 块里一根画在 0 层、线宽“随块”的线：块引用放在 PIPES 层、放大两倍
        define_block(&mut doc, "SPOOL", (0.0, 0.0, 10.0, 0.0));
        let mut spool =
            Insert::new("SPOOL", Vector3::new(100.0, 100.0, 0.0)).with_scale(2.0, 2.0, 1.0);
        spool.common.layer = "PIPES".to_string();
        let spool = doc.add_entity(EntityType::Insert(spool)).unwrap().value();
        let inside = look(&doc, spool);
        assert_eq!(inside.len(), 1);
        assert_eq!(inside[0].0, vec![(100.0, 100.0), (120.0, 100.0)]);
        // 线宽跟块引用（它随层，0.5）；线型随层，跟块引用所在的图层，图案再放大两倍
        assert_eq!(inside[0].1.weight_mm, Some(0.5));
        assert_eq!(inside[0].1.dash, vec![3.0, 1.5]);
    }

    /// 没记是哪个实体画的管线，照顺着它走的那条原图线的样子画：粗的多段线写成管线还是粗的。没有原图线顺着的
    /// 管线没有样子。带进去的线各带各的样子。
    #[test]
    fn a_run_is_drawn_as_the_line_it_runs_along_and_loose_lines_keep_their_looks() {
        let mut doc = Document::new();
        let mut pipe =
            LwPolyline::from_points(vec![Vector2::new(100.0, 200.0), Vector2::new(500.0, 200.0)]);
        pipe.constant_width = 0.5;
        doc.add_entity(EntityType::LwPolyline(pipe)).unwrap();
        let mut thin = Line::from_points(
            Vector3::new(300.0, 200.0, 0.0),
            Vector3::new(300.0, 260.0, 0.0),
        );
        thin.common.line_weight = LineWeight::Value(13);
        doc.add_entity(EntityType::Line(thin)).unwrap();

        let paper = SourcePaper {
            rect: (0.0, 0.0, 841.0, 594.0),
            framed: false,
            upm: 1.0,
        };
        let frame = Frame::of(&doc, &paper);
        let used = BTreeSet::new();
        let runs = vec![
            vec![(100.0, 200.0), (300.0, 200.0)],
            vec![(300.0, 200.0), (500.0, 200.0)],
            vec![(600.0, 300.0), (700.0, 300.0)],
        ];
        let loose = LooseStrokes::new(&doc, &paper, &frame, &used, &runs);
        let (drawn, _) = loose.drawn();
        // 粗线整条顺着管线，不再带；细线照样带，带着它的线宽
        assert_eq!(drawn.len(), 1);
        assert_eq!(drawn[0].1.weight_mm, Some(0.13));
        // 没记是哪个实体画的管线，照顺着它走的那根粗线；只搭在管线端点上的细线不算；没有线顺着的没有样子
        let looks = loose.run_looks();
        assert_eq!(looks[0][0].as_ref().map(|look| look.width), Some(0.5));
        assert_eq!(looks[1], looks[0]);
        assert_eq!(looks[2], vec![None]);

        // 写进去：那根细线的样子跟着写
        let page_mm = (841.0, 594.0);
        let layout = SheetLayout::new(&paper, page_mm);
        let lettering = Lettering::of(&doc);
        let mut labels = LabelWriter::new(&lettering, &layout, page_mm, 1);
        let mut inc = PidWriteIncrements::default();
        let bare = PidPackage::new(None, BTreeMap::new(), pid_parse::PidDocument::default());
        let template = Frame::of_template(&bare, page_mm);
        carry_loose(&loose, &template, &layout, &mut labels, &mut inc, 1, 100);
        assert_eq!(inc.lines.len(), 1);
        let look = inc.lines[0].look.clone().expect("带着样子");
        assert_eq!((look.width_mm, look.dash_mm.len()), (Some(0.13), 0));
    }

    /// 管线一段一个样子，照画那一段的原图实体：叠在一起的细实线和虚线各认成一条管线，各照各的；记着是实心箭头画的、
    /// 没记是谁画的，照顺着它走的头一根线；几条线并成一条管线、都记在头一条名下的，后一段照真正画它的那根线；
    /// 画它的实体写成了符号的，照记下的那个实体。填充的边界和实心箭头不给管线样子，带进去的轮廓是实线。
    /// 顺着管线走的线不再带，管线收不下的（比管线粗、管线是虚线而它是实线）照样带。
    #[test]
    fn a_run_is_drawn_segment_by_segment_as_the_entity_that_draws_it() {
        use document::entities::{BoundaryPath, Hatch, LineEdge};
        use document::tables::linetype::{LineType, LineTypeElement};

        let mut doc = Document::new();
        let mut dashed = LineType::new("DASHED");
        dashed.add_element(LineTypeElement::dash(3.0));
        dashed.add_element(LineTypeElement::space(1.5));
        doc.line_types.add(dashed).unwrap();
        // 画一根记着线宽（百分之一毫米）、线型（空的是随层）的线，返回句柄
        let weighted =
            |doc: &mut Document, a: (f64, f64), b: (f64, f64), weight: i16, linetype: &str| {
                let mut line =
                    Line::from_points(Vector3::new(a.0, a.1, 0.0), Vector3::new(b.0, b.1, 0.0));
                line.common.line_weight = LineWeight::Value(weight);
                if !linetype.is_empty() {
                    line.common.linetype = linetype.to_string();
                }
                doc.add_entity(EntityType::Line(line)).unwrap().value()
            };
        let (a, b, apex) = ((100.0, 200.0), (130.0, 200.0), (115.0, 220.0));
        // 同一处叠着画的四样：一块填充（一条边在这条线上，线型记的是虚线）、一根最细的实线、一根虚线、一个实心箭头
        let mut ring = BoundaryPath::new();
        for (from, to) in [(a, b), (b, apex), (apex, a)] {
            ring.add_edge(BoundaryEdge::Line(LineEdge {
                start: Vector2::new(from.0, from.1),
                end: Vector2::new(to.0, to.1),
            }));
        }
        let mut fill = Hatch::new();
        fill.paths = vec![ring];
        fill.common.linetype = "DASHED".to_string();
        doc.add_entity(EntityType::Hatch(Box::new(fill))).unwrap();
        let fine = weighted(&mut doc, a, b, 0, "");
        let broken = weighted(&mut doc, a, b, 13, "DASHED");
        let mut arrow =
            LwPolyline::from_points(vec![Vector2::new(a.0, a.1), Vector2::new(b.0, b.1)]);
        arrow.vertices[0].end_width = 2.0;
        let arrow = doc
            .add_entity(EntityType::LwPolyline(arrow))
            .unwrap()
            .value();
        // 一根粗线接着一根细虚线，认成了一条两段的管线，两段都记在粗线名下
        let (c, d, e) = ((300.0, 200.0), (400.0, 200.0), (450.0, 200.0));
        let main = weighted(&mut doc, c, d, 50, "");
        weighted(&mut doc, d, e, 13, "DASHED");
        // 写成了符号的一根粗线，上面还叠着一根细线
        let (f, g) = ((300.0, 300.0), (400.0, 300.0));
        let symbol = weighted(&mut doc, f, g, 70, "");
        weighted(&mut doc, f, g, 13, "");
        // 一根细线认成了管线，上面叠着一根粗的多段线和一根更细的线；一根虚线认成了管线，上面叠着一根实线
        let (h, i) = ((500.0, 300.0), (600.0, 300.0));
        let thin = weighted(&mut doc, h, i, 25, "");
        let mut thick =
            LwPolyline::from_points(vec![Vector2::new(h.0, h.1), Vector2::new(i.0, i.1)]);
        thick.constant_width = 0.5;
        doc.add_entity(EntityType::LwPolyline(thick)).unwrap();
        weighted(&mut doc, h, i, 13, "");
        let (j, k) = ((500.0, 400.0), (600.0, 400.0));
        let dotted = weighted(&mut doc, j, k, 25, "DASHED");
        weighted(&mut doc, j, k, 25, "");

        let paper = SourcePaper {
            rect: (0.0, 0.0, 841.0, 594.0),
            framed: false,
            upm: 1.0,
        };
        let frame = Frame::of(&doc, &paper);
        let used = BTreeSet::from([symbol]);
        let runs = vec![
            vec![a, b],
            vec![a, b],
            vec![a, b],
            vec![a, b],
            vec![c, d, e],
            vec![f, g],
            vec![h, i],
            vec![j, k],
        ];
        let loose = LooseStrokes::new(&doc, &paper, &frame, &used, &runs).made_from(&[
            vec![Some(broken)],
            vec![Some(fine)],
            vec![Some(arrow)],
            vec![None],
            vec![Some(main), Some(main)],
            vec![Some(symbol)],
            vec![Some(thin)],
            vec![Some(dotted)],
        ]);
        let looks = loose.run_looks();
        let told = |look: &Option<SourceLook>| {
            look.as_ref()
                .map(|look| (look.weight_mm, look.dash.clone()))
        };
        let thin_solid = Some((Some(0.0), Vec::new()));
        let thin_dashed = Some((Some(0.13), vec![3.0, 1.5]));
        // 叠在一起的两条管线各照各的
        assert_eq!(told(&looks[0][0]), thin_dashed);
        assert_eq!(told(&looks[1][0]), thin_solid);
        // 实心箭头画的、没记是谁画的：照顺着它走的头一根线（填充排在前面，不算）
        assert_eq!(told(&looks[2][0]), thin_solid);
        assert_eq!(told(&looks[3][0]), thin_solid);
        // 并成一条的管线：头一段是粗线自己的，后一段照真正画它的那根虚线
        assert_eq!(told(&looks[4][0]), Some((Some(0.5), Vec::new())));
        assert_eq!(told(&looks[4][1]), thin_dashed);
        // 画它的实体写成了符号、没带到：照记下的那个实体，不照叠在上面的细线
        assert_eq!(told(&looks[5][0]), Some((Some(0.7), Vec::new())));

        // 叠着别的线的那两条管线还是照画它的线：细实线、虚线
        assert_eq!(told(&looks[6][0]), Some((Some(0.25), Vec::new())));
        assert_eq!(told(&looks[7][0]), Some((Some(0.25), vec![3.0, 1.5])));

        // 顺着管线的线不带。管线收不下的照样带：比管线粗的那根多段线、虚线管线上的那根实线；比管线细的不带。
        // 填充剩下的两条边也带，是实线的轮廓
        let (drawn, _) = loose.drawn();
        assert_eq!(drawn.len(), 3);
        assert_eq!(drawn[0].0, vec![b, apex, a]);
        assert!(drawn[0].1.fill && drawn[0].1.dash.is_empty());
        assert_eq!((&drawn[1].0, drawn[1].1.width), (&vec![h, i], 0.5));
        assert_eq!(drawn[2].0, vec![j, k]);
        assert_eq!(
            (drawn[2].1.weight_mm, drawn[2].1.dash.len()),
            (Some(0.25), 0)
        );
    }

    /// 画一条不闭合的折线。
    fn add_path(doc: &mut Document, points: &[(f64, f64)]) {
        let path = LwPolyline::from_points(points.iter().map(|p| Vector2::new(p.0, p.1)).collect());
        doc.add_entity(EntityType::LwPolyline(path)).unwrap();
    }

    /// 画一个闭合的矩形，返回它的句柄。
    fn add_border(doc: &mut Document, rect: Rect) -> u64 {
        let mut outline = LwPolyline::from_points(vec![
            Vector2::new(rect.0, rect.1),
            Vector2::new(rect.2, rect.1),
            Vector2::new(rect.2, rect.3),
            Vector2::new(rect.0, rect.3),
        ]);
        outline.is_closed = true;
        doc.add_entity(EntityType::LwPolyline(outline))
            .unwrap()
            .value()
    }

    /// A1 图纸：纸边、内框，右下角一个 180×60 的标题栏（两条横线、两条竖线），画在 TITLE 层。
    fn framed_sheet() -> (Document, Vec<u64>) {
        let mut doc = Document::new();
        let mut frame_handles = vec![
            add_border(&mut doc, (0.0, 0.0, 841.0, 594.0)),
            add_border(&mut doc, (25.0, 10.0, 831.0, 584.0)),
        ];
        for (a, b) in [
            ((651.0, 10.0), (651.0, 70.0)),
            ((651.0, 70.0), (831.0, 70.0)),
            ((651.0, 40.0), (831.0, 40.0)),
            ((741.0, 10.0), (741.0, 70.0)),
        ] {
            frame_handles.push(add_line(&mut doc, a, b, "TITLE"));
        }
        (doc, frame_handles)
    }

    #[test]
    fn the_frame_and_the_title_block_are_told_from_the_drawing() {
        let (mut doc, frame_handles) = framed_sheet();
        // 设备材料表贴在标题栏上面，画在另一个图层
        let table = add_line(&mut doc, (651.0, 70.0), (651.0, 120.0), "DEVICE");
        // 图上的一根线，和标题栏同层但不碰着它
        let drawn = add_line(&mut doc, (100.0, 300.0), (400.0, 300.0), "TITLE");
        let paper = SourcePaper::of(&doc);
        assert!(paper.framed);
        let frame = Frame::of(&doc, &paper);

        // 纸边和内框是图框；标题栏的线靠它占的地方裁掉
        assert!(frame.draws(frame_handles[0]) && frame.draws(frame_handles[1]));
        assert!(!frame.draws(table) && !frame.draws(drawn));
        assert_eq!(frame.title_block, Some((651.0, 10.0, 831.0, 70.0)));
        // 标题栏里、内框外面都是图框的地方；图中间不是
        assert!(frame.holds((700.0, 30.0)));
        assert!(frame.holds((10.0, 300.0)));
        assert!(!frame.holds((400.0, 300.0)));
        assert!(!frame.holds((700.0, 100.0)));
        assert!(frame.on_sheet((400.0, 300.0)) && !frame.on_sheet((2000.0, 300.0)));

        // 标题栏里的线整条裁掉，连端点落在标题栏边上的
        assert!(frame.trim(&[(741.0, 10.0), (741.0, 70.0)]).is_empty());
        // 从图上画进标题栏的线只留外面一截
        let cut = frame.trim(&[(600.0, 40.0), (700.0, 40.0)]);
        assert_eq!(cut.len(), 1);
        assert_eq!(cut[0][0], (600.0, 40.0));
        assert!((cut[0][1].0 - 651.0).abs() < 0.1 && cut[0][1].1 == 40.0);
        // 穿过标题栏的线断成两条；画到内框外面的部分也裁掉
        let through = frame.trim(&[(600.0, 5.0), (600.0, 30.0), (840.0, 30.0)]);
        assert_eq!(through.len(), 1, "{through:?}");
        assert!((through[0][0].1 - 9.5).abs() < 1e-9);
        assert!((through[0][2].0 - 651.0).abs() < 0.1);
        // 图上的线原样留着
        assert_eq!(
            frame.trim(&[(100.0, 300.0), (400.0, 300.0)]),
            vec![vec![(100.0, 300.0), (400.0, 300.0)]]
        );
    }

    /// 设备材料表和标题栏画在同一个图层、连在一起：表头那行字下面的横线以上算表，留下。
    #[test]
    fn a_table_standing_on_the_title_block_is_kept() {
        let (mut doc, _) = framed_sheet();
        for (a, b) in [
            ((651.0, 70.0), (651.0, 130.0)),
            ((651.0, 100.0), (831.0, 100.0)),
            ((651.0, 130.0), (831.0, 130.0)),
        ] {
            add_line(&mut doc, a, b, "TITLE");
        }
        let heading =
            Text::with_value("设  备  材  料  表", Vector3::new(700.0, 75.0, 0.0)).with_height(3.0);
        doc.add_entity(EntityType::Text(heading)).unwrap();
        // 图上只有图框和右下角这点东西，图纸范围直接给
        let paper = SourcePaper {
            rect: (0.0, 0.0, 841.0, 594.0),
            framed: true,
            upm: 1.0,
        };
        let frame = Frame::of(&doc, &paper);

        // 标题栏只到表头下面那条横线（y=70），那条线归表
        assert_eq!(frame.title_block, Some((651.0, 10.0, 831.0, 69.5)));
        assert!(frame.holds((700.0, 30.0)) && !frame.holds((700.0, 110.0)));
        assert_eq!(frame.trim(&[(651.0, 100.0), (831.0, 100.0)]).len(), 1);
        assert_eq!(frame.trim(&[(651.0, 70.0), (831.0, 70.0)]).len(), 1);
        assert!(frame.trim(&[(651.0, 40.0), (831.0, 40.0)]).is_empty());
        assert!(heads_a_table("设备一览表") && !heads_a_table("版  次  变  迁"));
    }

    /// 模板的图框画在嵌在图纸里的图框文档里：从那里读出模板标题栏占的地方。
    #[test]
    fn the_template_title_block_is_read_from_the_border_it_embeds() {
        use crate::io::pid_write::encode_igline2d_record;
        use pid_parse::{PidDocument, RawStream};

        let lines = [
            // 内框
            ((25.0, 10.0), (831.0, 10.0)),
            ((831.0, 10.0), (831.0, 584.0)),
            ((831.0, 584.0), (25.0, 584.0)),
            ((25.0, 584.0), (25.0, 10.0)),
            // 标题栏：左边、顶边、中间一条竖线
            ((691.0, 10.0), (691.0, 114.0)),
            ((691.0, 114.0), (831.0, 114.0)),
            ((760.0, 10.0), (760.0, 60.0)),
        ];
        let mut chain = 0x6C90_F544u32.to_le_bytes().to_vec();
        chain.extend_from_slice(&(lines.len() as u32).to_le_bytes());
        for (index, (a, b)) in lines.iter().enumerate() {
            let record = encode_igline2d_record(
                100 + index as u32,
                8,
                1,
                (a.0 / 1000.0, a.1 / 1000.0),
                (b.0 / 1000.0, b.1 / 1000.0),
            )
            .unwrap();
            chain.extend_from_slice(&record);
        }
        let path = "/JSite7/Sheet6".to_string();
        let streams = BTreeMap::from([(
            path.clone(),
            RawStream {
                path,
                data: chain,
                modified: false,
            },
        )]);
        let seed = PidPackage::new(None, streams, PidDocument::default());

        let template = Frame::of_template(&seed, (841.0, 594.0));
        let panel = template.title_block.unwrap();
        assert!((panel.0 - 691.0).abs() < 1e-6 && (panel.1 - 10.0).abs() < 1e-6);
        assert!((panel.2 - 831.0).abs() < 1e-6 && (panel.3 - 114.0).abs() < 1e-6);
    }

    #[test]
    fn a_sheet_without_a_frame_keeps_everything_it_draws() {
        let mut doc = Document::new();
        add_line(&mut doc, (100.0, 100.0), (300.0, 100.0), "");
        add_line(&mut doc, (100.0, 100.0), (100.0, 250.0), "");
        let paper = SourcePaper::of(&doc);
        assert!(!paper.framed);
        let frame = Frame::of(&doc, &paper);
        assert_eq!(frame.title_block, None);
        assert!(!frame.holds((200.0, 100.0)));
    }

    #[test]
    fn loose_strokes_leave_out_what_is_used_hidden_framed_or_off_the_sheet() {
        let (mut doc, _) = framed_sheet();
        // 罐体轮廓：一个圆，要带
        let mut circle = Circle::new();
        circle.center = Vector3::new(300.0, 300.0, 0.0);
        circle.radius = 40.0;
        let vessel = doc.add_entity(EntityType::Circle(circle)).unwrap().value();
        // 管线：已经写成管线了
        add_line(&mut doc, (100.0, 200.0), (500.0, 200.0), "");
        // 符号的笔画：已经写成符号了
        let member = add_line(&mut doc, (200.0, 190.0), (200.0, 210.0), "");
        // 关掉的图层上的线
        let mut off = Layer::new("HiddenObjects");
        off.turn_off();
        doc.layers.add(off).unwrap();
        add_line(&mut doc, (100.0, 400.0), (500.0, 400.0), "HiddenObjects");
        // 丢在图纸外面的线，和画在标题栏里的线
        add_line(&mut doc, (2000.0, 100.0), (2100.0, 100.0), "");
        add_line(&mut doc, (700.0, 20.0), (720.0, 30.0), "");
        // 没识别的块引用：展开带进去
        define_block(&mut doc, "NOTE", (0.0, 0.0, 10.0, 0.0));
        doc.add_entity(EntityType::Insert(Insert::new(
            "NOTE",
            Vector3::new(600.0, 500.0, 0.0),
        )))
        .unwrap();

        let paper = SourcePaper::of(&doc);
        let frame = Frame::of(&doc, &paper);
        let used = BTreeSet::from([member]);
        let runs = vec![vec![(100.0, 200.0), (500.0, 200.0)]];
        let loose = LooseStrokes::new(&doc, &paper, &frame, &used, &runs);
        let (strokes, census) = loose.all();

        // 圆和块里的那根线
        assert_eq!(strokes.len(), 2, "{strokes:?}");
        assert_eq!(strokes[0].len(), 49);
        assert_eq!(strokes[1], vec![(600.0, 500.0), (610.0, 500.0)]);
        assert_eq!(census.hidden_entities, 1);
        assert_eq!(census.off_sheet_entities, 1);
        // 纸边、内框、标题栏四根线，和画在标题栏里的那根
        assert_eq!(census.frame_entities, 7);
        let mut unknown = 0;
        let entity = doc.get_entity(Handle::new(vessel)).unwrap();
        assert_eq!(loose.of(entity, &mut unknown).0, Fate::Carried);
    }

    /// 填充只带边界：三条边画的实心箭头接成一圈；顺时针的圆弧边按顺时针走。
    #[test]
    fn a_fill_is_carried_as_its_outline() {
        use document::entities::{BoundaryPath, CircularArcEdge, Hatch, LineEdge};
        use std::f64::consts::FRAC_PI_2;

        let edge = |a: (f64, f64), b: (f64, f64)| {
            BoundaryEdge::Line(LineEdge {
                start: Vector2::new(a.0, a.1),
                end: Vector2::new(b.0, b.1),
            })
        };
        let mut arrow = BoundaryPath::new();
        arrow.add_edge(edge((0.0, 0.0), (4.0, 1.0)));
        arrow.add_edge(edge((4.0, 1.0), (4.0, -1.0)));
        arrow.add_edge(edge((4.0, -1.0), (0.0, 0.0)));
        // 顺时针的四分之一圆：从正上方走到正右方，按负角存
        let mut bowl = BoundaryPath::new();
        bowl.add_edge(BoundaryEdge::CircularArc(CircularArcEdge {
            center: Vector2::new(10.0, 0.0),
            radius: 2.0,
            start_angle: -FRAC_PI_2,
            end_angle: 0.0,
            counter_clockwise: false,
        }));
        let mut hatch = Hatch::new();
        hatch.paths = vec![arrow, bowl];
        let doc = Document::new();
        let mut strokes = Vec::new();
        let mut unknown = 0;
        entity_strokes(
            &doc,
            &EntityType::Hatch(Box::new(hatch)),
            0,
            &mut strokes,
            &mut unknown,
        );

        assert_eq!(unknown, 0);
        assert_eq!(strokes.len(), 2);
        assert_eq!(
            strokes[0],
            vec![(0.0, 0.0), (4.0, 1.0), (4.0, -1.0), (0.0, 0.0)]
        );
        let (first, last) = (strokes[1][0], strokes[1][strokes[1].len() - 1]);
        assert!((first.0 - 10.0).abs() < 1e-9 && (first.1 - 2.0).abs() < 1e-9);
        assert!((last.0 - 12.0).abs() < 1e-9 && last.1.abs() < 1e-9);
        // 走的是右上那四分之一圈
        assert!(strokes[1]
            .iter()
            .all(|p| p.0 >= 10.0 - 1e-9 && p.1 >= -1e-9));
    }

    #[test]
    fn a_stroke_is_written_without_crowded_points_and_in_pieces_when_too_long() {
        assert!(page_strokes([(1.0, 1.0), (1.0, 1.0)]).is_empty());
        assert_eq!(
            page_strokes([(0.0, 0.0), (0.0, 0.0), (5.0, 0.0), (5.0, 5.0)]),
            vec![vec![(0.0, 0.0), (5.0, 0.0), (5.0, 5.0)]]
        );
        let long: Vec<(f64, f64)> = (0..4500).map(|k| (f64::from(k), 0.0)).collect();
        let pieces = page_strokes(long);
        assert_eq!(pieces.len(), 3);
        assert_eq!(pieces[0].len(), MAX_STROKE_POINTS);
        assert_eq!(pieces[0].last(), pieces[1].first());
        assert_eq!(pieces[2].last(), Some(&(4499.0, 0.0)));
    }

    /// 用原图的图框时，图框线、标题栏的线都带，没有哪块地方算图框的；只有画到图纸外面的裁掉。
    #[test]
    fn a_carried_frame_keeps_its_own_lines_and_its_title_block() {
        let (mut doc, frame_handles) = framed_sheet();
        // 标题栏里的一根线，丢在图纸外面的一根线，一头画出图纸的一根线
        add_line(&mut doc, (700.0, 20.0), (720.0, 30.0), "");
        add_line(&mut doc, (2000.0, 100.0), (2100.0, 100.0), "");
        add_line(&mut doc, (800.0, 300.0), (900.0, 300.0), "");
        let paper = SourcePaper {
            rect: (0.0, 0.0, 841.0, 594.0),
            framed: true,
            upm: 1.0,
        };
        let mut frame = Frame::of(&doc, &paper);
        assert!(frame.is_drawn() && !frame.is_carried());
        assert!(frame.draws(frame_handles[0]) && frame.holds((700.0, 30.0)));

        frame.carry();
        assert!(frame.is_carried());
        assert!(frame_handles.iter().all(|handle| !frame.draws(*handle)));
        assert!(!frame.holds((700.0, 30.0)) && !frame.holds((10.0, 300.0)));
        assert!(frame.holds((900.0, 300.0)));
        // 标题栏还认得，只是不再裁掉：里面的线原样留着
        assert_eq!(frame.title_block, Some((651.0, 10.0, 831.0, 70.0)));
        assert_eq!(
            frame.trim(&[(741.0, 10.0), (741.0, 70.0)]),
            vec![vec![(741.0, 10.0), (741.0, 70.0)]]
        );

        let used = BTreeSet::new();
        let loose = LooseStrokes::new(&doc, &paper, &frame, &used, &[]);
        let (strokes, census) = loose.all();
        // 画出图纸的那根（裁到纸边）排在前面，它是图上的东西；纸边、内框、标题栏四根线、标题栏里的那根
        // 是图框自己的，排在后面
        assert_eq!(strokes.len(), 8, "{strokes:?}");
        assert_eq!((census.frame_entities, census.off_sheet_entities), (0, 1));
        let cut = &strokes[0];
        assert_eq!(cut[0], (800.0, 300.0));
        assert!((cut[1].0 - 841.5).abs() < 1e-9 && cut[1].1 == 300.0);
        assert_eq!(strokes[1].len(), 5, "纸边是闭合的矩形");
    }

    /// 顺着管线走的线已经另写成管线了，不再带一遍，别的照样带。以前各个折点都贴着管线的线一律当成管线不带，
    /// 只有两头搭在管线上的（卧式容器的筒体线、两条管线之间的连线）就丢了；有一个折点不贴着管线的又整条带，
    /// 和管线叠着画了两遍。管线断开的地方漏下的一截也带（符号底下的那一截原图上看得见），不到 2 毫米的零头除外。
    /// 接在管线端点上往外走的线（容器的封头）不算顺着管线，整条带。
    #[test]
    fn what_runs_along_a_written_run_is_left_to_the_run_and_the_rest_is_carried() {
        let mut doc = Document::new();
        // 顺着管线画的一根线
        let pipe = add_line(&mut doc, (100.0, 200.0), (500.0, 200.0), "");
        // 筒体线：竖着搭在上下两条管线之间，中间还穿过一条管线
        let shell = add_line(&mut doc, (300.0, 100.0), (300.0, 300.0), "");
        // 原图是一根通长的线，写成管线时在阀门处断成了两段，中间空着 8
        add_line(&mut doc, (100.0, 100.0), (500.0, 100.0), "");
        // 也是一根通长的线，写成管线时一处断开了 1.5，另一处断开了 20（没认全）
        add_line(&mut doc, (100.0, 300.0), (500.0, 300.0), "");
        // 拐了弯的折线：前一段顺着管线，后一段竖着搭到另一条管线上
        add_path(&mut doc, &[(100.0, 400.0), (200.0, 400.0), (200.0, 300.0)]);
        // 比管线长出 4 的一根线，和只长出 1.5 的一根线
        add_line(&mut doc, (100.0, 450.0), (304.0, 450.0), "");
        let crumb = add_line(&mut doc, (100.0, 480.0), (301.5, 480.0), "");
        // 前一段顺着管线、后一段甩出去不搭着什么的折线
        add_path(&mut doc, &[(300.0, 500.0), (400.0, 500.0), (400.0, 470.0)]);
        // 容器的封头：半圆，两头接在筒体上下两条线的端点上，那两条线被认成了管线
        let ends = vec![Vector2::new(600.0, 320.0), Vector2::new(600.0, 280.0)];
        let mut head = LwPolyline::from_points(ends);
        head.vertices[0].bulge = 1.0;
        doc.add_entity(EntityType::LwPolyline(head)).unwrap();

        let paper = SourcePaper {
            rect: (0.0, 0.0, 841.0, 594.0),
            framed: false,
            upm: 1.0,
        };
        let frame = Frame::of(&doc, &paper);
        let runs = vec![
            vec![(100.0, 200.0), (500.0, 200.0)],
            vec![(100.0, 100.0), (396.0, 100.0)],
            vec![(404.0, 100.0), (500.0, 100.0)],
            vec![(100.0, 300.0), (250.0, 300.0)],
            vec![(251.5, 300.0), (400.0, 300.0)],
            vec![(420.0, 300.0), (500.0, 300.0)],
            vec![(100.0, 400.0), (200.0, 400.0)],
            vec![(100.0, 450.0), (300.0, 450.0)],
            vec![(100.0, 480.0), (300.0, 480.0)],
            vec![(300.0, 500.0), (400.0, 500.0)],
            vec![(600.0, 320.0), (700.0, 320.0)],
            vec![(600.0, 280.0), (700.0, 280.0)],
        ];
        let near = |got: (f64, f64), want: (f64, f64)| distance(got, want) <= 0.5 + 1e-9;
        let fate = |loose: &LooseStrokes<'_>, handle: u64| {
            let entity = doc.get_entity(Handle::new(handle)).unwrap();
            loose.of(entity, &mut 0).0
        };

        let used = BTreeSet::new();
        let loose = LooseStrokes::new(&doc, &paper, &frame, &used, &runs);
        let (strokes, _) = loose.all();
        assert_eq!(strokes.len(), 7, "{strokes:?}");
        // 筒体线整条带，穿过管线的地方不断开
        assert_eq!(strokes[0], vec![(300.0, 100.0), (300.0, 300.0)]);
        // 管线断开处漏下的两截：阀门底下的 8，没认全的 20。断开 1.5 的那处不带
        assert_eq!((strokes[1].len(), strokes[2].len()), (2, 2));
        assert!(near(strokes[1][0], (396.0, 100.0)) && near(strokes[1][1], (404.0, 100.0)));
        assert!(near(strokes[2][0], (400.0, 300.0)) && near(strokes[2][1], (420.0, 300.0)));
        // 两条折线都只带没顺着管线的那一段
        assert_eq!(strokes[3], vec![(200.0, 400.0), (200.0, 300.0)]);
        assert_eq!(strokes[5], vec![(400.0, 500.0), (400.0, 470.0)]);
        // 比管线长出 4 的那一截带，长出 1.5 的不带
        assert!(near(strokes[4][0], (300.0, 450.0)) && strokes[4][1] == (304.0, 450.0));
        // 封头整条带：它只是两头接在管线的端点上
        assert_eq!(strokes[6].len(), 25);
        assert_eq!(strokes[6][0], (600.0, 320.0));
        assert_eq!(fate(&loose, shell), Fate::Carried);
        assert_eq!(fate(&loose, pipe), Fate::Used);
        assert_eq!(fate(&loose, crumb), Fate::Used);
    }

    /// 块里一段接一段画的小线接成一条折线，正着接、倒着接都算；不相接的另起一条；太长了也另起一条。
    /// 模型空间里一根根的线不接。
    #[test]
    fn strokes_a_block_draws_end_to_end_are_carried_as_one() {
        let a = (0.0, 0.0);
        let (b, c, d) = ((1.0, 0.0), (1.0, 1.0), (0.0, 1.0));
        // 样子都一样的线
        let plain = |strokes: Vec<Stroke>| -> Vec<Stroke> {
            let looked = strokes
                .into_iter()
                .map(|stroke| (stroke, SourceLook::default()))
                .collect();
            chained(looked)
                .into_iter()
                .map(|(stroke, _)| stroke)
                .collect()
        };
        let joined = plain(vec![
            vec![a, b],
            vec![b, c],
            // 倒着画的一段：终点接在前一段的终点上
            vec![d, c],
            // 不相接
            vec![(5.0, 5.0), (6.0, 5.0)],
            vec![(6.0, 5.0), (6.0, 6.0), (7.0, 6.0)],
        ]);
        assert_eq!(
            joined,
            vec![
                vec![a, b, c, d],
                vec![(5.0, 5.0), (6.0, 5.0), (6.0, 6.0), (7.0, 6.0)]
            ]
        );
        // 接起来不超过一条折线能写的点数
        let long: Vec<Stroke> = (0..3000)
            .map(|k| vec![(f64::from(k), 0.0), (f64::from(k + 1), 0.0)])
            .collect();
        let runs = plain(long);
        assert_eq!(runs.len(), 2);
        // 粗细不一样的两段不接
        let thick = SourceLook {
            weight_mm: Some(0.5),
            ..SourceLook::default()
        };
        let apart = chained(vec![
            (vec![a, b], SourceLook::default()),
            (vec![b, c], thick.clone()),
            (vec![c, d], thick),
        ]);
        assert_eq!(apart.len(), 2);
        assert_eq!(apart[1].0, vec![b, c, d]);
        assert!(runs.iter().all(|run| run.len() <= MAX_STROKE_POINTS));
        assert_eq!(runs[0].last(), runs[1].first());

        // 块引用展开时就是这样接的；模型空间里相接的两根线还是两根
        let mut doc = Document::new();
        define_block(&mut doc, "SIGNATURE", (0.0, 0.0, 2.0, 0.0));
        let record = doc.block_records.get("SIGNATURE").unwrap().handle;
        for (from, to) in [((2.0, 0.0), (2.0, 3.0)), ((2.0, 3.0), (0.0, 3.0))] {
            let mut piece = Line::from_points(
                Vector3::new(from.0, from.1, 0.0),
                Vector3::new(to.0, to.1, 0.0),
            );
            piece.common.owner_handle = record;
            doc.add_entity(EntityType::Line(piece)).unwrap();
        }
        let reference = Insert::new("SIGNATURE", Vector3::new(100.0, 50.0, 0.0));
        let reference = EntityType::Insert(reference);
        let (mut strokes, mut unknown) = (Vec::new(), 0);
        entity_strokes(&doc, &reference, 0, &mut strokes, &mut unknown);
        assert_eq!(
            strokes,
            vec![vec![
                (100.0, 50.0),
                (102.0, 50.0),
                (102.0, 53.0),
                (100.0, 53.0)
            ]]
        );
        add_line(&mut doc, (0.0, 0.0), (10.0, 0.0), "");
        add_line(&mut doc, (10.0, 0.0), (10.0, 10.0), "");
        let mut loose = Vec::new();
        for entity in doc.model_space_entities() {
            entity_strokes(&doc, entity, 0, &mut loose, &mut unknown);
        }
        assert_eq!(loose.len(), 2);
    }

    /// 标题栏里的字跟着图框走：用模板的图框时不带，用原图的图框时带，标题栏块里的字也带。
    /// 图上没识别的块里的字跟着块引用照样带；写成了符号的块引用里的字不带。
    #[test]
    fn title_block_lettering_goes_with_the_frame_and_block_lettering_with_its_block() {
        use pid_parse::PidDocument;

        let (mut doc, _) = framed_sheet();
        let mut letter = |value: &str, at: (f64, f64)| {
            let text = Text::with_value(value, Vector3::new(at.0, at.1, 0.0)).with_height(3.0);
            doc.add_entity(EntityType::Text(text)).unwrap();
        };
        // 标题栏里一处字，图上一处说明
        letter("设计", (660.0, 50.0));
        letter("说明", (300.0, 400.0));
        // 三个带字的块：标题栏里的图章，图上没识别的备注，图上写成了符号的泵
        let mut place = |name: &str, value: &str, at: (f64, f64)| {
            define_block(&mut doc, name, (0.0, 0.0, 10.0, 0.0));
            letter_in_block(&mut doc, name, value, (2.0, 2.0), 3.0);
            let reference = Insert::new(name, Vector3::new(at.0, at.1, 0.0));
            doc.add_entity(EntityType::Insert(reference))
                .unwrap()
                .value()
        };
        place("STAMP", "图号", (700.0, 20.0));
        place("REMARK", "备注", (200.0, 300.0));
        let pump = place("PUMP", "P-101", (400.0, 300.0));

        let paper = SourcePaper {
            rect: (0.0, 0.0, 841.0, 594.0),
            framed: true,
            upm: 1.0,
        };
        let page_mm = (841.0, 594.0);
        let layout = SheetLayout::new(&paper, page_mm);
        let lettering = Lettering::of(&doc);
        let used = BTreeSet::from([pump]);
        // 模板自己没有标题栏的种子包
        let bare = PidPackage::new(None, BTreeMap::new(), PidDocument::default());
        let template = Frame::of_template(&bare, page_mm);
        let carried_with = |frame: &Frame| {
            let mut labels = LabelWriter::new(&lettering, &layout, page_mm, 1);
            let mut inc = PidWriteIncrements::default();
            let loose = LooseStrokes::new(&doc, &paper, frame, &used, &[]);
            let census = carry_loose(&loose, &template, &layout, &mut labels, &mut inc, 1, 10_000);
            let mut written: Vec<String> = labels
                .finish()
                .into_iter()
                .map(|label| label.spec.text)
                .collect();
            written.sort();
            (written, census, inc.lines.len() + inc.polylines.len())
        };

        // 用模板的图框：标题栏里的字和线都不带，图上的说明和备注块里的字带
        let mut frame = Frame::of(&doc, &paper);
        let (written, census, strokes) = carried_with(&frame);
        assert_eq!(written, ["备注", "说明"]);
        assert_eq!(
            (census.texts, census.block_texts, census.frame_carried),
            (2, 1, false)
        );
        // 线只带备注块里的那一笔：图章块在标题栏里，泵块写成了符号
        assert_eq!(strokes, 1);

        // 用原图的图框：标题栏里的字、图章块里的字也带，图框和标题栏的线也带
        frame.carry();
        let (written, census, strokes) = carried_with(&frame);
        assert_eq!(written, ["图号", "备注", "设计", "说明"]);
        assert_eq!(
            (census.texts, census.block_texts, census.frame_carried),
            (4, 2, true)
        );
        assert!(census.title_block_found);
        // 纸边、内框、标题栏四根线，图章块和备注块里的那一笔
        assert_eq!(strokes, 8);
    }

    /// 图框用谁的：原图画了图框、种子包里模板的图框拿得掉（这里的种子包本来就没有），就用原图的，页面是
    /// 原图的图纸，加长的图幅也是；原图没画图框的实体、或者种子包里没有图纸，还用模板的，页面是模板的。
    #[test]
    fn the_sheet_wears_its_own_frame_when_it_draws_one_and_the_template_s_comes_off() {
        use pid_parse::{PidDocument, RawStream};

        let seed_with = |paths: &[&str]| {
            let mut chain = 0x6C90_F544u32.to_le_bytes().to_vec();
            chain.extend_from_slice(&0u32.to_le_bytes());
            let streams = paths
                .iter()
                .map(|path| {
                    let stream = RawStream {
                        path: path.to_string(),
                        data: chain.clone(),
                        modified: false,
                    };
                    (path.to_string(), stream)
                })
                .collect();
            PidPackage::new(None, streams, PidDocument::default())
        };
        // 加长的 A2：742.5 × 420
        let mut doc = Document::new();
        add_border(&mut doc, (0.0, 0.0, 742.5, 420.0));
        add_line(&mut doc, (100.0, 100.0), (600.0, 300.0), "");
        let paper = SourcePaper {
            rect: (0.0, 0.0, 742.5, 420.0),
            framed: true,
            upm: 1.0,
        };

        let mut seed = seed_with(&["/Sheet6"]);
        let own = SheetBorder::settle(&doc, &paper, &mut seed);
        assert!(own.frame.is_carried());
        assert_eq!(own.page_mm, (742.5, 420.0));
        assert_eq!(own.paper_mm(), Some((742.5, 420.0)));

        // 种子包里没有图纸：模板的图框拿不掉，还用模板的
        let mut odd = seed_with(&[]);
        let kept = SheetBorder::settle(&doc, &paper, &mut odd);
        assert!(!kept.frame.is_carried());
        assert_eq!((kept.page_mm, kept.paper_mm()), ((841.0, 594.0), None));

        // 图纸范围是从文件头读来的，图上没有画图框的实体：还用模板的
        let bare = Document::new();
        let stated = SourcePaper {
            rect: (0.0, 0.0, 841.0, 594.0),
            framed: true,
            upm: 1.0,
        };
        let kept = SheetBorder::settle(&bare, &stated, &mut seed);
        assert!(!kept.frame.is_carried() && kept.paper_mm().is_none());

        // 图上只有一根贴着下边的长线（沿着图边走的管线）：不算画了图框，模板的图框不动
        let mut piped = Document::new();
        add_line(&mut piped, (20.0, 15.0), (820.0, 15.0), "");
        let kept = SheetBorder::settle(&piped, &stated, &mut seed);
        assert!(!kept.frame.is_drawn() && !kept.frame.is_carried());

        // 四边都有通长的图框线（一根根直线画的）：算画了图框
        for (a, b) in [
            ((20.0, 15.0), (20.0, 580.0)),
            ((20.0, 580.0), (820.0, 580.0)),
            ((820.0, 580.0), (820.0, 15.0)),
        ] {
            add_line(&mut piped, a, b, "");
        }
        let own = SheetBorder::settle(&piped, &stated, &mut seed);
        assert!(own.frame.is_drawn() && own.frame.is_carried());
        assert_eq!(own.page_mm, (841.0, 594.0));
    }
}
