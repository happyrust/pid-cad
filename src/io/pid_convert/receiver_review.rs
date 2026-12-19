//! Local source evidence only. Geometry cannot confer a model port or a flow direction.
use super::{near, unique, Point, Stroke};
use document::{Document, EntityType};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReceiverReview {
    pub candidates: Vec<NeckEvidence>,
    pub inlet_requires_review: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NeckEvidence {
    pub wall_handle: u64,
    pub neck_handle: u64,
    pub flange_handles: [u64; 2],
    pub root: Point,
    pub pipe_side: Point,
    pub outward_handle: Option<u64>,
    pub outward_candidates: usize,
}

fn visible_strokes(doc: &Document) -> Vec<Stroke> {
    let mut lines = Vec::new();
    for e in doc.model_space_entities() {
        let c = e.common();
        if c.invisible
            || c.layer.eq_ignore_ascii_case("Defpoints")
            || doc
                .layers
                .get(&c.layer)
                .is_some_and(|l| !l.is_visible() || !l.is_plottable)
        {
            continue;
        }
        let h = c.handle.value();
        match e {
            EntityType::Line(l) if l.start.z.abs() < 1e-6 && l.end.z.abs() < 1e-6 => {
                lines.push(((l.start.x, l.start.y), (l.end.x, l.end.y), h));
            }
            EntityType::LwPolyline(pl) if !pl.is_closed && pl.vertices.len() == 2 => {
                let a = &pl.vertices[0];
                let b = &pl.vertices[1];
                if a.bulge.abs() < 1e-9
                    && pl.elevation.abs() < 1e-6
                    && (pl.normal.z - 1.).abs() < 1e-8
                    && pl.normal.x.abs() < 1e-8
                    && pl.normal.y.abs() < 1e-8
                {
                    lines.push((
                        (a.location.x, a.location.y),
                        (b.location.x, b.location.y),
                        h,
                    ));
                }
            }
            _ => {}
        }
    }
    lines
}

pub(crate) fn inspect(doc: &Document, members: &[u64]) -> Option<ReceiverReview> {
    let lines = visible_strokes(doc);
    let lower = *members.first()?;
    let upper = *members.get(1)?;
    let wall = |id| unique(lines.iter().copied().filter(|s| s.2 == id));
    Some(analyse(&lines, [wall(lower)?, wall(upper)?]))
}

fn analyse(lines: &[Stroke], walls: [Stroke; 2]) -> ReceiverReview {
    let mut candidates = vec![];
    let mid_y = |(a, b, _): Stroke| (a.1 + b.1) * 0.5;
    let height = mid_y(walls[1]) - mid_y(walls[0]);
    let eps = height * 0.001;
    let oriented = || lines.iter().flat_map(|&(a, b, h)| [(a, b, h), (b, a, h)]);
    for (i, (a, b, wall_handle)) in walls.into_iter().enumerate() {
        let sign = if i == 0 { -1. } else { 1. };
        if !(height > 0. && (a.1 - b.1).abs() <= eps) {
            continue;
        }
        for (root, tip, neck_handle) in oriented() {
            let on_wall = |p: Point| {
                p.0 > a.0.min(b.0) + eps && p.0 < a.0.max(b.0) - eps && (p.1 - a.1).abs() <= eps
            };
            if !on_wall(root)
                || (tip.0 - root.0).abs() > eps
                || !(eps..=height).contains(&((tip.1 - root.1) * sign))
                || oriented()
                    .filter(|&(p, q, _)| {
                        near(p, root, eps) && (q.0 - p.0).abs() <= eps && (q.1 - p.1) * sign > eps
                    })
                    .count()
                    != 1
            {
                continue;
            }
            let faces = || {
                lines.iter().filter_map(|&(u, v, h)| {
                    let width = (u.0 - v.0).abs();
                    let mid = ((u.0 + v.0) * 0.5, (u.1 + v.1) * 0.5);
                    ((u.1 - v.1).abs() <= eps
                        && (mid.0 - tip.0).abs() <= eps
                        && width > eps
                        && width < height
                        && u.0.min(v.0) > a.0.min(b.0)
                        && u.0.max(v.0) < a.0.max(b.0))
                    .then_some((mid, width, h))
                })
            };
            let Some((_, width, inner)) = unique(faces().filter(|(m, _, _)| near(*m, tip, eps)))
            else {
                continue;
            };
            let Some((pipe_side, _, outer)) = unique(faces().filter(|(m, w, _)| {
                let gap = (m.1 - tip.1) * sign;
                gap > eps && gap < width && (width - w).abs() <= eps
            })) else {
                continue;
            };
            let outward: Vec<_> = oriented()
                .filter_map(|(p, q, h)| {
                    (near(p, pipe_side, eps)
                        && (q.0 - p.0).abs() <= eps
                        && (q.1 - p.1) * sign > eps)
                        .then_some(h)
                })
                .collect();
            candidates.push(NeckEvidence {
                wall_handle,
                neck_handle,
                flange_handles: [inner, outer],
                root,
                pipe_side,
                outward_handle: unique(outward.iter().copied()),
                outward_candidates: outward.len(),
            });
        }
    }
    candidates.sort_by(|l, r| {
        l.root
            .0
            .total_cmp(&r.root.0)
            .then(l.root.1.total_cmp(&r.root.1))
    });
    ReceiverReview {
        candidates,
        inlet_requires_review: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WALLS: [Stroke; 2] = [((0., 0.), (32., 0.), 1), ((0., 10.), (32., 10.), 2)];

    #[test]
    fn hidden_lines_curves_and_closed_polylines_do_not_count() {
        use document::entities::{Line, LwPolyline, LwVertex};
        use document::types::Vector3;
        let mut doc = Document::new();
        for ((x, y), (xx, yy), h) in WALLS.into_iter().chain(STUB[..3].iter().copied()) {
            let mut line = Line::from_points(Vector3::new(x, y, 0.), Vector3::new(xx, yy, 0.));
            line.common.invisible = h == 5;
            doc.add_entity(EntityType::Line(line)).unwrap();
        }
        let mut poly = LwPolyline::new();
        poly.vertices.push(LwVertex::from_coords(8., 14.));
        poly.vertices.push(LwVertex::from_coords(8., 18.));
        poly.is_closed = true;
        doc.add_entity(EntityType::LwPolyline(poly.clone()))
            .unwrap();
        poly.is_closed = false;
        poly.vertices[0].bulge = 0.1;
        doc.add_entity(EntityType::LwPolyline(poly.clone()))
            .unwrap();
        assert_eq!(visible_strokes(&doc).len(), 4);
        poly.vertices[0].bulge = 0.;
        doc.add_entity(EntityType::LwPolyline(poly)).unwrap();
        assert_eq!(visible_strokes(&doc).len(), 5);
        assert!(analyse(&visible_strokes(&doc), WALLS).candidates.is_empty());
    }
    const STUB: [Stroke; 4] = [
        ((8., 10.), (8., 13.), 3),
        ((6., 13.), (10., 13.), 4),
        ((10., 14.), (6., 14.), 5),
        ((8., 18.), (8., 14.), 6),
    ];

    #[test]
    fn reversed_strokes_and_both_walls_keep_one_source_chain() {
        let a = analyse(&STUB, WALLS);
        assert!(a.inlet_requires_review);
        assert_eq!(a.candidates.len(), 1);
        assert_eq!(a.candidates[0].outward_handle, Some(6));
        assert_eq!(a, analyse(&STUB.map(|(p, q, h)| (q, p, h)), WALLS));
        let below = STUB.map(|(p, q, h)| ((p.0, 10. - p.1), (q.0, 10. - q.1), h));
        assert_eq!(analyse(&below, WALLS).candidates[0].wall_handle, 1);
        assert!(analyse(
            &STUB,
            [((0., 20.), (32., 20.), 10), ((0., 30.), (32., 30.), 20)]
        )
        .candidates
        .is_empty());
    }

    #[test]
    fn missing_or_ambiguous_pipe_side_is_not_a_link() {
        let short = analyse(&STUB[..3], WALLS);
        assert_eq!(short.candidates[0].outward_handle, None);
        assert_eq!(short.candidates[0].outward_candidates, 0);
        let mut competing = STUB.to_vec();
        competing.push(((8., 14.), (8., 16.), 7));
        let many = analyse(&competing, WALLS);
        assert_eq!(many.candidates[0].outward_candidates, 2);
        assert_eq!(many.candidates[0].outward_handle, None);
    }

    #[test]
    fn reject_missing_repeated_offset_crossed_or_inward_strokes() {
        for (i, &(a, b, _)) in STUB.iter().take(3).enumerate() {
            let mut repeated = STUB.to_vec();
            repeated.push((a, b, 9));
            assert!(analyse(&repeated, WALLS).candidates.is_empty());
            repeated.remove(i);
            repeated.pop();
            assert!(analyse(&repeated, WALLS).candidates.is_empty());
        }
        for (i, s) in [
            (0, ((8., 10.), (9., 13.), 3)),
            (0, ((8., 10.), (8., 7.), 3)),
            (1, ((6.1, 13.), (10.1, 13.), 4)),
            (2, ((6., 14.), (10., 14.5), 5)),
            (2, ((5., 14.), (11., 14.), 5)),
            (2, ((6., 19.), (10., 19.), 5)),
        ] {
            let mut invalid = STUB;
            invalid[i] = s;
            assert!(analyse(&invalid, WALLS).candidates.is_empty());
        }
    }
}
