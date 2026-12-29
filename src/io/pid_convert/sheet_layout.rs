//! 原图的图纸范围，以及原图上的东西落到 `.pid` 页面的哪里。
//!
//! 导出的 `.pid` 图面照原图摆：原图的图纸贴到模板的页面上，原图里在图纸三分之一处的
//! 东西，导出后也在页面三分之一处；符号库里的符号按它所代表的图形来转、镜像、缩放，
//! 盖住那个图形。丢在很远处的零散图块不算在图纸范围里。

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::path::{Path, PathBuf};

use document::entities::attribute_definition::{HorizontalAlignment, VerticalAlignment};
use document::entities::mtext_format::{parse_mtext, parse_plain_text};
use document::entities::{
    AttachmentPoint, AttributeEntity, Insert, LwPolyline, MText, Text, TextHorizontalAlignment,
    TextVerticalAlignment,
};
use document::types::Vector3;
use document::{Document, EntityType, Handle};
use pid_parse::symbol_library::{read_symbol_geometry, SymbolPrimitive};

use super::loose::is_shown;
use crate::io::pid_legend::guess_units_per_mm;
use crate::io::pid_write::{
    stated_paper_mm, AddedTextSpec, TextAnchor, TextLook, TEXT_HEIGHT_MAX_MM, TEXT_HEIGHT_MIN_MM,
};

/// 横平竖直的矩形 `(min_x, min_y, max_x, max_y)`。
pub(super) type Rect = (f64, f64, f64, f64);

fn sane(v: f64) -> bool {
    v.is_finite() && v.abs() < 1.0e9
}

fn grow(rect: &mut Option<Rect>, p: (f64, f64)) {
    if !(sane(p.0) && sane(p.1)) {
        return;
    }
    *rect = Some(match *rect {
        None => (p.0, p.1, p.0, p.1),
        Some((x0, y0, x1, y1)) => (x0.min(p.0), y0.min(p.1), x1.max(p.0), y1.max(p.1)),
    });
}

fn area(rect: Rect) -> f64 {
    (rect.2 - rect.0).max(0.0) * (rect.3 - rect.1).max(0.0)
}

fn holds(rect: Rect, p: (f64, f64), slack: f64) -> bool {
    p.0 >= rect.0 - slack && p.0 <= rect.2 + slack && p.1 >= rect.1 - slack && p.1 <= rect.3 + slack
}

/// 模型空间里一个实体的定位点。
fn anchor_points(entity: &EntityType, out: &mut Vec<(f64, f64)>) {
    match entity {
        EntityType::Line(line) => {
            out.push((line.start.x, line.start.y));
            out.push((line.end.x, line.end.y));
        }
        EntityType::LwPolyline(pl) => {
            out.extend(pl.vertices.iter().map(|v| (v.location.x, v.location.y)));
        }
        EntityType::Polyline2D(pl) => {
            out.extend(pl.vertices.iter().map(|v| (v.location.x, v.location.y)));
        }
        EntityType::Circle(circle) => out.push((circle.center.x, circle.center.y)),
        EntityType::Arc(arc) => out.push((arc.center.x, arc.center.y)),
        EntityType::Insert(insert) => out.push((insert.insert_point.x, insert.insert_point.y)),
        EntityType::Text(text) => out.push((text.insertion_point.x, text.insertion_point.y)),
        EntityType::MText(text) => out.push((text.insertion_point.x, text.insertion_point.y)),
        _ => {}
    }
}

/// 一批点里主体部分的范围。x、y 分别看：比中间一半还远出三倍宽度的点算离群，
/// 比如丢在图纸外很远处的图块，不计入。
fn main_extent(points: &[(f64, f64)]) -> Option<Rect> {
    if points.is_empty() {
        return None;
    }
    let span = |mut values: Vec<f64>| -> (f64, f64) {
        values.sort_by(f64::total_cmp);
        let at = |share: f64| values[((values.len() - 1) as f64 * share).round() as usize];
        let (q1, q3) = (at(0.25), at(0.75));
        let reach = if q3 > q1 {
            3.0 * (q3 - q1)
        } else {
            f64::INFINITY
        };
        let lo = values.iter().copied().find(|v| *v >= q1 - reach);
        let hi = values.iter().rev().copied().find(|v| *v <= q3 + reach);
        (lo.unwrap_or(q1), hi.unwrap_or(q3))
    };
    let (x0, x1) = span(points.iter().map(|p| p.0).collect());
    let (y0, y1) = span(points.iter().map(|p| p.1).collect());
    Some((x0, y0, x1, y1))
}

/// 闭合多段线画的是横平竖直的矩形时，返回这个矩形。
pub(super) fn rectangle_of(pl: &LwPolyline) -> Option<Rect> {
    let mut corners: Vec<(f64, f64)> = pl
        .vertices
        .iter()
        .map(|v| (v.location.x, v.location.y))
        .collect();
    if pl.vertices.iter().any(|v| v.bulge != 0.0) {
        return None;
    }
    let closes_on_itself = corners.len() == 5 && corners.first() == corners.last();
    if closes_on_itself {
        corners.pop();
    }
    if corners.len() != 4 || !(pl.is_closed || closes_on_itself) {
        return None;
    }
    let mut rect = None;
    for &corner in &corners {
        grow(&mut rect, corner);
    }
    let rect = rect?;
    let slack = 1e-6 * (rect.2 - rect.0).max(rect.3 - rect.1);
    let on_corner = |p: (f64, f64)| {
        ((p.0 - rect.0).abs() <= slack || (p.0 - rect.2).abs() <= slack)
            && ((p.1 - rect.1).abs() <= slack || (p.1 - rect.3).abs() <= slack)
    };
    corners.iter().all(|&p| on_corner(p)).then_some(rect)
}

/// 块里的一个点，经块引用放到图上的位置。
pub(super) fn placed(local: (f64, f64), base: (f64, f64), insert: &Insert) -> (f64, f64) {
    let x = (local.0 - base.0) * insert.x_scale();
    let y = (local.1 - base.1) * insert.y_scale();
    let (sin, cos) = insert.rotation.sin_cos();
    (
        x * cos - y * sin + insert.insert_point.x,
        x * sin + y * cos + insert.insert_point.y,
    )
}

/// 一个块引用画出来的范围，块里嵌套的块引用也算。文字不算，要有字体才量得出。
pub(super) fn insert_box(doc: &Document, insert: &Insert, depth: usize) -> Option<Rect> {
    let record = doc.block_records.get(&insert.block_name)?;
    let base = (record.base_point.x, record.base_point.y);
    let mut rect = None;
    for member in doc.entities_in_block(&insert.block_name) {
        let local = match member {
            EntityType::Insert(nested) if depth < 3 => insert_box(doc, nested, depth + 1),
            EntityType::Insert(_)
            | EntityType::Block(_)
            | EntityType::BlockEnd(_)
            | EntityType::Seqend(_)
            | EntityType::AttributeDefinition(_)
            | EntityType::Text(_)
            | EntityType::MText(_)
            | EntityType::Point(_) => None,
            drawn => {
                let bb = drawn.as_entity().bounding_box();
                let empty =
                    bb.min.x == 0.0 && bb.min.y == 0.0 && bb.max.x == 0.0 && bb.max.y == 0.0;
                (!empty).then_some((bb.min.x, bb.min.y, bb.max.x, bb.max.y))
            }
        };
        let Some((x0, y0, x1, y1)) = local else {
            continue;
        };
        for corner in [(x0, y0), (x0, y1), (x1, y0), (x1, y1)] {
            grow(&mut rect, placed(corner, base, insert));
        }
    }
    rect
}

/// 原图里一个符号的图形范围。是块引用就取块引用自己画出来的范围：识别时给设备的范围会把
/// 贴着它的线也算进去，不能拿来定符号的大小和位置。不是块引用的用识别给的范围。
pub(super) fn symbol_graphic(doc: &Document, entity: Option<Handle>, recognised: Rect) -> Rect {
    entity
        .and_then(|handle| doc.get_entity(handle))
        .and_then(|entity| match entity {
            EntityType::Insert(insert) => insert_box(doc, insert, 0),
            _ => None,
        })
        .unwrap_or(recognised)
}

/// 标准图幅，横放，毫米。
const STANDARD_SHEETS_MM: [(f64, f64); 4] = [
    (1189.0, 841.0),
    (841.0, 594.0),
    (594.0, 420.0),
    (420.0, 297.0),
];

/// 文件头里记的图形范围，是一张标准图纸那么大、左下角在原点时返回它。
/// SPPID 导出的图有的不带图框的图形（图框块是空的），文件头记的就是页面。
fn sheet_in_header(doc: &Document, upm: f64) -> Option<Rect> {
    let (low, high) = (
        doc.header.model_space_extents_min,
        doc.header.model_space_extents_max,
    );
    if ![low.x, low.y, high.x, high.y].into_iter().all(sane) {
        return None;
    }
    let (w, h) = ((high.x - low.x) / upm, (high.y - low.y) / upm);
    let at_origin = (low.x / upm).abs() <= 3.0 && (low.y / upm).abs() <= 3.0;
    let a_sheet = STANDARD_SHEETS_MM
        .iter()
        .any(|(sw, sh)| (w / sw - 1.0).abs() <= 0.01 && (h / sh - 1.0).abs() <= 0.01);
    (at_origin && a_sheet).then_some((low.x, low.y, high.x, high.y))
}

/// 有些 DXF 没有有效的 EXTMIN/EXTMAX，只保留图框层从原点起的两条完整纸边。
/// 只接受同层、同一标准图幅的唯一组合。普通管线的直角不能用来定纸张。
fn sheet_from_edges(doc: &Document, upm: f64) -> Option<Rect> {
    let mut edges = BTreeMap::<(&str, usize), u8>::new();
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-6 * upm;
    for entity in doc.model_space_entities() {
        let EntityType::Line(line) = entity else {
            continue;
        };
        let layer = line.common.layer.as_str();
        if !(layer.eq_ignore_ascii_case("A") || layer.eq_ignore_ascii_case("PUB_TITLE"))
            || !is_shown(doc, entity)
        {
            continue;
        }
        let origin = |p: Vector3| near(p.x, 0.) && near(p.y, 0.);
        let end = if origin(line.start) {
            line.end
        } else if origin(line.end) {
            line.start
        } else {
            continue;
        };
        for (i, &(w, h)) in STANDARD_SHEETS_MM.iter().enumerate() {
            if near(end.x, w * upm) && near(end.y, 0.) {
                *edges.entry((layer, i)).or_default() |= 1;
            }
            if near(end.y, h * upm) && near(end.x, 0.) {
                *edges.entry((layer, i)).or_default() |= 2;
            }
        }
    }
    let mut matches = edges.into_iter().filter(|(_, mask)| *mask == 3);
    let ((_, i), _) = matches.next()?;
    let (w, h) = STANDARD_SHEETS_MM[i];
    matches
        .next()
        .is_none()
        .then_some((0., 0., w * upm, h * upm))
}

/// 原图的图纸照原样大小当页面，至少要这么大（宽、高，毫米）：比横放的 A4 略小。
const OWN_PAGE_MIN_MM: (f64, f64) = (200.0, 140.0);
/// 原图的图纸照原样大小当页面，对角要不到这么长，毫米：离两米留一点余量。
const OWN_PAGE_REACH_MM: f64 = 1990.0;

/// 原图的图纸，图纸单位。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct SourcePaper {
    /// 图纸范围。图上画了图框（矩形或图框块）就取图框；没画的，文件头里记的图形范围是一张
    /// 标准图纸就取它；都没有就取图上内容的范围。
    pub rect: Rect,
    /// `rect` 是不是图纸的边（前两种）。
    pub framed: bool,
    /// 图纸上一毫米对应多少图纸单位。
    pub upm: f64,
}

