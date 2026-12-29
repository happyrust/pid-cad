use super::recognize::{legacy_headers, PipeSegmentHit, SheetRecognition};
use crate::io::pid_legend::valve_tags;
use document::Document;
use std::collections::BTreeSet;

/// Identify a separate pair of end-face marks. They remain ordinary CAD
/// strokes. Never use these handles as symbol members or as proof of a link.
pub(super) fn paired_face_marks(
    doc: &Document,
    rec: &SheetRecognition,
    placed: &BTreeSet<u64>,
) -> BTreeSet<u64> {
    let mut marks = BTreeSet::new();
    if placed.is_empty() || rec.pipe_segments.is_empty() {
        return marks;
    }
    for sym in &rec.symbols {
        if legacy_headers::valve_model(sym).is_none()
            || !sym.entity_handle.is_some_and(|id| placed.contains(&id))
        {
            continue;
        }
        let Some(faces) = super::promote::ownership::Faces::from_members(
            doc,
            sym.member_handles
                .iter()
                .copied()
                .map(document::Handle::new),
            sym.bbox,
        ) else {
            continue;
        };
        let (x0, y0, x1, y1) = sym.bbox;
        let length = (x1 - x0).max(y1 - y0);
        let width = (x1 - x0).min(y1 - y0);
        let project = |(x, y): (f64, f64)| if y1 - y0 > x1 - x0 { (y, x) } else { (x, y) };
        let (cx, cy) = project(sym.at);
        let mut sides = [Vec::new(), Vec::new()];
        for seg in &rec.pipe_segments {
            let Some(id) = seg.entity_handle else {
                continue;
            };
            if placed.contains(&id) {
                continue;
            }
            let (a, b) = project(seg.start);
            let (c, d) = project(seg.end);
            let centre = (a + c) * 0.5;
            let gap = (centre - cx).abs() - length * 0.5;
            if (a - c).abs() >= length * 0.02
                || !(0.025..=0.22).contains(&(gap / length))
                || ((b + d) * 0.5 - cy).abs() >= width * 0.08
                || !(0.85..=1.15).contains(&((b - d).abs() / width))
            {
                continue;
            }
            let Some(entity) = doc.get_entity(document::Handle::new(id)) else {
                continue;
            };
            if !crate::io::pid_legend::straight_stroke(entity).is_some_and(|(p, q)| {
                (p == seg.start && q == seg.end) || (p == seg.end && q == seg.start)
            }) || entity.common().invisible
                || valve_tags::annotation_layer(&entity.common().layer)
                || doc
                    .layers
                    .get(&entity.common().layer)
                    .is_some_and(|l| !l.is_visible() || !l.is_plottable)
            {
                continue;
            }
            sides[usize::from(centre > cx)].push((id, seg, gap));
        }
        let ([(left, a, da)], [(right, b, db)]) = (sides[0].as_slice(), sides[1].as_slice()) else {
            continue;
        };
        let eps = width * 0.05;
        if left == right || (da - db).abs() > eps || a.layer != b.layer {
            continue;
        }
        // Require exactly one axial pipe ending on the middle of each mark.
        // A branch at either tip, through stroke or a competing run vetoes
        // the pair. Never discard an entity that also supplies another leg.
        let standalone = |index: usize, id: u64, bar: &PipeSegmentHit| {
            let mut axial = 0;
            let mut count = 0;
            let (u, v) = project(bar.start);
            let (w, z) = project(bar.end);
            let mid = ((u + w) * 0.5, (v + z) * 0.5);
            for seg in &rec.pipe_segments {
                if seg.entity_handle == Some(id) {
                    count += 1;
                    continue;
                }
                if seg.entity_handle.is_some_and(|h| placed.contains(&h)) {
                    continue;
                }
                let (p, q) = project(seg.start);
                let (r, s) = project(seg.end);
                if (p.min(r) - mid.0) > eps
                    || (mid.0 - p.max(r)) > eps
                    || q.min(s) > v.max(z) + eps
                    || q.max(s) < v.min(z) - eps
                {
                    continue;
                }
                let touches = |x: f64, y: f64| (x - mid.0).abs() <= eps && (y - mid.1).abs() <= eps;
                if seg.layer == bar.layer
                    && ((touches(p, q) && faces.meets(index, seg.start, seg.end, length))
                        || (touches(r, s) && faces.meets(index, seg.end, seg.start, length)))
                {
                    axial += 1;
                } else {
                    return false;
                }
            }
            count == 1 && axial == 1
        };
        if standalone(0, *left, a) && standalone(1, *right, b) {
            marks.extend([*left, *right]);
        }
    }
    marks
}
