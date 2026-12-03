//! Outlines of a set form among a sheet's straight strokes.
//!
//! One form so far: the arrow-ended box a sheet connector is drawn as -- a
//! long box whose one end comes to a point on its centre line, or both ends
//! where the line runs both ways. It is told by its strokes alone, whatever
//! is lettered inside it: some sheets letter there the number of the sheet
//! the line goes on to, some what the line carries, and some leave it empty
//! and say above it where the line goes.

use std::collections::HashMap;

use document::Handle;

/// A straight stroke: the entity it is a piece of, and its two ends.
pub(super) type Stroke = (Handle, (f64, f64), (f64, f64));

/// The point of an arrow-ended box stands out from the end of the box by at
/// least this share of the box's height, and at most by [`TIP_MAX`] of it.
const TIP_MIN: f64 = 0.15;
const TIP_MAX: f64 = 2.0;

/// The straight part of an arrow-ended box is at least this many times as
/// long as the box is tall: a square with a pointed side is some other mark.
const BODY_MIN: f64 = 1.5;

/// An arrow-ended box among the strokes of a sheet.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ArrowBox {
    /// The point of the arrow.
    pub tip: (f64, f64),
    /// The middle of the end opposite the point; the other point of a box
    /// that is pointed at both ends.
    pub back: (f64, f64),
    pub bbox: (f64, f64, f64, f64),
    /// The entities that draw it, each once: the strokes of the point first,
    /// then the sides, the back, and the strokes that rule off a point.
    pub handles: Vec<Handle>,
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn mid(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

/// The stroke ends of a sheet by where they are.
struct Ends<'a> {
    strokes: &'a [Stroke],
    join: f64,
    cells: HashMap<(i64, i64), Vec<(usize, usize)>>,
}

impl<'a> Ends<'a> {
    fn new(strokes: &'a [Stroke], join: f64) -> Self {
        let mut ends = Self {
            strokes,
            join,
            cells: HashMap::new(),
        };
        for (i, (_, a, b)) in strokes.iter().enumerate() {
            // A stroke no longer than the joining distance ends everywhere
            // it is; it is no side of anything.
            if dist(*a, *b) <= join {
                continue;
            }
            for (which, p) in [a, b].into_iter().enumerate() {
                let cell = ends.cell(*p);
                ends.cells.entry(cell).or_default().push((i, which));
            }
        }
        ends
    }

    fn cell(&self, p: (f64, f64)) -> (i64, i64) {
        (
            (p.0 / self.join).floor() as i64,
            (p.1 / self.join).floor() as i64,
        )
    }

    /// One end of a stroke: its first when `which` is 0, else its second.
    fn end(&self, stroke: usize, which: usize) -> (f64, f64) {
        let (_, a, b) = self.strokes[stroke];
        if which == 0 {
            a
        } else {
            b
        }
    }

    /// The strokes that run between `p` and `q`, either way.
    fn joining(&self, p: (f64, f64), q: (f64, f64)) -> impl Iterator<Item = usize> + '_ {
        self.from(p)
            .into_iter()
            .filter(move |(_, to)| dist(*to, q) <= self.join)
            .map(|(k, _)| k)
    }

    /// The strokes that end within the joining distance of `p`, each with
    /// its far end.
    fn from(&self, p: (f64, f64)) -> Vec<(usize, (f64, f64))> {
        let (cx, cy) = self.cell(p);
        let mut out = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                let Some(here) = self.cells.get(&(cx + dx, cy + dy)) else {
                    continue;
                };
                for &(i, which) in here {
                    if dist(self.end(i, which), p) <= self.join {
                        out.push((i, self.end(i, 1 - which)));
                    }
                }
            }
        }
        out
    }
}