impl SourcePaper {
    pub(super) fn of(doc: &Document) -> Self {
        let upm = guess_units_per_mm(doc).max(1e-6);
        let mut points = Vec::new();
        for entity in doc.model_space_entities() {
            anchor_points(entity, &mut points);
        }
        points.retain(|p| sane(p.0) && sane(p.1));
        let Some(content) = main_extent(&points) else {
            return Self {
                rect: (0.0, 0.0, 841.0 * upm, 594.0 * upm),
                framed: false,
                upm,
            };
        };
        let in_content = points.iter().filter(|p| holds(content, **p, 0.0)).count();
        // 图框是横的、不是细长条；图上画的东西都在它里面，而且不是只占它的一个小角。
        let outlines = |rect: Rect| -> bool {
            let (w, h) = (rect.2 - rect.0, rect.3 - rect.1);
            if !(w > 0.0 && h > 0.0 && (1.0..=3.6).contains(&(w / h))) {
                return false;
            }
            let held = points.iter().filter(|p| holds(rect, **p, 0.01 * w)).count();
            let shared = (
                content.0.max(rect.0),
                content.1.max(rect.1),
                content.2.min(rect.2),
                content.3.min(rect.3),
            );
            held * 10 >= in_content * 8 && area(shared) >= 0.15 * area(rect)
        };
        let mut outline: Option<Rect> = None;
        for entity in doc.model_space_entities() {
            let candidate = match entity {
                EntityType::LwPolyline(pl) => rectangle_of(pl),
                EntityType::Insert(insert) => insert_box(doc, insert, 0),
                _ => None,
            };
            let Some(rect) = candidate else {
                continue;
            };
            if outlines(rect) && outline.is_none_or(|best| area(rect) > area(best)) {
                outline = Some(rect);
            }
        }
        let outline = outline.or_else(|| {
            sheet_in_header(doc, upm)
                .or_else(|| sheet_from_edges(doc, upm))
                .filter(|rect| outlines(*rect))
        });
        match outline {
            Some(rect) => Self {
                rect,
                framed: true,
                upm,
            },
            None => {
                // On a sparse sheet the quartiles can fall entirely inside
                // one symbol. Keep nearby leaders and notes within the same
                // 18 mm search radius as line labels, without chaining
                // outliers or changing the extent of a recognised frame.
                let mut bounds = Some(content);
                for &p in &points {
                    if holds(content, p, 18.0 * upm) {
                        grow(&mut bounds, p);
                    }
                }
                Self {
                    rect: bounds.unwrap_or(content),
                    framed: false,
                    upm,
                }
            }
        }
    }

    /// 宽和高，毫米。
    pub(super) fn size_mm(&self) -> (f64, f64) {
        (
            (self.rect.2 - self.rect.0) / self.upm,
            (self.rect.3 - self.rect.1) / self.upm,
        )
    }

    /// 原图的图纸照原样大小当 `.pid` 的页面时，页面有多大（宽、高，毫米）：就是原图的图纸，加长的图幅也是；
    /// 离标准图幅不到 3 毫米的取标准图幅，和写进 `.pid` 的纸张一致。
    ///
    /// 图上没画图框（范围是按内容估的）、或者大小不像一张图纸的返回空，这样的图还用模板的图幅。图纸的对角要
    /// 不到两米：图纸对象表里范围盒的量程，SPPID 自己存的图里只见过一米和两米的。
    pub(super) fn own_page_mm(&self) -> Option<(f64, f64)> {
        if !self.framed {
            return None;
        }
        let (w, h) = self.size_mm();
        let a_sheet = w >= OWN_PAGE_MIN_MM.0 && h >= OWN_PAGE_MIN_MM.1;
        (a_sheet && w.hypot(h) < OWN_PAGE_REACH_MM).then(|| stated_paper_mm(w, h))
    }

    /// 这么大的图纸用种子包里的哪个空白模板。
    pub(super) fn template_name(&self) -> &'static str {
        let (w, h) = self.size_mm();
        if w <= 430.0 && h <= 305.0 {
            "A3-W-New.pid"
        } else if w <= 605.0 && h <= 430.0 {
            "A2-W-New.pid"
        } else if w <= 855.0 && h <= 605.0 {
            "A1-W-New.pid"
        } else {
            "A0-W-New.pid"
        }
    }
}

/// 原图上的点落在模板页面上的位置，毫米，从页面左下角量起。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct SheetLayout {
    upm: f64,
    scale: f64,
    offset_mm: (f64, f64),
}

impl SheetLayout {
    pub(super) fn new(paper: &SourcePaper, page_mm: (f64, f64)) -> Self {
        let upm = paper.upm.max(1e-6);
        let as_drawn = Self {
            upm,
            scale: 1.0,
            offset_mm: (0.0, 0.0),
        };
        let (min_x, min_y) = (paper.rect.0 / upm, paper.rect.1 / upm);
        let (max_x, max_y) = (paper.rect.2 / upm, paper.rect.3 / upm);
        let (span_x, span_y) = ((max_x - min_x).max(1.0), (max_y - min_y).max(1.0));
        let (page_w, page_h) = page_mm;
        let centred = |scale: f64| Self {
            upm,
            scale,
            offset_mm: (
                (page_w - span_x * scale) * 0.5 - min_x * scale,
                (page_h - span_y * scale) * 0.5 - min_y * scale,
            ),
        };
        if paper.framed {
            // 图框贴到页面上：和页面一样大的原样放，不一样大的等比缩放到刚好放满。
            let fit = (page_w / span_x).min(page_h / span_y);
            let same_size = (fit - 1.0).abs() <= 0.02;
            if same_size && min_x.abs() <= 3.0 && min_y.abs() <= 3.0 {
                return as_drawn;
            }
            return centred(if same_size { 1.0 } else { fit });
        }
        // 没有图框可依：内容本来就在页面里的原样放，否则居中，放不下就缩小。
        if min_x >= 2.0 && min_y >= 2.0 && max_x <= page_w - 2.0 && max_y <= page_h - 2.0 {
            return as_drawn;
        }
        let margin = 10.0;
        let avail_w = (page_w - 2.0 * margin).max(50.0);
        let avail_h = (page_h - 2.0 * margin).max(50.0);
        centred((avail_w / span_x).min(avail_h / span_y).min(1.0))
    }

    pub(super) fn map(&self, point: (f64, f64)) -> (f64, f64) {
        (
            point.0 / self.upm * self.scale + self.offset_mm.0,
            point.1 / self.upm * self.scale + self.offset_mm.1,
        )
    }

    /// 一个图纸单位在页面上是多少毫米。
    pub(super) fn mm_per_unit(&self) -> f64 {
        self.scale / self.upm
    }

    /// 整张图在页面上放大或缩小了多少。
    pub(super) fn scale(&self) -> f64 {
        self.scale
    }
}

/// 原图上的一处文字。
#[derive(Debug, Clone, PartialEq)]
pub(super) struct SourceLetter {
    pub handle: u64,
    /// 内容，去掉首尾空白；多行文字的换行当空格。配位号、线号时按它认字。
    pub value: String,
    /// 写进 `.pid` 的字：`%%c` 这类代码换成它代表的字符；多行文字是第一行。
    pub text: String,
    /// 这行字对着摆的那个点：左对齐的是左端，居中的是正中，右对齐的是右端；竖向在字的半高处。
    /// 图纸单位。
    pub at: (f64, f64),
    pub anchor: TextAnchor,
    /// 写字的方向，弧度。
    pub rotation: f64,
    /// 字高，图纸单位。
    pub height: f64,
    /// 字体。原图的文字样式写了 TrueType 字体就是它；用的是 SHX 字体的（`.pid` 里没有对应的），
    /// 有汉字取宋体，没有取 Arial。
    pub font: String,
    /// 字宽系数：单行文字是它自己的，多行文字取它的文字样式的。
    pub width: f64,
    /// 原图上看不看得见：图层关着、冻结、不打印的看不见。
    pub shown: bool,
    /// 多行文字第一行之后的各行，和各自对着摆的点。
    pub more: Vec<(String, (f64, f64))>,
    /// 这处字是块引用画出来的（块里的文字、块引用带的属性）时，是模型空间里的哪个块引用；这时 `handle`
    /// 是它的编号（[`BlockText::key`]），不是实体的句柄。模型空间里自己的文字为空。
    pub within: Option<u64>,
}

/// 块引用画出来的字的编号从这里起，不和实体的句柄重。
const BLOCK_TEXT_KEY: u64 = 1 << 63;

/// 平面上的一个摆放：块里的点放到图上，`图上的点 = x · x 轴 + y · y 轴 + 平移`。块引用套块引用时一层层接起来。
#[derive(Debug, Clone, Copy)]
struct Placement {
    /// 块里的 x 轴、y 轴落到图上的方向和长度。
    x_axis: (f64, f64),
    y_axis: (f64, f64),
    shift: (f64, f64),
}

impl Placement {
    const IDENTITY: Self = Self {
        x_axis: (1.0, 0.0),
        y_axis: (0.0, 1.0),
        shift: (0.0, 0.0),
    };

    /// 一个块引用把块里的点放到它所在的图上：先减基点，再缩放、旋转，最后挪到插入点。和 [`placed`] 是一回事。
    fn of(insert: &Insert, base: (f64, f64)) -> Self {
        let (sin, cos) = insert.rotation.sin_cos();
        let (sx, sy) = (insert.x_scale(), insert.y_scale());
        let x_axis = (sx * cos, sx * sin);
        let y_axis = (-sy * sin, sy * cos);
        Self {
            x_axis,
            y_axis,
            shift: (
                insert.insert_point.x - base.0 * x_axis.0 - base.1 * y_axis.0,
                insert.insert_point.y - base.0 * x_axis.1 - base.1 * y_axis.1,
            ),
        }
    }

    fn vector(&self, v: (f64, f64)) -> (f64, f64) {
        (
            v.0 * self.x_axis.0 + v.1 * self.y_axis.0,
            v.0 * self.x_axis.1 + v.1 * self.y_axis.1,
        )
    }

    fn point(&self, p: (f64, f64)) -> (f64, f64) {
        let v = self.vector(p);
        (v.0 + self.shift.0, v.1 + self.shift.1)
    }

    /// 先按 `inner` 放，再按自己放。
    fn after(&self, inner: &Self) -> Self {
        Self {
            x_axis: self.vector(inner.x_axis),
            y_axis: self.vector(inner.y_axis),
            shift: self.point(inner.shift),
        }
    }

    /// 朝 `rotation` 方向写、高 `height` 的字放过去以后：方向、字高，和字宽系数变成原来的多少倍。
    fn lettering(&self, rotation: f64, height: f64) -> (f64, f64, f64) {
        let (sin, cos) = rotation.sin_cos();
        let along = self.vector((cos, sin));
        let up = self.vector((-sin, cos));
        let (stretch, lift) = (along.0.hypot(along.1), up.0.hypot(up.1));
        let turned = if stretch > 0.0 {
            along.1.atan2(along.0)
        } else {
            rotation
        };
        let widened = if lift > 0.0 { stretch / lift } else { 1.0 };
        (turned, height * lift, widened)
    }

    fn moved(&self, p: Vector3) -> Vector3 {
        let at = self.point((p.x, p.y));
        Vector3::new(at.0, at.1, p.z)
    }
}

/// 块里的一处单行文字，照 `placement` 放到图上。
fn placed_text(text: &Text, placement: &Placement) -> Text {
    let (rotation, height, widened) = placement.lettering(text.rotation, text.height.abs());
    let mut placed = text.clone();
    placed.insertion_point = placement.moved(text.insertion_point);
    placed.alignment_point = text.alignment_point.map(|point| placement.moved(point));
    placed.rotation = rotation;
    placed.height = height;
    placed.width_factor = text.width_factor * widened;
    placed
}

/// 块里的一处多行文字，照 `placement` 放到图上。
fn placed_mtext(text: &MText, placement: &Placement) -> MText {
    let (rotation, height, _) = placement.lettering(text.rotation, text.height.abs());
    let mut placed = text.clone();
    placed.insertion_point = placement.moved(text.insertion_point);
    placed.rotation = rotation;
    placed.height = height;
    placed
}

/// 块引用带的一个属性当一处单行文字看：内容是属性的值。
fn attribute_text(attribute: &AttributeEntity) -> Text {
    let mut text = Text::with_value(attribute.value.clone(), attribute.insertion_point);
    text.common = attribute.common.clone();
    text.alignment_point = Some(attribute.alignment_point);
    text.height = attribute.height;
    text.rotation = attribute.rotation;
    text.width_factor = attribute.width_factor;
    text.style = attribute.text_style.clone();
    text.horizontal_alignment = match attribute.horizontal_alignment {
        HorizontalAlignment::Left => TextHorizontalAlignment::Left,
        HorizontalAlignment::Center => TextHorizontalAlignment::Center,
        HorizontalAlignment::Right => TextHorizontalAlignment::Right,
        HorizontalAlignment::Aligned => TextHorizontalAlignment::Aligned,
        HorizontalAlignment::Middle => TextHorizontalAlignment::Middle,
        HorizontalAlignment::Fit => TextHorizontalAlignment::Fit,
    };
    text.vertical_alignment = match attribute.vertical_alignment {
        VerticalAlignment::Baseline => TextVerticalAlignment::Baseline,
        VerticalAlignment::Bottom => TextVerticalAlignment::Bottom,
        VerticalAlignment::Middle => TextVerticalAlignment::Middle,
        VerticalAlignment::Top => TextVerticalAlignment::Top,
    };
    text
}

