//! 原图画在多大的一张图纸上、图纸在图里的什么位置。
//!
//! 导出的 `.pid` 图面要照原图摆，先要知道原图的图纸范围：图上画了图框就取
//! 图框，没画就取图上内容的范围。丢在很远处的零散图块不算在内。

use document::entities::{Insert, LwPolyline};
use document::{Document, EntityType};

use crate::io::pid_legend::guess_units_per_mm;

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
fn rectangle_of(pl: &LwPolyline) -> Option<Rect> {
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
fn insert_box(doc: &Document, insert: &Insert, depth: usize) -> Option<Rect> {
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

/// 原图的图纸，图纸单位。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct SourcePaper {
    /// 图纸范围。图上画了图框（矩形或图框块）就取图框，否则取图上内容的范围。
    pub rect: Rect,
    /// `rect` 是不是图上画出来的图框。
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
        match outline {
            Some(rect) => Self {
                rect,
                framed: true,
                upm,
            },
            None => Self {
                rect: content,
                framed: false,
                upm,
            },
        }
    }

    /// 宽和高，毫米。
    pub(super) fn size_mm(&self) -> (f64, f64) {
        (
            (self.rect.2 - self.rect.0) / self.upm,
            (self.rect.3 - self.rect.1) / self.upm,
        )
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use document::entities::{Block, BlockEnd, Line};
    use document::tables::BlockRecord;
    use document::types::{Vector2, Vector3};
    use document::Handle;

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

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    /// 一张按一毫米一百个单位画的 A3 图，图框外很远处丢着一个图块：
    /// 图纸范围取图框，不被那个图块带偏。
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
    }
}