/// The arrow-ended boxes among `strokes`: two slanted strokes of one length
/// that meet at the point, a side running straight back from the far end of
/// each, the two sides of one length, and at their far ends either a stroke
/// across the back joining them or two more slanted strokes meeting at a
/// second point. Strokes meet when their ends are within `join` of each
/// other. The box, points and all, is `length.0` to `length.1` long and
/// `height.0` to `height.1` tall (all drawing units), and may point any way.
///
/// Some sheets rule the box off where a point begins; that stroke is part of
/// the box too. A box drawn twice over is one box with the strokes of both.
pub(super) fn arrow_boxes(
    strokes: &[Stroke],
    join: f64,
    length: (f64, f64),
    height: (f64, f64),
) -> Vec<ArrowBox> {
    let mut found: Vec<ArrowBox> = Vec::new();
    if join <= 0.0 {
        return found;
    }
    let ends = Ends::new(strokes, join);
    // The longest a slanted stroke of such a box can be.
    let slant_max = height.1 * (0.25 + TIP_MAX * TIP_MAX).sqrt() + join;
    for (i, (_, a, b)) in strokes.iter().enumerate() {
        let slant = dist(*a, *b);
        if slant <= join || slant > slant_max {
            continue;
        }
        for (tip, s1) in [(*a, *b), (*b, *a)] {
            for (j, s2) in ends.from(tip) {
                // Each pair of slanted strokes once.
                if j <= i || (dist(tip, s2) - slant).abs() > 2.0 * join {
                    continue;
                }
                let tall = dist(s1, s2);
                if tall < height.0 || tall > height.1 {
                    continue;
                }
                let shoulder = mid(s1, s2);
                let depth = dist(tip, shoulder);
                if depth < TIP_MIN * tall || depth > TIP_MAX * tall {
                    continue;
                }
                let axis = ((tip.0 - shoulder.0) / depth, (tip.1 - shoulder.1) / depth);
                // The sides a shoulder may have: every stroke from it
                // straight back along the axis, with where it ends and how
                // long it is.
                let sides = |from: (f64, f64)| -> Vec<((f64, f64), f64)> {
                    ends.from(from)
                        .into_iter()
                        .filter_map(|(_, to)| {
                            let v = (to.0 - from.0, to.1 - from.1);
                            let back = -(v.0 * axis.0 + v.1 * axis.1);
                            let off = (v.0 * axis.1 - v.1 * axis.0).abs();
                            (off <= join && back >= BODY_MIN * tall).then_some((to, back))
                        })
                        .collect()
                };
                // Two of them of one length close the box when their far
                // ends are joined: by two strokes that meet at a second
                // point out on the axis, or by one stroke across the back.
                let (from_s1, from_s2) = (sides(s1), sides(s2));
                let mut closed = None;
                'sides: for &(b1, long1) in &from_s1 {
                    for &(b2, long2) in &from_s2 {
                        if (long1 - long2).abs() > 2.0 * join {
                            continue;
                        }
                        let across = mid(b1, b2);
                        let second = ends.from(b1).into_iter().map(|(_, to)| to).find(|to| {
                            let v = (to.0 - across.0, to.1 - across.1);
                            let out = -(v.0 * axis.0 + v.1 * axis.1);
                            let off = (v.0 * axis.1 - v.1 * axis.0).abs();
                            off <= join
                                && out >= TIP_MIN * tall
                                && out <= TIP_MAX * tall
                                && ends.joining(b2, *to).next().is_some()
                        });
                        let far = match second {
                            Some(point) => point,
                            None if ends.joining(b1, b2).next().is_some() => across,
                            None => continue,
                        };
                        let whole = depth + (long1 + long2) / 2.0 + dist(across, far);
                        if whole >= length.0 && whole <= length.1 {
                            closed = Some((b1, b2, far));
                            break 'sides;
                        }
                    }
                }
                let Some((b1, b2, back)) = closed else {
                    continue;
                };
                // A box pointed at both ends is met from either point.
                if found.iter().any(|f| {
                    (dist(f.tip, tip) <= join && dist(f.back, back) <= join)
                        || (dist(f.tip, back) <= join && dist(f.back, tip) <= join)
                }) {
                    continue;
                }
                // Every stroke along an edge of the box: a box drawn twice
                // over has two along each.
                let edges = [
                    (tip, s1),
                    (tip, s2),
                    (s1, b1),
                    (s2, b2),
                    (b1, back),
                    (b2, back),
                    (b1, b2),
                    (s1, s2),
                ];
                let mut handles: Vec<Handle> = Vec::new();
                for (p, q) in edges {
                    for k in ends.joining(p, q) {
                        if !handles.contains(&strokes[k].0) {
                            handles.push(strokes[k].0);
                        }
                    }
                }
                let mut bbox = (tip.0, tip.1, tip.0, tip.1);
                for q in [s1, s2, b1, b2, back] {
                    bbox = (
                        bbox.0.min(q.0),
                        bbox.1.min(q.1),
                        bbox.2.max(q.0),
                        bbox.3.max(q.1),
                    );
                }
                found.push(ArrowBox {
                    tip,
                    back,
                    bbox,
                    handles,
                });
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const JOIN: f64 = 0.2;
    const LENGTH: (f64, f64) = (10.0, 45.0);
    const HEIGHT: (f64, f64) = (2.5, 8.0);

    /// The strokes of a closed outline through `points`, numbered from
    /// `first`: one entity a stroke, as when it is drawn with lines.
    fn ring(points: &[(f64, f64)], first: u64) -> Vec<Stroke> {
        (0..points.len())
            .map(|k| {
                (
                    Handle::new(first + k as u64),
                    points[k],
                    points[(k + 1) % points.len()],
                )
            })
            .collect()
    }

    /// A box 22 long and 4.2 tall from (`x`, `y`), pointing right.
    fn connector(x: f64, y: f64) -> [(f64, f64); 5] {
        [
            (x, y),
            (x + 20.0, y),
            (x + 22.0, y + 2.1),
            (x + 20.0, y + 4.2),
            (x, y + 4.2),
        ]
    }

    fn boxes(strokes: &[Stroke]) -> Vec<ArrowBox> {
        arrow_boxes(strokes, JOIN, LENGTH, HEIGHT)
    }

    #[test]
    fn five_strokes_round_a_pointed_box_are_one_arrow_box() {
        let strokes = ring(&connector(60.0, 17.9), 1);
        let found = boxes(&strokes);
        assert_eq!(found.len(), 1, "{found:?}");
        let found = &found[0];
        assert!(dist(found.tip, (82.0, 20.0)) < 1e-9, "{:?}", found.tip);
        assert!(dist(found.back, (60.0, 20.0)) < 1e-9, "{:?}", found.back);
        let b = found.bbox;
        assert!(
            dist((b.0, b.1), (60.0, 17.9)) < 1e-9 && dist((b.2, b.3), (82.0, 22.1)) < 1e-9,
            "{b:?}"
        );
        assert_eq!(found.handles.len(), 5);
    }

    #[test]
    fn a_box_drawn_as_one_polyline_is_one_entity_and_it_may_point_any_way() {
        // Pointing up, every piece of it the same polyline.
        let turned: Vec<(f64, f64)> = connector(0.0, 0.0).iter().map(|p| (-p.1, p.0)).collect();
        let strokes: Vec<Stroke> = ring(&turned, 1)
            .into_iter()
            .map(|(_, a, b)| (Handle::new(7), a, b))
            .collect();
        let found = boxes(&strokes);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(dist(found[0].tip, (-2.1, 22.0)) < 1e-9, "{:?}", found[0].tip);
        assert!(dist(found[0].back, (-2.1, 0.0)) < 1e-9, "{:?}", found[0].back);
        assert_eq!(found[0].handles, [Handle::new(7)]);
    }

    #[test]
    fn the_stroke_that_rules_off_the_point_belongs_to_the_box() {
        let mut strokes = ring(&connector(0.0, 0.0), 1);
        strokes.push((Handle::new(9), (20.0, 0.0), (20.0, 4.2)));
        // What the point is drawn to is not part of it.
        strokes.push((Handle::new(10), (22.0, 2.1), (26.0, 2.1)));
        let found = boxes(&strokes);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].handles.len(), 6);
        assert!(found[0].handles.contains(&Handle::new(9)));
        assert!(!found[0].handles.contains(&Handle::new(10)));
    }

    #[test]
    fn a_box_drawn_twice_over_is_one_box_with_the_strokes_of_both() {
        let mut strokes = ring(&connector(0.0, 0.0), 1);
        strokes.extend(ring(&connector(0.0, 0.0), 11));
        let found = boxes(&strokes);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].handles.len(), 10);
    }

    #[test]
    fn other_outlines_are_not_arrow_boxes() {
        // A plain box: a cell of a table.
        let cell = [(0.0, 0.0), (22.0, 0.0), (22.0, 4.2), (0.0, 4.2)];
        assert!(boxes(&ring(&cell, 1)).is_empty());
        // A diamond.
        let diamond = [(0.0, 0.0), (6.0, 3.0), (12.0, 0.0), (6.0, -3.0)];
        assert!(boxes(&ring(&diamond, 1)).is_empty());
        // A square with a pointed side: as tall as it is long.
        let house = [(0.0, 0.0), (5.0, 0.0), (7.0, 2.5), (5.0, 5.0), (0.0, 5.0)];
        assert!(boxes(&ring(&house, 1)).is_empty());
        // The right form at a size no connector has.
        let huge: Vec<(f64, f64)> = connector(0.0, 0.0)
            .iter()
            .map(|p| (p.0 * 4.0, p.1 * 4.0))
            .collect();
        assert!(boxes(&ring(&huge, 1)).is_empty());
        // The point off the centre line.
        let skew = [(0.0, 0.0), (20.0, 0.0), (22.0, 1.0), (20.0, 4.2), (0.0, 4.2)];
        assert!(boxes(&ring(&skew, 1)).is_empty());
    }

    /// Where the line runs both ways the box is pointed at both ends: one
    /// box, its two points where pipe meets it. Some sheets draw it as two
    /// one-pointed outlines laid over each other, each left open at its
    /// back.
    #[test]
    fn a_box_pointed_at_both_ends_is_one_box() {
        let both = [
            (0.0, 2.1),
            (2.0, 0.0),
            (20.0, 0.0),
            (22.0, 2.1),
            (20.0, 4.2),
            (2.0, 4.2),
        ];
        let found = boxes(&ring(&both, 1));
        assert_eq!(found.len(), 1, "{found:?}");
        let (tip, back) = (found[0].tip, found[0].back);
        assert!(
            (dist(tip, (0.0, 2.1)) < 1e-9 && dist(back, (22.0, 2.1)) < 1e-9)
                || (dist(tip, (22.0, 2.1)) < 1e-9 && dist(back, (0.0, 2.1)) < 1e-9),
            "{tip:?} {back:?}"
        );
        assert_eq!(found[0].handles.len(), 6);
        let b = found[0].bbox;
        assert!(
            dist((b.0, b.1), (0.0, 0.0)) < 1e-9 && dist((b.2, b.3), (22.0, 4.2)) < 1e-9,
            "{b:?}"
        );

        // Two open polylines, one pointing each way, over each other.
        let right = [(2.0, 4.2), (20.0, 4.2), (22.0, 2.1), (20.0, 0.0), (2.0, 0.0)];
        let left = [(20.0, 4.2), (2.0, 4.2), (0.0, 2.1), (2.0, 0.0), (20.0, 0.0)];
        let mut strokes: Vec<Stroke> = Vec::new();
        for (handle, points) in [(1, right), (2, left)] {
            strokes.extend(points.windows(2).map(|w| (Handle::new(handle), w[0], w[1])));
        }
        let found = boxes(&strokes);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].handles.len(), 2);
    }

    #[test]
    fn strokes_that_do_not_meet_make_no_box() {
        let mut strokes = ring(&connector(0.0, 0.0), 1);
        // The back stops short of the lower side.
        strokes[4] = (Handle::new(5), (0.0, 4.2), (0.0, 0.5));
        assert!(boxes(&strokes).is_empty());
        // Within the joining distance it still closes.
        strokes[4] = (Handle::new(5), (0.0, 4.2), (0.0, 0.1));
        assert_eq!(boxes(&strokes).len(), 1);
    }
}