/// 块引用画出来的一处字：块里的文字，或者块引用带的属性，已经放到图上。
pub(super) struct BlockText {
    /// 这处字的编号，当句柄用：不和实体的句柄重，同一张图每次数出来都一样。
    pub key: u64,
    /// 画它的那个模型空间里的块引用。
    pub within: u64,
    /// 放到图上以后的样子：单行文字或多行文字。属性算单行文字。
    pub entity: EntityType,
    /// 原图上看不看得见：块引用和块里这处字都看得见才算。
    pub shown: bool,
}

/// 模型空间里各个块引用画出来的字：块里的单行、多行文字（块里套的块也算，和展开线条时一样到四层为止），
/// 和块引用带的看得见的属性。块里的属性定义不算：它只是属性的样板，不画出来。
///
/// 图框、标题栏常常是一个块，标题栏里的字就在这里；带不带进 `.pid` 由 [`super::loose::carry_loose`] 定。
pub(super) fn block_texts(doc: &Document) -> Vec<BlockText> {
    let mut out = Vec::new();
    for entity in doc.model_space_entities() {
        if let EntityType::Insert(insert) = entity {
            let within = entity.common().handle.value();
            let shown = is_shown(doc, entity);
            insert_texts(
                doc,
                insert,
                &Placement::IDENTITY,
                0,
                shown,
                within,
                &mut out,
            );
        }
    }
    out
}

/// 一个块引用画出来的字。`outer` 是它所在的块（模型空间就是原样）放到图上的摆放。
fn insert_texts(
    doc: &Document,
    insert: &Insert,
    outer: &Placement,
    depth: usize,
    shown: bool,
    within: u64,
    out: &mut Vec<BlockText>,
) {
    let push = |entity: EntityType, shown: bool, out: &mut Vec<BlockText>| {
        out.push(BlockText {
            key: BLOCK_TEXT_KEY | out.len() as u64,
            within,
            entity,
            shown,
        });
    };
    // 属性跟着块引用存，位置已经是块引用所在的图上的
    for attribute in &insert.attributes {
        if !attribute.is_visible() || attribute.value.trim().is_empty() {
            continue;
        }
        let entity = EntityType::Text(placed_text(&attribute_text(attribute), outer));
        let seen = shown && is_shown(doc, &entity);
        push(entity, seen, out);
    }
    if depth >= 4 {
        return;
    }
    let Some(record) = doc.block_records.get(&insert.block_name) else {
        return;
    };
    let base = (record.base_point.x, record.base_point.y);
    let placement = outer.after(&Placement::of(insert, base));
    for member in doc.entities_in_block(&insert.block_name) {
        let seen = shown && is_shown(doc, member);
        match member {
            EntityType::Text(text) => {
                push(EntityType::Text(placed_text(text, &placement)), seen, out);
            }
            EntityType::MText(text) => {
                let placed = placed_mtext(text, &placement);
                push(EntityType::MText(Box::new(placed)), seen, out);
            }
            EntityType::Insert(nested) => {
                insert_texts(doc, nested, &placement, depth + 1, seen, within, out);
            }
            _ => {}
        }
    }
}

/// 单行文字写出来的样子：`%%c`、`%%d` 这类代码换成它代表的字符，划线的开关去掉。
pub(super) fn as_written(value: &str) -> String {
    let plain = parse_plain_text(value)
        .to_plain_text()
        .replace(['\r', '\n'], " ");
    let plain = plain.trim();
    if plain.is_empty() {
        value.to_string()
    } else {
        plain.to_string()
    }
}

/// 字体文件名对到 Windows 里的字体名，只认常见的几个；别的文件不猜它叫什么。
fn font_of_file(file: &str) -> Option<&'static str> {
    const KNOWN: [(&str, &str); 8] = [
        ("arial.ttf", "Arial"),
        ("arialn.ttf", "Arial Narrow"),
        ("simsun.ttc", "SimSun"),
        ("simhei.ttf", "SimHei"),
        ("simkai.ttf", "KaiTi"),
        ("simfang.ttf", "FangSong"),
        ("times.ttf", "Times New Roman"),
        ("msyh.ttc", "Microsoft YaHei"),
    ];
    let lower = file.trim().to_lowercase();
    KNOWN
        .iter()
        .find(|(name, _)| *name == lower)
        .map(|(_, font)| *font)
}

/// 原图一处字用的字体。文字样式里写了 TrueType 字体就用它；样式用的是 SHX 字体、或者找不到
/// 样式的，按内容取：有汉字用宋体，没有用 Arial。
fn face_of(doc: &Document, style: &str, value: &str) -> String {
    let stated = doc.text_styles.get(style).and_then(|style| {
        let named = style.true_type_font.trim();
        if !named.is_empty() && !named.to_lowercase().ends_with(".shx") {
            return Some(named.to_string());
        }
        font_of_file(&style.font_file).map(str::to_string)
    });
    stated.unwrap_or_else(|| {
        if value.is_ascii() {
            "Arial".to_string()
        } else {
            "SimSun".to_string()
        }
    })
}

/// 从 `origin` 顺着字的“上”方向走 `up`。
fn lifted(origin: (f64, f64), up: f64, rotation: f64) -> (f64, f64) {
    let (sin, cos) = rotation.sin_cos();
    (origin.0 - up * sin, origin.1 + up * cos)
}

/// 原图上的文字：模型空间里自己的，按句柄、按内容都找得到；块引用画出来的（[`block_texts`]）排在后面，
/// 只在带其余文字时用，配位号、线号时不找它们。
pub(super) struct Lettering {
    letters: Vec<SourceLetter>,
    by_handle: BTreeMap<u64, usize>,
}

impl Lettering {
    pub(super) fn of(doc: &Document) -> Self {
        let mut letters = Vec::new();
        let from_blocks = block_texts(doc);
        let own = doc.model_space_entities().map(|entity| {
            let handle = entity.common().handle.value();
            (entity, handle, is_shown(doc, entity), None::<u64>)
        });
        let drawn = from_blocks
            .iter()
            .map(|text| (&text.entity, text.key, text.shown, Some(text.within)));
        for (entity, handle, shown, within) in own.chain(drawn) {
            let letter = match entity {
                EntityType::Text(text) => {
                    let value = text.value.trim();
                    if value.is_empty() {
                        continue;
                    }
                    let height = text.height.abs();
                    let insertion = (text.insertion_point.x, text.insertion_point.y);
                    // 左对齐、落在基线上的字只有插入点；别的对齐方式另带一个对齐点，字是对着它摆的
                    let aligned = text.alignment_point.map(|p| (p.x, p.y)).filter(|p| {
                        (p.0 - insertion.0).abs() > 1e-9 || (p.1 - insertion.1).abs() > 1e-9
                    });
                    let (origin, anchor) = match (aligned, text.horizontal_alignment) {
                        (
                            Some(point),
                            TextHorizontalAlignment::Center | TextHorizontalAlignment::Middle,
                        ) => (point, TextAnchor::Centre),
                        (Some(point), TextHorizontalAlignment::Right) => (point, TextAnchor::Right),
                        _ => (insertion, TextAnchor::Left),
                    };
                    // 对着摆的那个点离字的半高处有多远
                    let on_point = anchor != TextAnchor::Left;
                    let in_the_middle =
                        matches!(text.horizontal_alignment, TextHorizontalAlignment::Middle)
                            || matches!(text.vertical_alignment, TextVerticalAlignment::Middle);
                    let up = if on_point && in_the_middle {
                        0.0
                    } else if on_point
                        && matches!(text.vertical_alignment, TextVerticalAlignment::Top)
                    {
                        -height * 0.5
                    } else {
                        height * 0.5
                    };
                    SourceLetter {
                        handle,
                        value: value.to_string(),
                        text: as_written(value),
                        at: lifted(origin, up, text.rotation),
                        anchor,
                        rotation: text.rotation,
                        height,
                        font: face_of(doc, &text.style, value),
                        width: text.width_factor,
                        shown,
                        more: Vec::new(),
                        within,
                    }
                }
                EntityType::MText(text) => {
                    let cleaned = text.value.replace("\\P", " ");
                    let value = cleaned.trim();
                    if value.is_empty() {
                        continue;
                    }
                    // 一段一行，格式代码去掉；空行占位置但不写
                    let lines: Vec<String> = parse_mtext(&text.value, true)
                        .paragraphs
                        .iter()
                        .map(|paragraph| paragraph.to_plain_text().trim().to_string())
                        .collect();
                    let height = text.height.abs();
                    // AutoCAD 多行文字的行距是字高的 5/3，再乘行距系数
                    let factor = if text.line_spacing_factor > 0.0 {
                        text.line_spacing_factor
                    } else {
                        1.0
                    };
                    let pitch = height * factor * 5.0 / 3.0;
                    let tall = height + pitch * lines.len().saturating_sub(1) as f64;
                    let anchor = match text.attachment_point {
                        AttachmentPoint::TopLeft
                        | AttachmentPoint::MiddleLeft
                        | AttachmentPoint::BottomLeft => TextAnchor::Left,
                        AttachmentPoint::TopRight
                        | AttachmentPoint::MiddleRight
                        | AttachmentPoint::BottomRight => TextAnchor::Right,
                        _ => TextAnchor::Centre,
                    };
                    // 第一行的半高处离对齐点多远
                    let first_up = match text.attachment_point {
                        AttachmentPoint::TopLeft
                        | AttachmentPoint::TopCenter
                        | AttachmentPoint::TopRight => -height * 0.5,
                        AttachmentPoint::BottomLeft
                        | AttachmentPoint::BottomCenter
                        | AttachmentPoint::BottomRight => tall - height * 0.5,
                        _ => (tall - height) * 0.5,
                    };
                    let attached = (text.insertion_point.x, text.insertion_point.y);
                    let mut placed_lines = lines
                        .into_iter()
                        .enumerate()
                        .filter(|(_, line)| !line.is_empty())
                        .map(|(row, line)| {
                            let up = first_up - pitch * row as f64;
                            (line, lifted(attached, up, text.rotation))
                        });
                    let Some((first, at)) = placed_lines.next() else {
                        continue;
                    };
                    SourceLetter {
                        handle,
                        value: value.to_string(),
                        text: first,
                        at,
                        anchor,
                        rotation: text.rotation,
                        height,
                        font: face_of(doc, &text.style, value),
                        width: doc
                            .text_styles
                            .get(&text.style)
                            .map_or(1.0, |style| style.width_factor),
                        shown,
                        more: placed_lines.collect(),
                        within,
                    }
                }
                _ => continue,
            };
            letters.push(letter);
        }
        let by_handle = letters
            .iter()
            .enumerate()
            .map(|(index, letter)| (letter.handle, index))
            .collect();
        Self::fit_instrument_rows(doc, &mut letters);
        Self { letters, by_handle }
    }

    /// Keep the lower row inside its source bubble when the substitute font
    /// measures wider than the drafting font. Unrelated table text stays put.
    fn fit_instrument_rows(doc: &Document, letters: &mut [SourceLetter]) {
        let circles: Vec<_> = doc
            .model_space_entities()
            .filter_map(|entity| {
                let EntityType::Circle(c) = entity else {
                    return None;
                };
                let common = entity.common();
                (!common.invisible
                    && !common.layer.eq_ignore_ascii_case("Defpoints")
                    && !doc
                        .layers
                        .get(&common.layer)
                        .is_some_and(|l| !l.is_visible() || !l.is_plottable)
                    && c.radius.is_finite()
                    && c.radius > 0.)
                    .then_some((c.center.x, c.center.y, c.radius))
            })
            .collect();
        let mut edits = std::collections::BTreeMap::new();
        for (x, y, r) in circles {
            let mut upper = Vec::new();
            let mut lower = Vec::new();
            for (i, l) in letters.iter().enumerate() {
                if !l.shown
                    || l.within.is_some()
                    || !l.more.is_empty()
                    || l.rotation.abs() > 0.02
                    || !(0.32..=0.66).contains(&(l.height / r))
                {
                    continue;
                }
                let (left, right) = match l.anchor {
                    TextAnchor::Left => (-1.22, 0.05),
                    TextAnchor::Centre => (-0.24, 0.24),
                    TextAnchor::Right => (-0.05, 1.22),
                };
                let dx = (l.at.0 - x) / r;
                let dy = (l.at.1 - y) / r;
                if !(left..=right).contains(&dx) {
                    continue;
                }
                if (0.05..0.68).contains(&dy)
                    && (2..=5).contains(&l.value.len())
                    && l.value.bytes().all(|c| c.is_ascii_uppercase())
                {
                    upper.push(i)
                }
                if (-0.68..0.01).contains(&dy)
                    && (6..=10).contains(&l.value.len())
                    && l.value.bytes().all(|c| c.is_ascii_alphanumeric())
                    && l.value.bytes().filter(|c| c.is_ascii_digit()).count() >= 5
                {
                    lower.push(i)
                }
            }
            if let ([u], [v]) = (upper.as_slice(), lower.as_slice()) {
                for (index, sign) in [(*u, 1.), (*v, -1.)] {
                    edits
                        .entry(index)
                        .and_modify(|a| *a = None)
                        .or_insert(Some((x, y, r, sign)));
                }
            }
        }
        for (i, change) in edits {
            let Some((x, y, r, sign)) = change else {
                continue;
            };
            let l = &mut letters[i];
            l.anchor = TextAnchor::Centre;
            l.at = (x, y + sign * 0.34 * r);
            l.height = l.height.min(0.41 * r);
            let width = if l.width > 0. { l.width } else { 1. };
            l.width = width.min(1.47 * r / (l.value.len() as f64 * 0.74 * l.height));
        }
    }
    pub(super) fn by_handle(&self, handle: u64) -> Option<&SourceLetter> {
        self.by_handle
            .get(&handle)
            .map(|index| &self.letters[*index])
    }

    /// 模型空间里内容是 `value` 的字里离 `near` 最近、又不在 `taken` 里的一处。
    pub(super) fn nearest(
        &self,
        value: &str,
        near: (f64, f64),
        taken: &BTreeSet<u64>,
    ) -> Option<&SourceLetter> {
        let wanted = value.trim();
        let gap = |letter: &SourceLetter| (letter.at.0 - near.0).hypot(letter.at.1 - near.1);
        self.letters
            .iter()
            .filter(|letter| letter.within.is_none())
            .filter(|letter| letter.value == wanted && !taken.contains(&letter.handle))
            .min_by(|a, b| gap(a).total_cmp(&gap(b)))
    }

    /// 原图模型空间里有没有内容是 `value` 的字。
    pub(super) fn says(&self, value: &str) -> bool {
        let wanted = value.trim();
        self.letters
            .iter()
            .any(|letter| letter.within.is_none() && letter.value == wanted)
    }
}

/// 写进 `.pid` 的一处位号或线号，和它在原图里的出处。
#[derive(Debug, Clone)]
pub(super) struct PlacedLabel {
    pub spec: AddedTextSpec,
    pub owner: Option<u32>,
    /// 照着写的那处原图文字；原图里没找到对应的字时为空。
    pub handle: Option<u64>,
    /// 原图里的位置：照着写的是那处字所在的点，否则是识别给的定位点。图纸单位。
    pub near: (f64, f64),
}

/// 页面上不到这么高的字算看不见，毫米。SPPID 导出的图里有一批 0.254 毫米高的字，原图上就是一个点。
pub(super) const LEGIBLE_MM: f64 = 0.5;

/// 把位号和线号写进 `.pid`：原图里有对应的字就照原图写，写在原图的位置上、朝原图的方向、
/// 从原图对齐的那一头写起。原图里的一处字只写一次。
pub(super) struct LabelWriter<'a> {
    lettering: &'a Lettering,
    layout: &'a SheetLayout,
    page_mm: (f64, f64),
    style_index: u32,
    lettered: BTreeSet<u64>,
    labels: Vec<PlacedLabel>,
    /// 已经有符号照原图的字写过的位号。
    said: BTreeSet<String>,
    /// 原图里没有自己的字的位号和符号的定位点，等符号都过完再定写不写。
    unlettered: Vec<(String, (f64, f64), Option<u32>)>,
    owner: Option<u32>,
}

impl<'a> LabelWriter<'a> {
    pub(super) fn new(
        lettering: &'a Lettering,
        layout: &'a SheetLayout,
        page_mm: (f64, f64),
        style_index: u32,
    ) -> Self {
        Self {
            lettering,
            layout,
            page_mm,
            style_index,
            lettered: BTreeSet::new(),
            labels: Vec::new(),
            said: BTreeSet::new(),
            unlettered: Vec::new(),
            owner: None,
        }
    }

    /// 到现在为止要写多少处字，还没定写不写的也算上。
    pub(super) fn written(&self) -> usize {
        self.labels.len() + self.unlettered.len()
    }

    /// 这处字在原图上看不看得见：图层开着，字也不是小到只剩一个点。没记字高的当看得见。
    fn legible(&self, letter: &SourceLetter) -> bool {
        letter.shown
            && !(letter.height > 0.0 && letter.height * self.layout.mm_per_unit() < LEGIBLE_MM)
    }

    /// 原图这处字写到页面上的样子：原图的字体和字宽，字高按页面的比例算。没记字高的不给，用模板的字。
    fn look_of(&self, letter: &SourceLetter) -> Option<TextLook> {
        let height_mm = letter.height * self.layout.mm_per_unit();
        if !(height_mm.is_finite() && height_mm > 0.0) {
            return None;
        }
        // 字宽取到百分之一；本来的宽度记 0
        let width = if letter.width.is_finite() && letter.width > 0.0 {
            (letter.width.clamp(0.3, 3.0) * 100.0).round() as u16 * 10
        } else {
            0
        };
        Some(TextLook {
            font: letter.font.clone(),
            height_mm: height_mm.clamp(TEXT_HEIGHT_MIN_MM, TEXT_HEIGHT_MAX_MM),
            width_permille: if width == 1000 { 0 } else { width },
        })
    }

    /// 照原图写这处字：原图的位置、方向、字高、字体、字宽，多行文字一行一处。写过的不再写；
    /// 原图上看不见的字不写。
    fn as_drawn(&mut self, letter: &SourceLetter) {
        if !self.lettered.insert(letter.handle) || !self.legible(letter) {
            return;
        }
        let look = self.look_of(letter);
        let lines = std::iter::once((&letter.text, letter.at))
            .chain(letter.more.iter().map(|(text, at)| (text, *at)));
        for (text, at) in lines {
            self.labels.push(PlacedLabel {
                owner: self.owner,
                spec: AddedTextSpec {
                    preferred_oid: None,
                    text: text.clone(),
                    insertion_mm: self.layout.map(at),
                    rotation_rad: letter.rotation,
                    anchor: letter.anchor,
                    style_index: self.style_index,
                    look: look.clone(),
                },
                handle: Some(letter.handle),
                near: at,
            });
        }
    }

    /// 原图里还没写过、看得见、又合 `which` 的字有多少处，多行文字按行数算。
    pub(super) fn unwritten(&self, which: impl Fn(&SourceLetter) -> bool) -> usize {
        self.lettering
            .letters
            .iter()
            .filter(|letter| {
                !self.lettered.contains(&letter.handle) && self.legible(letter) && which(letter)
            })
            .map(|letter| 1 + letter.more.len())
            .sum()
    }

    /// 原图里还没写过的字（说明、标注这些）也照原图写，`keep` 说哪些要带，最多写 `room` 处。
    /// 返回写了多少处、多少处因为放不下没写。要在位号、线号都写完以后调。
    pub(super) fn the_rest(
        &mut self,
        keep: impl Fn(&SourceLetter) -> bool,
        room: usize,
    ) -> (usize, usize) {
        let lettering = self.lettering;
        let before = self.labels.len();
        let mut left_out = 0;
        for letter in &lettering.letters {
            if self.lettered.contains(&letter.handle) || !self.legible(letter) || !keep(letter) {
                continue;
            }
            let lines = 1 + letter.more.len();
            if self.labels.len() - before + lines > room {
                left_out += lines;
                continue;
            }
            self.as_drawn(letter);
        }
        (self.labels.len() - before, left_out)
    }

    pub(super) fn owned_symbol_label(
        &mut self,
        oid: u32,
        handles: &[u64],
        label: Option<&str>,
        at: (f64, f64),
    ) {
        self.owner = Some(oid);
        self.symbol_label(handles, label, at);
        self.owner = None;
    }

    /// 一个符号的位号（或去向）文字。`handles` 是原图里属于它的实体：识别时配给它的位号文字，
    /// 和画它的那些实体（圆圈仪表的位号就写在圈里）；不是文字的不管。`at` 是符号的定位点。
    /// 原图里有这些字就照原图一处一处写；没有的按内容就近找；还找不到的留到 [`Self::finish`] 再定。
    pub(super) fn symbol_label(&mut self, handles: &[u64], label: Option<&str>, at: (f64, f64)) {
        let label = label.map(str::trim).filter(|label| !label.is_empty());
        let lettering = self.lettering;
        let drawn: Vec<&SourceLetter> = handles
            .iter()
            .filter_map(|handle| lettering.by_handle(*handle))
            .collect();
        if !drawn.is_empty() {
            for letter in drawn {
                self.as_drawn(letter);
            }
            self.said.extend(label.map(str::to_string));
            return;
        }
        let Some(label) = label else {
            return;
        };
        if let Some(letter) = lettering.nearest(label, at, &self.lettered) {
            self.as_drawn(letter);
            self.said.insert(label.to_string());
            return;
        }
        // An actuator may borrow the two rows in an adjacent bubble. Only
        // suppress the synthetic tag when exactly one local pair explains it.
        if let Some((prefix, number)) = label.split_once('-') {
            let mut pairs = Vec::new();
            for upper in lettering.letters.iter().filter(|l| {
                l.value == prefix
                    && self.legible(l)
                    && l.within.is_none()
                    && !self.lettered.contains(&l.handle)
            }) {
                let h = upper.height;
                if h <= 0.
                    || (upper.at.0 - at.0).hypot(upper.at.1 - at.1) > 6. * h
                    || upper.rotation.abs() > 0.02
                {
                    continue;
                }
                for lower in lettering.letters.iter().filter(|l| {
                    l.value == number
                        && self.legible(l)
                        && l.within.is_none()
                        && !self.lettered.contains(&l.handle)
                }) {
                    if (upper.at.0 - lower.at.0).abs() <= 2. * h
                        && (0.6 * h..=2.5 * h).contains(&(upper.at.1 - lower.at.1))
                        && lower.rotation.abs() <= 0.02
                        && (lower.height - h).abs() <= 0.3 * h
                    {
                        pairs.push((upper, lower));
                    }
                }
            }
            if let [(upper, lower)] = pairs.as_slice() {
                self.as_drawn(upper);
                self.as_drawn(lower);
                self.said.insert(label.to_owned());
                return;
            }
        }
        self.unlettered.push((label.to_string(), at, self.owner));
    }

    /// 一条管线的线号，`at` 是识别时取的位置。原图上一处线号可以管好几段管线，这处字只写一次：
    /// 已经写过就不再写。原图里根本没有这样的字，才写在 `at`。
    pub(super) fn line_label(&mut self, text: &str, at: (f64, f64)) {
        if let Some(letter) = self.lettering.nearest(text, at, &self.lettered) {
            self.as_drawn(letter);
            return;
        }
        if self.lettering.says(text) {
            return;
        }
        self.labels.push(PlacedLabel {
            owner: self.owner,
            spec: AddedTextSpec {
                preferred_oid: None,
                text: text.to_string(),
                insertion_mm: self.layout.map(at),
                rotation_rad: 0.0,
                anchor: TextAnchor::Centre,
                style_index: self.style_index,
                look: None,
            },
            handle: None,
            near: at,
        });
    }

    /// 写完。原图里没有自己的字的位号在这里定：阀门的位号是从旁边的仪表圆圈借来的，
    /// 圆圈的字已经照原图写了，就不再另写；哪个符号的字都没写过这个位号，才写在符号上方。
    pub(super) fn finish(mut self) -> Vec<PlacedLabel> {
        for (label, at, owner) in std::mem::take(&mut self.unlettered) {
            self.owner = owner;
            if self.said.contains(&label) {
                continue;
            }
            let above = self.layout.map(at);
            self.labels.push(PlacedLabel {
                owner: self.owner,
                spec: AddedTextSpec {
                    preferred_oid: None,
                    text: label,
                    insertion_mm: (above.0, (above.1 + 3.0).min(self.page_mm.1 - 4.0)),
                    rotation_rad: 0.0,
                    anchor: TextAnchor::Centre,
                    style_index: self.style_index,
                    look: None,
                },
                handle: None,
                near: at,
            });
        }
        self.labels
    }
}

/// 符号库里的符号怎么摆到页面上：
/// `页面上的点 = 插入点 + 比例 · 旋转 · 镜像 · 本体上的点`。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct SymbolPose {
    pub insertion_mm: (f64, f64),
    pub rotation_rad: f64,
    /// 本体先左右翻转，再旋转。
    pub mirrored: bool,
    pub scale: f64,
}

/// 一段圆弧的范围：两个端点，加上弧经过的上下左右四个象限点。
fn arc_extent(
    center: (f64, f64),
    radius: f64,
    start_angle: f64,
    end_angle: f64,
    clockwise: bool,
    rect: &mut Option<Rect>,
) {
    let on_arc = |angle: f64| {
        (
            center.0 + radius * angle.cos(),
            center.1 + radius * angle.sin(),
        )
    };
    grow(rect, on_arc(start_angle));
    grow(rect, on_arc(end_angle));
    let (from, to) = if clockwise {
        (end_angle, start_angle)
    } else {
        (start_angle, end_angle)
    };
    let mut sweep = (to - from).rem_euclid(TAU);
    if sweep == 0.0 {
        sweep = TAU;
    }
    for quarter in 0..4 {
        let angle = f64::from(quarter) * FRAC_PI_2;
        if (angle - from).rem_euclid(TAU) <= sweep {
            grow(rect, on_arc(angle));
        }
    }
}

/// 符号本体一个图元的范围。
fn primitive_extent(primitive: &SymbolPrimitive, rect: &mut Option<Rect>) {
    match primitive {
        SymbolPrimitive::Line { start, end } => {
            grow(rect, *start);
            grow(rect, *end);
        }
        SymbolPrimitive::Circle { center, radius } => {
            grow(rect, (center.0 - radius, center.1 - radius));
            grow(rect, (center.0 + radius, center.1 + radius));
        }
        SymbolPrimitive::Arc {
            center,
            radius,
            start_angle,
            end_angle,
            clockwise,
        } => arc_extent(*center, *radius, *start_angle, *end_angle, *clockwise, rect),
        SymbolPrimitive::Polyline { vertices, .. } => {
            for vertex in vertices {
                grow(rect, *vertex);
            }
        }
        // 控制点把曲线围在里面
        SymbolPrimitive::BSpline { poles, .. } => {
            for pole in poles {
                grow(rect, *pole);
            }
        }
        SymbolPrimitive::Boundary { members, .. } => {
            for member in members {
                primitive_extent(member, rect);
            }
        }
        // 文字不算，要有字体才量得出
        SymbolPrimitive::Text { .. } => {}
    }
}

/// 符号库里一个符号画出来的范围，毫米，以符号自己的原点为准。
fn library_extent_mm(library: &Path, rel_path: &str) -> Option<Rect> {
    let mut file = library.to_path_buf();
    for part in rel_path
        .trim()
        .trim_start_matches(['\\', '/'])
        .split(['\\', '/'])
    {
        if !part.is_empty() {
            file.push(part);
        }
    }
    if !file.is_file() {
        return None;
    }
    let body = read_symbol_geometry(&file).ok()?;
    let mut rect = None;
    for styled in body.displayed_primitives() {
        primitive_extent(&styled.primitive, &mut rect);
    }
    // 符号文件里的坐标是米
    rect.map(|(x0, y0, x1, y1)| (x0 * 1000.0, y0 * 1000.0, x1 * 1000.0, y1 * 1000.0))
}

/// 块名是不是就是符号库里这个符号的文件名。SPPID 导出的图是这样：块名是符号文件名的大写，
/// 文件名开头的空格换成下划线，同一个符号有几种块时后面跟一个序号。
fn names_the_symbol(block_name: &str, rel_path: &str) -> bool {
    let file = rel_path.rsplit(['\\', '/']).next().unwrap_or(rel_path);
    let stem = if file.to_ascii_lowercase().ends_with(".sym") {
        &file[..file.len() - 4]
    } else {
        file
    };
    let key = |name: &str| {
        name.trim()
            .trim_start_matches('_')
            .trim()
            .to_ascii_uppercase()
    };
    let (block, symbol) = (key(block_name), key(stem));
    !symbol.is_empty()
        && block
            .strip_prefix(&symbol)
            .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()))
}

/// 把符号库里的符号摆到它所代表的图形上。每个符号的本体范围只从符号库读一次。
pub(super) struct SymbolPlacer {
    library: Option<PathBuf>,
    extents: BTreeMap<String, Option<Rect>>,
}

impl SymbolPlacer {
    pub(super) fn new(library: Option<&Path>) -> Self {
        Self {
            library: library.map(Path::to_path_buf),
            extents: BTreeMap::new(),
        }
    }

    fn extent_mm(&mut self, rel_path: &str) -> Option<Rect> {
        if let Some(known) = self.extents.get(rel_path) {
            return *known;
        }
        let extent = self
            .library
            .as_deref()
            .and_then(|library| library_extent_mm(library, rel_path));
        self.extents.insert(rel_path.to_string(), extent);
        extent
    }

    /// 符号 `rel_path` 盖住图形 `graphic`（识别时给这个符号的图形外框，图纸单位）时该怎么摆。
    /// `entity` 是原图里对应的实体：是块引用时，转角、镜像和图形范围都照块引用自己的来；
    /// 块名就是这个符号的文件名时，比例也照它写的来。
    pub(super) fn pose(
        &mut self,
        doc: &Document,
        layout: &SheetLayout,
        rel_path: &str,
        graphic: Rect,
        entity: Option<Handle>,
    ) -> SymbolPose {
        let reference = entity
            .and_then(|handle| doc.get_entity(handle))
            .and_then(|entity| match entity {
                EntityType::Insert(insert) => Some(insert),
                _ => None,
            });
        let graphic = symbol_graphic(doc, entity, graphic);
        // 上下翻转等于左右翻转再转半圈。
        let (mut rotation, mirrored) = reference.map_or((0.0, false), |insert| {
            let (sx, sy) = (insert.x_scale(), insert.y_scale());
            let half_turn = if sy < 0.0 { PI } else { 0.0 };
            (insert.rotation + half_turn, (sx < 0.0) != (sy < 0.0))
        });
        // 按毫米画的图上，块名就是这个符号的文件名：块引用就是这个符号的摆放，比例和转角照它写的来。
        // 位置还是拿外框去对：导出的块，基点不一定在符号的原点上。
        let named = reference.is_some_and(|insert| {
            (layout.upm - 1.0).abs() < 1e-6 && names_the_symbol(&insert.block_name, rel_path)
        });
        let mm_per_unit = layout.mm_per_unit();
        let (graphic_w, graphic_h) = (
            (graphic.2 - graphic.0) * mm_per_unit,
            (graphic.3 - graphic.1) * mm_per_unit,
        );
        let centre = layout.map(((graphic.0 + graphic.2) * 0.5, (graphic.1 + graphic.3) * 0.5));
        let body = self
            .extent_mm(rel_path)
            .filter(|body| (body.2 - body.0).max(body.3 - body.1) > 1e-6);
        let Some(body) = body else {
            // 符号库里查不到这个符号有多大：放在图形正中，比例跟整张图走。
            return SymbolPose {
                insertion_mm: centre,
                rotation_rad: rotation,
                mirrored,
                scale: layout.scale(),
            };
        };
        let (body_w, body_h) = (body.2 - body.0, body.3 - body.1);

        // 哪个方向长：横的（1）、竖的（-1），还是差不多方的（0）。
        let lies = |w: f64, h: f64| -> i8 {
            if w > 1.3 * h {
                1
            } else if h > 1.3 * w {
                -1
            } else {
                0
            }
        };
        let quarters = (rotation / FRAC_PI_2).round();
        let on_its_side = (quarters as i64).rem_euclid(2) == 1;
        if !named && (rotation - quarters * FRAC_PI_2).abs() < 0.02 {
            // 符号和图形一横一竖，说明原图的图块和符号库的符号画的方向不一样，
            // 再转四分之一圈让它顺着图形。
            let body_lies = if on_its_side {
                -lies(body_w, body_h)
            } else {
                lies(body_w, body_h)
            };
            let graphic_lies = lies(graphic_w, graphic_h);
            if body_lies != 0 && graphic_lies != 0 && body_lies != graphic_lies {
                rotation += FRAC_PI_2;
            }
        }

        // 图形在页面上不到一毫米的量不准，比例不从它算。
        let measured = (graphic_w.max(graphic_h) >= 1.0)
            .then(|| graphic_w.max(graphic_h) / body_w.max(body_h));
        // 块引用自己写的比例，换到页面上。图纸按毫米画时它才和符号库的比例是一回事。
        let stated = reference
            .filter(|_| (layout.upm - 1.0).abs() < 1e-6)
            .map(|insert| insert.x_scale().abs() * layout.scale())
            .filter(|stated| *stated > 0.0);
        let scale = match (measured, stated) {
            // 块名就是这个符号：符号库的本体和块里画的不一定一样大，不拿外框去量。
            (_, Some(stated)) if named => stated,
            // 块名对不上、大小却差不多的，也当它引的是符号库的符号，比例以块引用写的为准：
            // 两边外框的量法不一样，只是差不多相等。
            (Some(measured), Some(stated)) if (measured / stated - 1.0).abs() < 0.12 => stated,
            (Some(measured), _) => measured,
            (None, Some(stated)) => stated,
            (None, None) => layout.scale(),
        };
        let scale = scale.clamp(0.02, 100.0);

        // 本体外框的中心对到图形外框的中心
        let body_x = (body.0 + body.2) * 0.5 * if mirrored { -1.0 } else { 1.0 };
        let body_y = (body.1 + body.3) * 0.5;
        let (sin, cos) = rotation.sin_cos();
        SymbolPose {
            insertion_mm: (
                centre.0 - scale * (cos * body_x - sin * body_y),
                centre.1 - scale * (sin * body_x + cos * body_y),
            ),
            rotation_rad: rotation,
            mirrored,
            scale,
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use document::entities::{Block, BlockEnd, Line};
    use document::tables::BlockRecord;
    use document::types::{Vector2, Vector3};

    pub(in crate::io::pid_convert) fn line(doc: &mut Document, a: (f64, f64), b: (f64, f64)) {
        let line = Line::from_points(Vector3::new(a.0, a.1, 0.0), Vector3::new(b.0, b.1, 0.0));
        doc.add_entity(EntityType::Line(line)).unwrap();
    }

    pub(in crate::io::pid_convert) fn border(doc: &mut Document, rect: Rect) {
        let mut outline = LwPolyline::from_points(vec![
            Vector2::new(rect.0, rect.1),
            Vector2::new(rect.2, rect.1),
            Vector2::new(rect.2, rect.3),
            Vector2::new(rect.0, rect.3),
        ]);
        outline.is_closed = true;
        doc.add_entity(EntityType::LwPolyline(outline)).unwrap();
    }

    /// 定义一个块：基点在原点，里面只有从 `(x0, y0)` 到 `(x1, y1)` 的一笔。
    pub(in crate::io::pid_convert) fn define_block(doc: &mut Document, name: &str, stroke: Rect) {
        let next = doc.next_handle();
        let (record_h, block_h, end_h) = (
            Handle::new(next),
            Handle::new(next + 1),
            Handle::new(next + 2),
        );
        let mut record = BlockRecord::new(name);
        record.handle = record_h;
        record.block_entity_handle = block_h;
        record.block_end_handle = end_h;
        doc.block_records.add(record).unwrap();
        let mut block = Block::new(name, Vector3::ZERO);
        block.common.handle = block_h;
        block.common.owner_handle = record_h;
        doc.add_entity(EntityType::Block(block)).unwrap();
        let mut end = BlockEnd::new();
        end.common.handle = end_h;
        end.common.owner_handle = record_h;
        doc.add_entity(EntityType::BlockEnd(end)).unwrap();
        let mut member = Line::from_points(
            Vector3::new(stroke.0, stroke.1, 0.0),
            Vector3::new(stroke.2, stroke.3, 0.0),
        );
        member.common.owner_handle = record_h;
        doc.add_entity(EntityType::Line(member)).unwrap();
    }

    /// 往已经定义的块里加一处左对齐的单行文字。
    pub(in crate::io::pid_convert) fn letter_in_block(
        doc: &mut Document,
        name: &str,
        value: &str,
        at: (f64, f64),
        height: f64,
    ) {
        let record = doc.block_records.get(name).unwrap().handle;
        let mut text = Text::with_value(value, Vector3::new(at.0, at.1, 0.0)).with_height(height);
        text.common.owner_handle = record;
        doc.add_entity(EntityType::Text(text)).unwrap();
    }

    /// 一个已经知道某符号本体范围的摆放器，省得读符号库。
    fn placer_knowing(rel_path: &str, extent: Rect) -> SymbolPlacer {
        let mut placer = SymbolPlacer::new(None);
        placer.extents.insert(rel_path.to_string(), Some(extent));
        placer
    }

    /// 按这个摆法，本体外框落在页面上的范围。
    fn laid(pose: &SymbolPose, body: Rect) -> Rect {
        let (sin, cos) = pose.rotation_rad.sin_cos();
        let mut rect = None;
        for (x, y) in [
            (body.0, body.1),
            (body.0, body.3),
            (body.2, body.1),
            (body.2, body.3),
        ] {
            let x = if pose.mirrored { -x } else { x };
            grow(
                &mut rect,
                (
                    pose.insertion_mm.0 + pose.scale * (cos * x - sin * y),
                    pose.insertion_mm.1 + pose.scale * (sin * x + cos * y),
                ),
            );
        }
        rect.unwrap()
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    /// 一张按一毫米一百个单位画的 A3 图，图框外很远处丢着一个图块：
    /// 图纸范围取图框，不被那个图块带偏，模板选 A3。
    #[test]
    fn the_paper_is_the_border_the_sheet_draws_and_not_a_block_left_far_off_it() {
        let mut doc = Document::new();
        border(&mut doc, (0.0, 0.0, 42_000.0, 29_700.0));
        for row in 0..8 {
            let y = 4_000.0 + 2_500.0 * f64::from(row);
            line(&mut doc, (5_000.0, y), (36_000.0, y));
        }
        define_block(&mut doc, "STRAY", (-300.0, 0.0, 300.0, 0.0));
        let stray = Insert::new("STRAY", Vector3::new(1_066_000.0, 443_000.0, 0.0));
        doc.add_entity(EntityType::Insert(stray)).unwrap();

        let paper = SourcePaper::of(&doc);
        assert!(paper.framed, "{paper:?}");
        assert_eq!(paper.rect, (0.0, 0.0, 42_000.0, 29_700.0));
        let (w, h) = paper.size_mm();
        assert!(close(w, 420.0) && close(h, 297.0), "{w} x {h}");
        assert_eq!(paper.template_name(), "A3-W-New.pid");
    }

    /// 和页面一样大的图纸原样贴上去；比页面小的图纸放大到贴满，图纸的角对着页面的角。
    #[test]
    fn the_paper_is_laid_over_the_page() {
        let a3 = SourcePaper {
            rect: (1_000.0, 2_000.0, 43_000.0, 31_700.0),
            framed: true,
            upm: 100.0,
        };
        let same = SheetLayout::new(&a3, (420.0, 297.0));
        assert!(close(same.scale(), 1.0));
        let corner = same.map((1_000.0, 2_000.0));
        assert!(close(corner.0, 0.0) && close(corner.1, 0.0), "{corner:?}");

        let grown = SheetLayout::new(&a3, (840.0, 594.0));
        assert!(close(grown.scale(), 2.0));
        let corner = grown.map((43_000.0, 31_700.0));
        assert!(
            close(corner.0, 840.0) && close(corner.1, 594.0),
            "{corner:?}"
        );
        let middle = grown.map((22_000.0, 16_850.0));
        assert!(
            close(middle.0, 420.0) && close(middle.1, 297.0),
            "{middle:?}"
        );
    }

    /// 一个转了四分之一圈又镜像的块引用：符号照它的转角和镜像摆，正好盖住它画的图形。
    #[test]
    fn a_symbol_takes_the_turn_and_the_flip_of_the_reference_it_stands_for() {
        let mut doc = Document::new();
        // 一个长 6 的阀门，原点离左端 1。
        define_block(&mut doc, "VALVE", (-1.0, 0.0, 5.0, 2.0));
        let reference = Insert::new("VALVE", Vector3::new(100.0, 50.0, 0.0))
            .with_scale(-1.0, 1.0, 1.0)
            .with_rotation(FRAC_PI_2);
        let handle = doc.add_entity(EntityType::Insert(reference)).unwrap();
        let EntityType::Insert(reference) = doc.get_entity(handle).unwrap() else {
            unreachable!()
        };
        let graphic = insert_box(&doc, reference, 0).unwrap();

        let layout = SheetLayout::new(
            &SourcePaper {
                rect: (0.0, 0.0, 841.0, 594.0),
                framed: true,
                upm: 1.0,
            },
            (841.0, 594.0),
        );
        let body = (-1.0, 0.0, 5.0, 2.0);
        let mut placer = placer_knowing("Valves\\Valve.sym", body);
        let pose = placer.pose(&doc, &layout, "Valves\\Valve.sym", graphic, Some(handle));

        assert!(pose.mirrored);
        assert!(close(pose.rotation_rad, FRAC_PI_2));
        assert!(close(pose.scale, 1.0));
        assert!(
            close(pose.insertion_mm.0, 100.0) && close(pose.insertion_mm.1, 50.0),
            "{pose:?}"
        );
        let over = laid(&pose, body);
        for (got, want) in [
            (over.0, graphic.0),
            (over.1, graphic.1),
            (over.2, graphic.2),
            (over.3, graphic.3),
        ] {
            assert!(close(got, want), "{over:?} against {graphic:?}");
        }
    }

    /// 散线画的设备，比符号库的符号大一倍，而且符号是横的、它是竖的：
    /// 符号转成顺着它的方向，放大到它的大小，中心对中心，不管符号自己的原点在哪。
    #[test]
    fn a_symbol_is_sized_and_centred_on_loose_geometry() {
        let doc = Document::new();
        let layout = SheetLayout::new(
            &SourcePaper {
                rect: (0.0, 0.0, 841.0, 594.0),
                framed: true,
                upm: 1.0,
            },
            (841.0, 594.0),
        );
        // 一个宽 40、高 10 的容器，原点在左下角。
        let body = (0.0, 0.0, 40.0, 10.0);
        let graphic = (200.0, 100.0, 220.0, 180.0);
        let mut placer = placer_knowing("Vessels\\Drum.sym", body);
        let pose = placer.pose(&doc, &layout, "Vessels\\Drum.sym", graphic, None);

        assert!(!pose.mirrored);
        assert!(close(pose.rotation_rad, FRAC_PI_2));
        assert!(close(pose.scale, 2.0));
        let over = laid(&pose, body);
        for (got, want) in [
            (over.0, graphic.0),
            (over.1, graphic.1),
            (over.2, graphic.2),
            (over.3, graphic.3),
        ] {
            assert!(close(got, want), "{over:?} against {graphic:?}");
        }
    }

    /// 识别给设备的范围把贴着它的线也算了进去，比块引用自己大得多：
    /// 符号按块引用自己的范围摆，不跟着放大，也不被带偏。块名和符号名不是一回事。
    #[test]
    fn a_block_reference_is_measured_by_what_it_draws_itself() {
        let mut doc = Document::new();
        define_block(&mut doc, "P-101", (-5.0, -8.0, 5.0, 8.0));
        let reference = Insert::new("P-101", Vector3::new(300.0, 200.0, 0.0));
        let handle = doc.add_entity(EntityType::Insert(reference)).unwrap();
        let layout = SheetLayout::new(
            &SourcePaper {
                rect: (0.0, 0.0, 841.0, 594.0),
                framed: true,
                upm: 1.0,
            },
            (841.0, 594.0),
        );
        let body = (-5.0, -8.0, 5.0, 8.0);
        let mut placer = placer_knowing("Pumps\\Pump.sym", body);
        let pose = placer.pose(
            &doc,
            &layout,
            "Pumps\\Pump.sym",
            (180.0, 130.0, 420.0, 270.0),
            Some(handle),
        );
        assert!(
            close(pose.scale, 1.0) && close(pose.rotation_rad, 0.0),
            "{pose:?}"
        );
        assert!(
            close(pose.insertion_mm.0, 300.0) && close(pose.insertion_mm.1, 200.0),
            "{pose:?}"
        );
    }

    /// 缩小的图上一个很小的标注块，图形在页面上不到一毫米，块名和符号名也不是一回事：
    /// 比例照块引用的比例和整张图的比例来，本体还是对到图形上，哪怕本体画在离符号原点
    /// 很远的地方。
    #[test]
    fn a_tiny_block_on_a_shrunk_sheet_still_lands_on_its_graphic() {
        let mut doc = Document::new();
        define_block(&mut doc, "NOTE-7", (107.0, 139.0, 108.2, 140.2));
        let reference = Insert::new("NOTE-7", Vector3::new(700.0, 400.0, 0.0));
        let handle = doc.add_entity(EntityType::Insert(reference)).unwrap();
        let layout = SheetLayout::new(
            &SourcePaper {
                rect: (0.0, 0.0, 1_800.0, 841.0),
                framed: true,
                upm: 1.0,
            },
            (1_189.0, 841.0),
        );
        let shrink = layout.scale();
        assert!(shrink < 0.67, "{shrink}");
        let body = (107.0, 139.0, 108.2, 140.2);
        let mut placer = placer_knowing("Labels\\Remark.sym", body);
        let pose = placer.pose(
            &doc,
            &layout,
            "Labels\\Remark.sym",
            (807.0, 539.0, 808.2, 540.2),
            Some(handle),
        );
        assert!(close(pose.scale, shrink), "{pose:?}");
        let over = laid(&pose, body);
        let want = layout.map((807.6, 539.6));
        assert!(
            close((over.0 + over.2) * 0.5, want.0) && close((over.1 + over.3) * 0.5, want.1),
            "{over:?} against {want:?}"
        );
    }

    /// 块名就是符号的文件名（后面可以跟序号）：比例和转角照块引用写的来。符号库的本体比块里
    /// 画的多出一截，比例不拿外框去量；位置还是本体外框的中心对图形外框的中心。
    #[test]
    fn a_block_named_after_the_symbol_keeps_the_scale_the_reference_states() {
        let mut doc = Document::new();
        define_block(&mut doc, "PULSATION DAMPER1", (0.0, 0.0, 6.0, 0.0));
        let reference = Insert::new("PULSATION DAMPER1", Vector3::new(315.0, 394.0, 0.0))
            .with_scale(0.5, 0.5, 1.0)
            .with_rotation(FRAC_PI_2);
        let handle = doc.add_entity(EntityType::Insert(reference)).unwrap();
        let layout = SheetLayout::new(
            &SourcePaper {
                rect: (0.0, 0.0, 841.0, 594.0),
                framed: true,
                upm: 1.0,
            },
            (841.0, 594.0),
        );
        // 符号库的本体往左多画了 19
        let mut placer =
            placer_knowing("Piping\\Misc\\Pulsation Damper.sym", (-19.0, 0.0, 6.0, 0.0));
        let pose = placer.pose(
            &doc,
            &layout,
            "Piping\\Misc\\Pulsation Damper.sym",
            (315.0, 394.0, 315.0, 397.0),
            Some(handle),
        );
        assert!(
            close(pose.scale, 0.5) && close(pose.rotation_rad, FRAC_PI_2) && !pose.mirrored,
            "{pose:?}"
        );
        // 图形是从 (315, 394) 往上 3 的一笔，中心 (315, 395.5)；本体中心在自己的 (-6.5, 0)，
        // 转过来再缩一半是往下 3.25。
        assert!(
            close(pose.insertion_mm.0, 315.0) && close(pose.insertion_mm.1, 398.75),
            "{pose:?}"
        );
    }

    #[test]
    fn a_block_name_is_matched_to_the_symbol_file_it_was_exported_from() {
        let path = "Piping\\Valves\\2 Way Common\\Ball Valve Type 2.sym";
        assert!(names_the_symbol("BALL VALVE TYPE 2", path));
        assert!(names_the_symbol("Ball Valve Type 21", path));
        assert!(!names_the_symbol("BALL VALVE TYPE 1", path));
        assert!(!names_the_symbol("BALL VALVE TYPE 2 OLD", path));
        assert!(!names_the_symbol("VALVE", path));
        // 文件名开头的空格在块名里是下划线
        assert!(names_the_symbol(
            "_OFF-UNIT SQ",
            "Piping/Labels/ Off-Unit SQ.sym"
        ));
        assert!(!names_the_symbol("", "Symbols\\.sym"));
    }

    /// 图上没画图框，文件头里记的图形范围是一张 A1 图纸：图纸范围取它，图上的东西原样落到
    /// 页面上，不按内容的范围居中或缩小。记的范围不像图纸时不算数。
    #[test]
    fn a_sheet_without_a_drawn_border_takes_the_paper_its_header_states() {
        let mut doc = Document::new();
        for row in 0..8 {
            let y = 20.0 + 70.0 * f64::from(row);
            line(&mut doc, (-5.0, y), (760.0, y));
        }
        let unframed = SourcePaper::of(&doc);
        assert!(!unframed.framed, "{unframed:?}");

        doc.header.model_space_extents_min = Vector3::new(-1.1, -1.6, 0.0);
        doc.header.model_space_extents_max = Vector3::new(842.5, 595.5, 0.0);
        let paper = SourcePaper::of(&doc);
        assert!(paper.framed, "{paper:?}");
        assert_eq!(paper.rect, (-1.1, -1.6, 842.5, 595.5));
        assert_eq!(paper.template_name(), "A1-W-New.pid");
        let layout = SheetLayout::new(&paper, (841.0, 594.0));
        let at = layout.map((-5.0, 20.0));
        assert!(close(at.0, -5.0) && close(at.1, 20.0), "{at:?}");

        doc.header.model_space_extents_max = Vector3::new(772.0, 520.0, 0.0);
        let odd = SourcePaper::of(&doc);
        assert!(!odd.framed, "{odd:?}");
    }

    #[test]
    fn missing_extents_use_matching_visible_paper_edges_only() {
        let drawing = |layer: &str, second: &str, height: f64, hidden: bool| {
            let mut doc = Document::new();
            doc.header.model_space_extents_min = Vector3::new(1e20, 1e20, 1e20);
            doc.header.model_space_extents_max = Vector3::new(-1e20, -1e20, -1e20);
            for (name, x, y, invisible) in [(layer, 420., 0., false), (second, 0., height, hidden)]
            {
                let mut edge = Line::from_points(Vector3::new(x, y, 0.), Vector3::ZERO);
                edge.common.layer = name.into();
                edge.common.invisible = invisible;
                doc.add_entity(EntityType::Line(edge)).unwrap();
            }
            for i in 1..=7 {
                let y = f64::from(i) * 35.;
                line(&mut doc, (20., y), (380., y));
            }
            doc
        };
        let mut doc = drawing("A", "A", 297., false);
        let paper = SourcePaper::of(&doc);
        assert_eq!(paper.own_page_mm(), Some((420., 297.)));
        doc.header.model_space_extents_min = Vector3::ZERO;
        doc.header.model_space_extents_max = Vector3::new(420., 297., 0.);
        assert_eq!(SourcePaper::of(&doc), paper);
        for other in [
            drawing("PIPE", "PIPE", 297., false),
            drawing("A", "PUB_TITLE", 297., false),
            drawing("A", "A", 210., false),
            drawing("A", "A", 297., true),
        ] {
            assert!(!SourcePaper::of(&other).framed);
        }
    }

    /// 原图的字写在哪一头、朝哪边，照着记下来：左对齐的记左端，居中的记正中，竖着写的方向跟着转；
    /// 记的点都在字的半高处。按内容找时取近的那处，用过的不再给。
    #[test]
    fn a_label_is_placed_from_the_end_the_drawing_letters_it_from() {
        use document::entities::Text;

        let mut doc = Document::new();
        // 左对齐、落在基线上，字高 3
        let left = Text::with_value("150-FW", Vector3::new(100.0, 50.0, 0.0)).with_height(3.0);
        let left_h = doc.add_entity(EntityType::Text(left)).unwrap().value();
        // 居中，对齐点在 (200, 80)，竖着写，字高 4
        let mut centred =
            Text::with_value("TG-0101", Vector3::new(195.0, 80.0, 0.0)).with_height(4.0);
        centred.horizontal_alignment = TextHorizontalAlignment::Center;
        centred.alignment_point = Some(Vector3::new(200.0, 80.0, 0.0));
        centred.rotation = FRAC_PI_2;
        let centred_h = doc.add_entity(EntityType::Text(centred)).unwrap().value();
        // 远处另有一处同样内容的字
        let far = Text::with_value("150-FW", Vector3::new(400.0, 50.0, 0.0)).with_height(3.0);
        let far_h = doc.add_entity(EntityType::Text(far)).unwrap().value();

        let lettering = Lettering::of(&doc);
        let left = lettering.by_handle(left_h).unwrap();
        assert_eq!(left.anchor, TextAnchor::Left);
        assert!(
            close(left.at.0, 100.0) && close(left.at.1, 51.5),
            "{left:?}"
        );
        assert!(close(left.rotation, 0.0));
        // 竖着写时字的“上”是页面的左边：半高处在对齐点左边 2
        let centred = lettering.by_handle(centred_h).unwrap();
        assert_eq!(centred.anchor, TextAnchor::Centre);
        assert!(
            close(centred.at.0, 198.0) && close(centred.at.1, 80.0),
            "{centred:?}"
        );
        assert!(close(centred.rotation, FRAC_PI_2));

        let mut taken = BTreeSet::new();
        let near = lettering
            .nearest(" 150-FW ", (120.0, 60.0), &taken)
            .unwrap();
        assert_eq!(near.handle, left_h);
        taken.insert(left_h);
        let next = lettering.nearest("150-FW", (120.0, 60.0), &taken).unwrap();
        assert_eq!(next.handle, far_h);
        taken.insert(far_h);
        assert!(lettering.nearest("150-FW", (120.0, 60.0), &taken).is_none());
    }

    /// 位号照原图的字写：两行拼成的位号一行一处，各在原图的位置上；两个符号共用的字只写一次；
    /// 位号是借来的、那处字已经写过的不另写；原图里哪儿都没有的位号写在符号上方。
    /// 线号按内容找原图里最近的那处字，一处字管几段管线也只写一次。
    #[test]
    fn a_two_row_bubble_is_bounded_but_an_unpaired_number_is_kept() {
        use document::entities::{Circle, Text};
        use document::types::Vector3;
        let mut doc = Document::new();
        doc.add_entity(EntityType::Circle(Circle::from_coords(50., 50., 0., 4.)))
            .unwrap();
        for (v, x, y) in [
            ("PT", 49., 50.5),
            ("12345678", 46., 47.6),
            ("23456789", 100., 47.6),
        ] {
            doc.add_entity(EntityType::Text(
                Text::with_value(v, Vector3::new(x, y, 0.)).with_height(2.),
            ))
            .unwrap();
        }
        let lettering = Lettering::of(&doc);
        let get = |val: &str| lettering.letters.iter().find(|l| l.value == val).unwrap();
        let n = get("12345678");
        assert_eq!((n.anchor, n.at.0), (TextAnchor::Centre, 50.));
        assert!(n.height < 2. && n.width < 1. && n.at.1 < 50.);
        assert_eq!(
            (get("23456789").anchor, get("23456789").height),
            (TextAnchor::Left, 2.)
        );
    }

    #[test]
    fn a_hidden_or_ambiguous_pair_cannot_own_a_split_label() {
        use document::entities::Text;
        use document::types::Vector3;
        for ambiguous in [false, true] {
            let mut doc = Document::new();
            for (v, x, y, hidden) in [
                ("ESDV", 54., 54., false),
                ("102A", 54., 51.5, !ambiguous),
                ("102A", 55., 51.5, !ambiguous),
            ] {
                let mut t = Text::with_value(v, Vector3::new(x, y, 0.)).with_height(2.);
                t.common.invisible = hidden;
                doc.add_entity(EntityType::Text(t)).unwrap();
            }
            let lettering = Lettering::of(&doc);
            let paper = SourcePaper::of(&doc);
            let layout = SheetLayout::new(&paper, (420., 297.));
            let mut w = LabelWriter::new(&lettering, &layout, (420., 297.), 1);
            w.owned_symbol_label(42, &[], Some("ESDV-102A"), (60., 54.));
            assert!(w.labels.is_empty());
            assert_eq!(w.unlettered.len(), 1);
        }
    }

    #[test]
    fn split_tag_next_to_an_actuator_does_not_create_a_second_overlapping_label() {
        use document::entities::Text;
        use document::types::Vector3;
        let mut doc = Document::new();
        for (label, x, y) in [("ESDV", 54., 54.), ("102A", 54., 51.5), ("102A", 90., 51.)] {
            doc.add_entity(EntityType::Text(
                Text::with_value(label, Vector3::new(x, y, 0.)).with_height(2.),
            ))
            .unwrap();
        }
        let lettering = Lettering::of(&doc);
        let paper = SourcePaper::of(&doc);
        let layout = SheetLayout::new(&paper, (420., 297.));
        let mut writer = LabelWriter::new(&lettering, &layout, (420., 297.), 1);
        writer.symbol_label(&[], Some("ESDV-102A"), (60., 54.));
        let actual = writer.finish();
        assert_eq!(
            actual
                .iter()
                .map(|s| s.spec.text.as_str())
                .collect::<Vec<_>>(),
            ["ESDV", "102A"]
        );
        assert!(actual.iter().all(|s| s.handle.is_some()));
    }

    #[test]
    fn labels_are_written_where_and_as_the_drawing_letters_them() {
        use document::entities::Text;

        let mut doc = Document::new();
        let mut letter = |value: &str, at: (f64, f64), turn: f64| {
            let mut text = Text::with_value(value, Vector3::new(at.0, at.1, 0.0)).with_height(2.0);
            text.rotation = turn;
            doc.add_entity(EntityType::Text(text)).unwrap().value()
        };
        let top = letter("XV", (300.0, 204.0), 0.0);
        let bottom = letter("3101", (299.0, 200.0), 0.0);
        let line = letter("150-FW", (500.0, 100.0), FRAC_PI_2);

        let lettering = Lettering::of(&doc);
        let layout = SheetLayout::new(
            &SourcePaper {
                rect: (0.0, 0.0, 841.0, 594.0),
                framed: true,
                upm: 1.0,
            },
            (841.0, 594.0),
        );
        let mut writer = LabelWriter::new(&lettering, &layout, (841.0, 594.0), 7);
        writer.symbol_label(&[top, bottom], Some("XV-3101"), (302.0, 203.0));
        // 另一个符号共用这两处字
        writer.symbol_label(&[top, bottom], Some("XV-3101"), (310.0, 203.0));
        // 原图里没有这个位号的字
        writer.symbol_label(&[], Some("P-0101"), (400.0, 300.0));
        // 阀门的位号是从上面那个圆圈借来的，自己旁边没有字
        writer.symbol_label(&[], Some("XV-3101"), (320.0, 190.0));
        writer.line_label("150-FW", (505.0, 110.0));
        // 同一处线号管着的另一段管线：那处字已经写过，不再写
        writer.line_label("150-FW", (505.0, 300.0));
        // 原图里没有这个线号的字：写在给的位置上
        writer.line_label("80-PG", (600.0, 400.0));
        let labels = writer.finish();

        let said: Vec<&str> = labels.iter().map(|l| l.spec.text.as_str()).collect();
        assert_eq!(said, ["XV", "3101", "150-FW", "80-PG", "P-0101"]);
        // 照原图写的：左端、半高处
        assert_eq!(labels[0].handle, Some(top));
        assert_eq!(labels[0].spec.anchor, TextAnchor::Left);
        assert!(close(labels[0].spec.insertion_mm.0, 300.0));
        assert!(close(labels[0].spec.insertion_mm.1, 205.0));
        assert_eq!(labels[1].handle, Some(bottom));
        // 竖着写的线号：方向跟着原图，半高处在插入点左边 1
        assert_eq!(labels[2].handle, Some(line));
        assert!(close(labels[2].spec.rotation_rad, FRAC_PI_2));
        assert!(close(labels[2].spec.insertion_mm.0, 499.0));
        assert!(close(labels[2].spec.insertion_mm.1, 100.0));
        assert_eq!(labels[3].handle, None);
        assert!(close(labels[3].spec.insertion_mm.0, 600.0));
        assert!(close(labels[3].spec.insertion_mm.1, 400.0));
        // 原图里哪儿都没有的位号：符号上方 3 毫米，居中、横着写，排在最后
        assert_eq!(labels[4].handle, None);
        assert_eq!(labels[4].spec.anchor, TextAnchor::Centre);
        assert!(close(labels[4].spec.insertion_mm.0, 400.0));
        assert!(close(labels[4].spec.insertion_mm.1, 303.0));
        assert!(labels.iter().all(|l| l.spec.style_index == 7));
    }

    /// 没识别的字（说明、标注）也照原图写：多行文字一行一处，`%%c` 换成直径符号；
    /// 关掉的图层上的字不写，说了不带的不写，放不下的不写。
    #[test]
    fn the_rest_of_the_lettering_is_written_line_by_line_as_drawn() {
        use document::entities::{MText, Text};
        use document::tables::layer::Layer;

        let mut doc = Document::new();
        // 两行说明，对齐点在左上角，字高 3：行距 5
        let mut note = MText::with_value("说明\\P1. 罐区设截断阀", Vector3::new(600.0, 500.0, 0.0))
            .with_height(3.0);
        note.attachment_point = AttachmentPoint::TopLeft;
        let note_h = doc
            .add_entity(EntityType::MText(Box::new(note)))
            .unwrap()
            .value();
        let size = Text::with_value("%%c50", Vector3::new(100.0, 100.0, 0.0)).with_height(2.5);
        let size_h = doc.add_entity(EntityType::Text(size)).unwrap().value();
        let mut off = Layer::new("Hidden");
        off.turn_off();
        doc.layers.add(off).unwrap();
        let mut hidden =
            Text::with_value("SECRET", Vector3::new(200.0, 100.0, 0.0)).with_height(2.5);
        hidden.common.layer = "Hidden".to_string();
        doc.add_entity(EntityType::Text(hidden)).unwrap();
        let title = Text::with_value("图号", Vector3::new(800.0, 20.0, 0.0)).with_height(3.0);
        let title_h = doc.add_entity(EntityType::Text(title)).unwrap().value();

        let lettering = Lettering::of(&doc);
        let layout = SheetLayout::new(
            &SourcePaper {
                rect: (0.0, 0.0, 841.0, 594.0),
                framed: true,
                upm: 1.0,
            },
            (841.0, 594.0),
        );
        let mut writer = LabelWriter::new(&lettering, &layout, (841.0, 594.0), 7);
        assert_eq!(
            writer.the_rest(|letter| letter.handle != title_h, 10),
            (3, 0)
        );
        let labels = writer.finish();
        let said: Vec<&str> = labels.iter().map(|l| l.spec.text.as_str()).collect();
        assert_eq!(said, ["说明", "1. 罐区设截断阀", "Ø50"]);
        // 第一行的半高处在顶边下面 1.5，第二行再往下一个行距
        assert_eq!(labels[0].handle, Some(note_h));
        assert_eq!(labels[0].spec.anchor, TextAnchor::Left);
        assert!(close(labels[0].spec.insertion_mm.0, 600.0));
        assert!(close(labels[0].spec.insertion_mm.1, 498.5));
        assert_eq!(labels[1].handle, Some(note_h));
        assert!(close(labels[1].spec.insertion_mm.1, 493.5));
        assert_eq!(labels[2].handle, Some(size_h));

        // 只放得下一处：两行的说明和排在后面的图号都不写
        let mut writer = LabelWriter::new(&lettering, &layout, (841.0, 594.0), 7);
        assert_eq!(writer.the_rest(|_| true, 1), (1, 3));
    }

    /// 照原图写的字带着原图的字高、字体和字宽，字高按页面的比例算；原图里没有的字用模板的字。
    #[test]
    fn lettering_as_drawn_keeps_the_height_face_and_width_of_the_drawing() {
        use document::entities::Text;
        use document::tables::TextStyle;

        let mut doc = Document::new();
        let mut song = TextStyle::new("HZ");
        song.true_type_font = "SimSun".to_string();
        doc.text_styles.add(song).unwrap();
        // 图纸单位是百分之一毫米：字高 200 就是 2 毫米
        let mut tag = Text::with_value("阀门V-0101", Vector3::new(10_000.0, 10_000.0, 0.0))
            .with_height(200.0);
        tag.style = "HZ".to_string();
        tag.width_factor = 0.7;
        doc.add_entity(EntityType::Text(tag)).unwrap();
        // 这行字的样式没写 TrueType 字体，内容里没有汉字：取 Arial
        let mut shx = TextStyle::new("TXT");
        shx.true_type_font = String::new();
        shx.font_file = "txt.shx".to_string();
        doc.text_styles.add(shx).unwrap();
        let mut plain = Text::with_value("150-FW-2001", Vector3::new(20_000.0, 10_000.0, 0.0))
            .with_height(250.0);
        plain.style = "TXT".to_string();
        doc.add_entity(EntityType::Text(plain)).unwrap();

        let lettering = Lettering::of(&doc);
        let layout = SheetLayout::new(
            &SourcePaper {
                rect: (0.0, 0.0, 84_100.0, 59_400.0),
                framed: true,
                upm: 100.0,
            },
            (841.0, 594.0),
        );
        let mut writer = LabelWriter::new(&lettering, &layout, (841.0, 594.0), 7);
        assert_eq!(writer.the_rest(|_| true, 10), (2, 0));
        writer.line_label("300-PG-0001", (30_000.0, 10_000.0));
        let labels = writer.finish();
        let look = |index: usize| labels[index].spec.look.clone().expect("照原图的字写");
        assert_eq!(look(0).font, "SimSun");
        assert!(close(look(0).height_mm, 2.0));
        assert_eq!(look(0).width_permille, 700);
        assert_eq!(look(1).font, "Arial");
        assert!(close(look(1).height_mm, 2.5));
        assert_eq!(look(1).width_permille, 0);
        // 原图里没有这行线号：写在识别给的位置上，用模板的字
        assert_eq!(labels[2].spec.text, "300-PG-0001");
        assert_eq!(labels[2].spec.look, None);
    }

    /// 原图自己的图纸当页面：加长的图幅原样大小，比标准图幅大出一点点的取标准图幅；没画图框的、
    /// 大得或小得不像一张图纸的不算。页面就是图纸时，图上的东西原样大小落上去，图纸的角对着页面的角。
    #[test]
    fn a_framed_sheet_is_its_own_page_whatever_its_length() {
        // 一毫米一百个单位，图纸的左下角不在原点
        let paper = |w: f64, h: f64, framed: bool| SourcePaper {
            rect: (500.0, 200.0, 500.0 + w * 100.0, 200.0 + h * 100.0),
            framed,
            upm: 100.0,
        };
        assert_eq!(
            paper(742.5, 420.0, true).own_page_mm(),
            Some((742.5, 420.0))
        );
        assert_eq!(
            paper(594.3, 420.4, true).own_page_mm(),
            Some((594.0, 420.0))
        );
        assert_eq!(
            paper(1800.0, 841.0, true).own_page_mm(),
            Some((1800.0, 841.0))
        );
        assert_eq!(paper(742.5, 420.0, false).own_page_mm(), None);
        assert_eq!(paper(2400.0, 841.0, true).own_page_mm(), None);
        assert_eq!(paper(120.0, 80.0, true).own_page_mm(), None);

        let long = paper(742.5, 420.0, true);
        let layout = SheetLayout::new(&long, long.own_page_mm().unwrap());
        assert!(close(layout.scale(), 1.0));
        let corner = layout.map((500.0, 200.0));
        assert!(close(corner.0, 0.0) && close(corner.1, 0.0), "{corner:?}");
        let far = layout.map((74_750.0, 42_200.0));
        assert!(close(far.0, 742.5) && close(far.1, 420.0), "{far:?}");
    }

    /// 块引用画出来的字：块里的文字照块引用的比例、转角放到图上，块引用带的看得见的属性原地算一处字；
    /// 它们记着是哪个块引用画的，配位号、线号时不找它们。
    #[test]
    fn lettering_inside_a_block_reference_is_placed_where_the_reference_draws_it() {
        let mut doc = Document::new();
        define_block(&mut doc, "TITLE", (0.0, 0.0, 180.0, 0.0));
        letter_in_block(&mut doc, "TITLE", "设计", (10.0, 4.0), 3.0);
        // 放大两倍、逆时针转四分之一圈，插在 (600, 100)；带两个属性，一个看得见、一个看不见
        let mut reference = Insert::new("TITLE", Vector3::new(600.0, 100.0, 0.0))
            .with_scale(2.0, 2.0, 1.0)
            .with_rotation(FRAC_PI_2);
        let mut number = AttributeEntity::simple("DWG_NO", "DWG-0101");
        number.insertion_point = Vector3::new(580.0, 130.0, 0.0);
        number.height = 5.0;
        number.rotation = FRAC_PI_2;
        let mut revision = AttributeEntity::simple("REV", "A");
        revision.flags.invisible = true;
        reference.attributes = vec![number, revision];
        let handle = doc
            .add_entity(EntityType::Insert(reference))
            .unwrap()
            .value();
        // 模型空间里另有一处同样内容的字
        let own = Text::with_value("设计", Vector3::new(100.0, 50.0, 0.0)).with_height(3.0);
        let own_handle = doc.add_entity(EntityType::Text(own)).unwrap().value();

        let drawn = block_texts(&doc);
        assert_eq!(drawn.len(), 2);
        assert!(drawn.iter().all(|text| text.within == handle && text.shown));
        assert!(drawn.iter().all(|text| text.key >= BLOCK_TEXT_KEY));

        let lettering = Lettering::of(&doc);
        let inside: Vec<&SourceLetter> = lettering
            .letters
            .iter()
            .filter(|letter| letter.within == Some(handle))
            .collect();
        assert_eq!(inside.len(), 2);
        // 属性在前：原地，朝上写，记的点在字的半高处（朝上写时是往左 2.5）
        let number = inside[0];
        assert_eq!(number.text, "DWG-0101");
        assert!(close(number.height, 5.0) && close(number.rotation, FRAC_PI_2));
        assert!(
            close(number.at.0, 577.5) && close(number.at.1, 130.0),
            "{number:?}"
        );
        // 块里的字：(10, 4) 放大两倍转过去是 (592, 120)，字高 6，朝上写
        let stamp = inside[1];
        assert_eq!(stamp.text, "设计");
        assert!(close(stamp.height, 6.0) && close(stamp.rotation, FRAC_PI_2));
        assert!(
            close(stamp.at.0, 589.0) && close(stamp.at.1, 120.0),
            "{stamp:?}"
        );
        assert_eq!(stamp.anchor, TextAnchor::Left);

        // 配位号时只找模型空间里的字，哪怕块里那处更近
        let found = lettering.nearest("设计", (590.0, 120.0), &BTreeSet::new());
        assert_eq!(found.map(|letter| letter.handle), Some(own_handle));
        assert!(lettering.says("设计") && !lettering.says("DWG-0101"));
    }

    /// 符号库里没有的符号，放在原图图形的正中，比例跟整张图的比例走。
    #[test]
    fn a_symbol_the_library_does_not_hold_stands_on_the_middle_of_its_graphic() {
        let doc = Document::new();
        let layout = SheetLayout::new(
            &SourcePaper {
                rect: (0.0, 0.0, 42_000.0, 29_700.0),
                framed: true,
                upm: 100.0,
            },
            (840.0, 594.0),
        );
        let mut placer = SymbolPlacer::new(None);
        let pose = placer.pose(
            &doc,
            &layout,
            "Symbols\\Unknown.sym",
            (10_000.0, 10_000.0, 12_000.0, 11_000.0),
            None,
        );
        assert!(close(pose.insertion_mm.0, 220.0) && close(pose.insertion_mm.1, 210.0));
        assert!(close(pose.scale, 2.0) && close(pose.rotation_rad, 0.0) && !pose.mirrored);
    }
}
