//! The exploded family: symbols drawn as loose strokes, found as connected
//! components of the geometry no block or circle claimed, cut free of the
//! pipe, signed by shape, and named by the tag beside them or by the
//! dictionary -- then a second pass over the strokes the pipe rule took.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use document::types::Vector3;
use document::{Document, EntityType, Handle};

use super::blocks::{grow, sane};
use super::pairing::match_pairs;
#[path = "valve_body.rs"]
mod valve_body;
#[path = "valve_faces.rs"]
pub(super) mod valve_faces;
use super::valve_tags;
use super::*;
use valve_body::Body;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PrimKind {
    Line,
    Poly,
    Circle,
    Arc,
    Ellipse,
    Solid,
}

impl PrimKind {
    fn letter(self) -> char {
        match self {
            PrimKind::Circle => 'C',
            PrimKind::Arc => 'A',
            PrimKind::Ellipse => 'E',
            PrimKind::Line | PrimKind::Poly | PrimKind::Solid => 'L',
        }
    }
}

/// One loose stroke, paper millimetres.
#[derive(Clone)]
struct Prim {
    kind: PrimKind,
    /// Polyline points; a circle's centre only.
    pts: Vec<(f64, f64)>,
    /// Radius of a circle / arc / ellipse (major), else 0.
    r: f64,
    bbox: (f64, f64, f64, f64),
    /// The entities drawn as this stroke: the one it came from and, after
    /// [`dedupe`], those drawn over it. Empty for a stroke made in a test.
    handles: Vec<Handle>,
}

impl Prim {
    fn new(kind: PrimKind, pts: Vec<(f64, f64)>, r: f64) -> Option<Prim> {
        let mut bbox = None;
        for &(x, y) in &pts {
            grow(&mut bbox, x, y);
        }
        let mut bbox = bbox?;
        if kind == PrimKind::Circle {
            bbox = (bbox.0 - r, bbox.1 - r, bbox.2 + r, bbox.3 + r);
        }
        Some(Prim {
            kind,
            pts,
            r,
            bbox,
            handles: Vec::new(),
        })
    }

    fn longest_segment(&self) -> f64 {
        self.pts
            .windows(2)
            .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
            .fold(0.0, f64::max)
    }

    /// This stroke as a single straight run along one axis, if it is one.
    fn axis_run(&self) -> Option<AxisRun> {
        if !matches!(self.kind, PrimKind::Line | PrimKind::Poly) || self.pts.len() != 2 {
            return None;
        }
        AxisRun::of(self.pts[0], self.pts[1])
    }
}

type Point = (f64, f64);
type BBox = (f64, f64, f64, f64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    Horizontal,
    Vertical,
}

impl Axis {
    fn other(self) -> Axis {
        match self {
            Axis::Horizontal => Axis::Vertical,
            Axis::Vertical => Axis::Horizontal,
        }
    }
}

/// A straight stroke along one axis: where it sits across that axis (`at`)
/// and how far it runs along it (`lo..hi`), paper mm.
#[derive(Clone, Copy)]
struct AxisRun {
    axis: Axis,
    at: f64,
    lo: f64,
    hi: f64,
}

/// A stroke runs along an axis when it strays from it by no more than this
/// (or a thousandth of its length): a pipe snapped a hair off square is
/// still a pipe.
const AXIS_SLACK_MM: f64 = 0.05;

impl AxisRun {
    fn of(a: Point, b: Point) -> Option<AxisRun> {
        let (dx, dy) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
        let slack = AXIS_SLACK_MM.max(1e-3 * dx.max(dy));
        if dx > dy && dy <= slack {
            Some(AxisRun {
                axis: Axis::Horizontal,
                at: (a.1 + b.1) / 2.0,
                lo: a.0.min(b.0),
                hi: a.0.max(b.0),
            })
        } else if dy > dx && dx <= slack {
            Some(AxisRun {
                axis: Axis::Vertical,
                at: (a.0 + b.0) / 2.0,
                lo: a.1.min(b.1),
                hi: a.1.max(b.1),
            })
        } else {
            None
        }
    }

    fn len(&self) -> f64 {
        self.hi - self.lo
    }

    /// Whether this run sits strictly within a box's width across the axis:
    /// through the body, not along one of its edges.
    fn through(&self, bbox: BBox, eps: f64) -> bool {
        let (_, (lo, hi)) = extents(bbox, self.axis);
        self.at > lo + eps && self.at < hi - eps
    }
}

/// The extent of `bbox` along `axis`, and across it.
fn extents(bbox: BBox, axis: Axis) -> ((f64, f64), (f64, f64)) {
    match axis {
        Axis::Horizontal => ((bbox.0, bbox.2), (bbox.1, bbox.3)),
        Axis::Vertical => ((bbox.1, bbox.3), (bbox.0, bbox.2)),
    }
}

/// An axis-aligned straight stroke of the sheet, whether or not it is short
/// enough to be part of a symbol; `prim` indexes it in the loose strokes
/// when it is, `pipe` in the pipe-length strokes kept for the second pass.
#[derive(Clone, Copy)]
struct SheetRun {
    run: AxisRun,
    prim: Option<usize>,
    pipe: Option<usize>,
    ends: [Point; 2],
    handle: Handle,
    pipe_source: bool,
}

/// What [`loose_prims`] takes from a sheet.
struct Loose {
    /// Strokes short enough to be part of a symbol.
    prims: Vec<Prim>,
    /// Straight axis-aligned strokes past the pipe stub length but not past
    /// the longest a symbol stroke can be: pipe, unless the second pass finds
    /// them framed into a symbol.
    pipe_prims: Vec<Prim>,
    /// Every straight axis-aligned stroke, pipe runs included.
    runs: Vec<SheetRun>,
    /// Circles already recognised as symbols, `(centre, radius)`.
    circles: Vec<(Point, f64)>,
    /// Recognised circles that are instrumentation or actuator marks rather
    /// than process endpoints.
    non_pipe_circles: Vec<(Point, f64)>,
    /// The squares panel-mounted bubbles sit in.
    frames: Vec<BBox>,
}

fn arc_points(c: (f64, f64), r: f64, start: f64, end: f64, n: usize) -> Vec<(f64, f64)> {
    let tau = std::f64::consts::TAU;
    let mut span = (end - start).rem_euclid(tau);
    if span == 0.0 {
        span = tau;
    }
    (0..=n)
        .map(|k| {
            let a = start + span * k as f64 / n as f64;
            (c.0 + r * a.cos(), c.1 + r * a.sin())
        })
        .collect()
}

/// The loose strokes of a sheet that can be part of an exploded symbol, with
/// the pipe runs and recognised circles that say where the pipe goes.
pub(super) struct ExplodedExclusions<'a> {
    pub circles: &'a HashSet<Handle>,
    pub process_circles: &'a HashSet<Handle>,
    pub handles: &'a HashSet<Handle>,
    /// The squares panel-mounted bubbles sit in, drawing units. Their
    /// strokes are among `handles`; a stroke that ends on one is a leader.
    pub frames: &'a [BBox],
}

/// The tag written inside a recognised bubble, offered to the exploded pass
/// as lettering is: which symbol the bubble is, where it stands (drawing
/// units), what it reads.
pub(super) struct BubbleTag {
    pub symbol: usize,
    pub at: Point,
    /// The bubble's radius, drawing units.
    pub r: f64,
    /// Where the bubble's leaders point: the far ends of the straight
    /// strokes drawn from its rim, drawing units.
    pub leads: Vec<Point>,
    pub value: String,
}

/// What can name a component: a piece of lettering, or a bubble's tag.
struct Namer<'a> {
    /// Estimated text centre. Used only to inspect an otherwise out-of-range gate.
    text_mid: Option<Point>,
    /// Where it stands, paper mm.
    at: Point,
    value: &'a str,
    /// The lettering's entity. A bubble has none to give: it is a symbol of
    /// its own, and the caller's to deal with once its tag is taken.
    handle: Option<Handle>,
    bubble: bool,
    /// A bubble's radius, paper mm; 0 for lettering.
    r: f64,
    /// Where a bubble's leaders point, paper mm.
    leads: Vec<Point>,
}

/// A leader ends in a component's box, or no further than this short of it
/// (paper mm): on the stem a little above a valve's body.
const LEADER_END_MM: f64 = 1.5;

impl Namer<'_> {
    /// Whether a bubble is drawn to a component: a stroke of the component
    /// ends on the bubble's rim, or a leader from the rim ends in the
    /// component's box -- at the middle of a ball valve no stroke passes
    /// through, or on the stem just above the body. That is the bubble
    /// saying which valve it names.
    fn drawn_to(&self, component: &Component, prims: &[Prim]) -> bool {
        if !self.bubble {
            return false;
        }
        let b = component.bbox;
        let pointed_at = self.leads.iter().any(|p| {
            p.0 >= b.0 - LEADER_END_MM
                && p.0 <= b.2 + LEADER_END_MM
                && p.1 >= b.1 - LEADER_END_MM
                && p.1 <= b.3 + LEADER_END_MM
        });
        pointed_at
            || component.idxs.iter().any(|&i| {
                let prim = &prims[i];
                prim.kind != PrimKind::Circle
                    && [prim.pts.first(), prim.pts.last()]
                        .into_iter()
                        .flatten()
                        .any(|p| {
                            ((p.0 - self.at.0).hypot(p.1 - self.at.1) - self.r).abs()
                                <= BUBBLE_TOUCH_MM
                        })
            })
    }

    /// How far this stands from a component, paper mm. Lettering is
    /// measured from its anchor to the component's centre, as a tag is
    /// written against the symbol it names. A bubble is as big as the valve
    /// it stands at, and stands beside the actuator: what counts there is
    /// the clear space between its rim and the component's box.
    fn distance_to(&self, component: &Component) -> f64 {
        if !self.bubble {
            return (component.centre.0 - self.at.0).hypot(component.centre.1 - self.at.1);
        }
        let b = component.bbox;
        let dx = (b.0 - self.at.0).max(0.0).max(self.at.0 - b.2);
        let dy = (b.1 - self.at.1).max(0.0).max(self.at.1 - b.3);
        (dx.hypot(dy) - self.r).max(0.0)
    }
}

fn loose_prims(
    doc: &Document,
    upm: f64,
    rules: &ShapeRules,
    excluded: &ExplodedExclusions<'_>,
) -> Loose {
    let mm = |v: f64| v / upm;
    // Strokes short enough for a symbol, with their axis run if straight;
    // pipe runs go straight to `out.runs`.
    let mut kept: Vec<(Prim, Option<AxisRun>)> = Vec::new();
    let mut pipes: Vec<(Prim, AxisRun)> = Vec::new();
    let mut out = Loose {
        prims: Vec::new(),
        pipe_prims: Vec::new(),
        runs: Vec::new(),
        circles: Vec::new(),
        non_pipe_circles: Vec::new(),
        frames: excluded
            .frames
            .iter()
            .map(|f| (mm(f.0), mm(f.1), mm(f.2), mm(f.3)))
            .collect(),
    };
    for entity in doc.model_space_entities() {
        let handle = entity.common().handle;
        // A grouped circle is still recorded below as a recognised circle so
        // a stem ending on its rim is not trimmed; every other grouped member
        // is absent from both exploded-shape passes.
        if excluded.handles.contains(&handle) && !excluded.circles.contains(&handle) {
            continue;
        }
        let layer = entity.common().layer.as_str();
        if is_legend_layer(layer) || rules.skip_layers.iter().any(|l| l == layer) {
            continue;
        }
        let prim = match entity {
            EntityType::Line(l) => Prim::new(
                PrimKind::Line,
                vec![(mm(l.start.x), mm(l.start.y)), (mm(l.end.x), mm(l.end.y))],
                0.0,
            ),
            EntityType::LwPolyline(p) => {
                let mut pts: Vec<(f64, f64)> = p
                    .vertices
                    .iter()
                    .map(|v| (mm(v.location.x), mm(v.location.y)))
                    .collect();
                if p.is_closed && pts.len() > 2 {
                    pts.push(pts[0]);
                }
                Prim::new(PrimKind::Poly, pts, 0.0)
            }
            EntityType::Polyline2D(p) => {
                let mut pts: Vec<(f64, f64)> = p
                    .vertices
                    .iter()
                    .map(|v| (mm(v.location.x), mm(v.location.y)))
                    .collect();
                if p.flags.is_closed() && pts.len() > 2 {
                    pts.push(pts[0]);
                }
                Prim::new(PrimKind::Poly, pts, 0.0)
            }
            EntityType::Circle(c) => {
                let r = mm(c.radius);
                let centre = (mm(c.center.x), mm(c.center.y));
                if excluded.circles.contains(&c.common.handle) {
                    if sane(centre.0) && sane(centre.1) && sane(r) {
                        out.circles.push((centre, r));
                        if !excluded.process_circles.contains(&c.common.handle) {
                            out.non_pipe_circles.push((centre, r));
                        }
                    }
                    continue;
                }
                if r > rules.max_circle_mm {
                    continue;
                }
                Prim::new(PrimKind::Circle, vec![centre], r)
            }
            EntityType::Arc(a) => {
                let r = mm(a.radius);
                Prim::new(
                    PrimKind::Arc,
                    arc_points(
                        (mm(a.center.x), mm(a.center.y)),
                        r,
                        a.start_angle,
                        a.end_angle,
                        6,
                    ),
                    r,
                )
            }
            EntityType::Ellipse(e) => {
                let (cx, cy) = (mm(e.center.x), mm(e.center.y));
                let (ax, ay) = (mm(e.major_axis.x), mm(e.major_axis.y));
                let ratio = e.minor_axis_ratio;
                let pts = (0..=12)
                    .map(|k| {
                        let t = std::f64::consts::TAU * k as f64 / 12.0;
                        (
                            cx + ax * t.cos() - ay * ratio * t.sin(),
                            cy + ay * t.cos() + ax * ratio * t.sin(),
                        )
                    })
                    .collect();
                Prim::new(PrimKind::Ellipse, pts, ax.hypot(ay))
            }
            EntityType::Solid(s) => {
                let p = |v: Vector3| (mm(v.x), mm(v.y));
                let corners = [
                    p(s.first_corner),
                    p(s.second_corner),
                    p(s.fourth_corner),
                    p(s.third_corner),
                    p(s.first_corner),
                ];
                Prim::new(PrimKind::Solid, corners.to_vec(), 0.0)
            }
            _ => continue,
        };
        let Some(mut prim) = prim else {
            continue;
        };
        if !(sane(prim.bbox.0) && sane(prim.bbox.1) && sane(prim.bbox.2) && sane(prim.bbox.3)) {
            continue;
        }
        prim.handles.push(entity.common().handle);
        let run = prim.axis_run();
        // Too long for a symbol stroke, or a straight axis run past the pipe
        // stub length: pipe (or an instrument leader), not symbol. A run of
        // pipe stub length that a symbol stroke could still be is kept aside
        // for the second pass.
        let too_long =
            prim.kind != PrimKind::Circle && prim.longest_segment() > rules.max_stroke_mm;
        let stub = rules.pipe_stub_mm > 0.0 && run.is_some_and(|r| r.len() > rules.pipe_stub_mm);
        let pipe_source = stub && rules.is_pipe_source_layer(layer);
        match run {
            Some(run) if too_long => out.runs.push(SheetRun {
                run,
                prim: None,
                pipe: None,
                ends: [prim.pts[0], prim.pts[1]],
                handle,
                pipe_source,
            }),
            Some(run) if stub => pipes.push((prim, run)),
            // Too long and not one straight run: pipe drawn as a single
            // polyline round its corners. Each straight piece of it along an
            // axis is a run. A closed one is a box -- a skid's edge, a
            // vessel -- and no pipe.
            _ if too_long => {
                if prim.kind == PrimKind::Poly && prim.pts.first() != prim.pts.last() {
                    let pipe_source = rules.pipe_stub_mm > 0.0 && rules.is_pipe_source_layer(layer);
                    for piece in prim.pts.windows(2) {
                        if let Some(run) = AxisRun::of(piece[0], piece[1]) {
                            out.runs.push(SheetRun {
                                run,
                                prim: None,
                                pipe: None,
                                ends: [piece[0], piece[1]],
                                handle,
                                pipe_source,
                            });
                        }
                    }
                }
            }
            _ => kept.push((prim, run)),
        }
    }
    let (prims, runs): (Vec<Prim>, Vec<Option<AxisRun>>) = kept.into_iter().unzip();
    let (prims, index) = dedupe(prims, rules.touch_mm);
    for (old, run) in runs.into_iter().enumerate() {
        if let (Some(run), Some(prim)) = (run, index[old]) {
            out.runs.push(SheetRun {
                run,
                prim: Some(prim),
                pipe: None,
                ends: [prims[prim].pts[0], prims[prim].pts[1]],
                handle: prims[prim].handles[0],
                pipe_source: false,
            });
        }
    }
    out.prims = prims;
    let mut pipe_prims = Vec::with_capacity(pipes.len());
    let mut runs = Vec::with_capacity(pipes.len());
    for (prim, run) in pipes {
        pipe_prims.push(prim);
        runs.push(run);
    }
    let (pipe_prims, index) = dedupe(pipe_prims, rules.touch_mm);
    for (old, run) in runs.into_iter().enumerate() {
        if let Some(pipe) = index[old] {
            out.runs.push(SheetRun {
                run,
                prim: None,
                pipe: Some(pipe),
                ends: [pipe_prims[pipe].pts[0], pipe_prims[pipe].pts[1]],
                handle: pipe_prims[pipe].handles[0],
                pipe_source: pipe_prims[pipe].handles.iter().any(|handle| {
                    doc.get_entity(*handle)
                        .is_some_and(|entity| rules.is_pipe_source_layer(&entity.common().layer))
                }),
            });
        }
    }
    out.pipe_prims = pipe_prims;
    let non_pipe_circles = &out.non_pipe_circles;
    // On the edge of a panel bubble's square, as on a bubble's rim.
    let frames = &out.frames;
    let on_frame = |point: &Point| {
        frames.iter().any(|&(x0, y0, x1, y1)| {
            let e = STEM_END_MM;
            let within =
                point.0 >= x0 - e && point.0 <= x1 + e && point.1 >= y0 - e && point.1 <= y1 + e;
            within
                && ((point.0 - x0).abs() <= e
                    || (point.0 - x1).abs() <= e
                    || (point.1 - y0).abs() <= e
                    || (point.1 - y1).abs() <= e)
        })
    };
    let mut instrument: Vec<bool> = out
        .runs
        .iter()
        .map(|run| {
            run.pipe_source
                && run.ends.iter().any(|point| {
                    on_frame(point)
                        || non_pipe_circles.iter().any(|&(centre, radius)| {
                            ((point.0 - centre.0).hypot(point.1 - centre.1) - radius).abs()
                                <= STEM_END_MM
                        })
                })
        })
        .collect();
    let mut queue: Vec<usize> = instrument
        .iter()
        .enumerate()
        .filter_map(|(index, is_instrument)| (*is_instrument).then_some(index))
        .collect();
    // A leader hands its mark on to the strokes that carry it on or hang off
    // it -- an end of theirs lies on it -- and not to the stroke it ends on:
    // a leader runs to the pipe it taps, and the pipe is no leader. Handing
    // the mark both ways took the header a gauge sits on, and through it
    // every pipe of the sheet that joins that header.
    let hangs_off = |leader: &SheetRun, other: &SheetRun| {
        other.ends.iter().any(|point| {
            point_segment_distance(*point, leader.ends[0], leader.ends[1]) <= rules.touch_mm
        })
    };
    while let Some(current) = queue.pop() {
        for (candidate, is_instrument) in instrument.iter_mut().enumerate() {
            if !*is_instrument
                && out.runs[candidate].pipe_source
                && hangs_off(&out.runs[current], &out.runs[candidate])
            {
                *is_instrument = true;
                queue.push(candidate);
            }
        }
    }
    for (run, instrument) in out.runs.iter_mut().zip(instrument) {
        if instrument {
            run.pipe_source = false;
        }
    }
    out
}

/// Whether two strokes are the same drawing: same kind of mark, same points
/// (either way round, within `eps`), same radius.
fn same_stroke(a: &Prim, b: &Prim, eps: f64) -> bool {
    if a.kind.letter() != b.kind.letter() || a.pts.len() != b.pts.len() || (a.r - b.r).abs() > eps {
        return false;
    }
    let close = |p: Point, q: Point| (p.0 - q.0).abs() <= eps && (p.1 - q.1).abs() <= eps;
    a.pts.iter().zip(&b.pts).all(|(&p, &q)| close(p, q))
        || a.pts
            .iter()
            .zip(b.pts.iter().rev())
            .all(|(&p, &q)| close(p, q))
}

/// Drop strokes drawn twice over: a line on top of an identical polyline, a
/// diagonal repeated. A symbol with one of its lines doubled then has the id
/// of the symbol drawn once, and a doubled piece of pipe between two valves
/// is one piece, so taking it out does part them. The stroke kept takes the
/// dropped ones' entities, so the symbol still owns everything drawn for it.
/// Returns the strokes kept and, per input stroke, its new index (`None` =
/// dropped).
fn dedupe(mut prims: Vec<Prim>, eps: f64) -> (Vec<Prim>, Vec<Option<usize>>) {
    let mut order: Vec<usize> = (0..prims.len()).collect();
    order.sort_by(|&a, &b| prims[a].bbox.0.total_cmp(&prims[b].bbox.0));
    let mut dropped = vec![false; prims.len()];
    for (n, &i) in order.iter().enumerate() {
        if dropped[i] {
            continue;
        }
        for &j in &order[n + 1..] {
            if prims[j].bbox.0 - prims[i].bbox.0 > eps {
                break;
            }
            if !dropped[j] && same_stroke(&prims[i], &prims[j], eps) {
                dropped[j] = true;
                let taken = std::mem::take(&mut prims[j].handles);
                prims[i].handles.extend(taken);
            }
        }
    }
    let mut index = vec![None; prims.len()];
    let mut out = Vec::with_capacity(prims.len());
    for (i, prim) in prims.into_iter().enumerate() {
        if !dropped[i] {
            index[i] = Some(out.len());
            out.push(prim);
        }
    }
    (out, index)
}

fn point_segment_distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    if len2 == 0.0 {
        return (p.0 - a.0).hypot(p.1 - a.1);
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
    (p.0 - (a.0 + t * dx)).hypot(p.1 - (a.1 + t * dy))
}

/// Whether segments `a`–`b` and `c`–`d` cross (proper intersection).
fn segments_cross(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)) -> bool {
    let orient = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| {
        (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
    };
    let (o1, o2) = (orient(a, b, c), orient(a, b, d));
    let (o3, o4) = (orient(c, d, a), orient(c, d, b));
    o1 * o2 < 0.0 && o3 * o4 < 0.0
}

/// Whether an end of one stroke lies on the other (either way round), two
/// strokes cross (the X of a valve drawn as two lines), or two circles meet.
fn touches(a: &Prim, b: &Prim, eps: f64) -> bool {
    for (p, q) in [(a, b), (b, a)] {
        for &e in &p.pts {
            if q.kind == PrimKind::Circle {
                let d = (e.0 - q.pts[0].0).hypot(e.1 - q.pts[0].1);
                if (d - q.r).abs() <= eps || d <= eps {
                    return true;
                }
            } else if q
                .pts
                .windows(2)
                .any(|w| point_segment_distance(e, w[0], w[1]) <= eps)
            {
                return true;
            }
        }
    }
    if a.kind == PrimKind::Circle && b.kind == PrimKind::Circle {
        let d = (a.pts[0].0 - b.pts[0].0).hypot(a.pts[0].1 - b.pts[0].1);
        if d <= eps || (d - (a.r + b.r)).abs() <= eps || (d - (a.r - b.r).abs()).abs() <= eps {
            return true;
        }
    }
    if a.kind != PrimKind::Circle && b.kind != PrimKind::Circle {
        for s in a.pts.windows(2) {
            for t in b.pts.windows(2) {
                if segments_cross(s[0], s[1], t[0], t[1]) {
                    return true;
                }
            }
        }
    }
    false
}

/// Groups of strokes that touch, transitively.
fn components(prims: &[Prim], eps: f64) -> Vec<Vec<usize>> {
    let mut parent: Vec<usize> = (0..prims.len()).collect();
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, p) in prims.iter().enumerate() {
        let (x0, y0, x1, y1) = p.bbox;
        let cell = |v: f64| (v / COMPONENT_CELL_MM).floor() as i64;
        for gx in cell(x0)..=cell(x1) {
            for gy in cell(y0)..=cell(y1) {
                grid.entry((gx, gy)).or_default().push(i);
            }
        }
    }
    let mut checked: HashSet<(usize, usize)> = HashSet::new();
    for items in grid.values() {
        for (n, &i) in items.iter().enumerate() {
            for &j in &items[n + 1..] {
                let key = (i.min(j), i.max(j));
                if !checked.insert(key) {
                    continue;
                }
                let (bi, bj) = (prims[i].bbox, prims[j].bbox);
                if bi.0 > bj.2 + eps || bj.0 > bi.2 + eps || bi.1 > bj.3 + eps || bj.1 > bi.3 + eps
                {
                    continue;
                }
                if touches(&prims[i], &prims[j], eps) {
                    let (ri, rj) = (find(&mut parent, i), find(&mut parent, j));
                    if ri != rj {
                        parent[ri] = rj;
                    }
                }
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..prims.len() {
        let root = find(&mut parent, i);
        groups.entry(root).or_default().push(i);
    }
    // Which stroke a component's root lands on depends on the order the
    // pairs came in, and that is a HashMap's -- a different one every run,
    // which put the symbols in a different order every run (the panel's rows
    // jumped, `End::Symbol(i)` moved). By first stroke the order is the
    // sheet's own.
    let mut groups: Vec<Vec<usize>> = groups.into_values().collect();
    groups.sort_by_key(|group| group[0]);
    groups
}

/// Box of a set of strokes.
fn group_bbox(prims: &[Prim], idxs: &[usize]) -> Option<BBox> {
    let mut bbox = None;
    for &i in idxs {
        let b = prims[i].bbox;
        grow(&mut bbox, b.0, b.1);
        grow(&mut bbox, b.2, b.3);
    }
    bbox
}

/// Connected parts of `idxs` when `without` is taken out, by the touch
/// relation among the remaining strokes.
fn parts_without(prims: &[Prim], idxs: &[usize], without: usize, eps: f64) -> Vec<Vec<usize>> {
    let rest: Vec<usize> = idxs.iter().copied().filter(|&i| i != without).collect();
    let mut seen = vec![false; rest.len()];
    let mut parts = Vec::new();
    for start in 0..rest.len() {
        if seen[start] {
            continue;
        }
        let mut part = vec![rest[start]];
        seen[start] = true;
        let mut queue = vec![start];
        while let Some(a) = queue.pop() {
            for b in 0..rest.len() {
                if !seen[b] && touches(&prims[rest[a]], &prims[rest[b]], eps) {
                    seen[b] = true;
                    part.push(rest[b]);
                    queue.push(b);
                }
            }
        }
        parts.push(part);
    }
    parts
}

/// A part cut off a component must be at least this wide and this tall to
/// count as a symbol rather than a bit of pipe or a tick.
const MIN_PART_SIDE_MM: f64 = 0.5;

/// A run reaching within this of a box's edge enters it.
const REACH_MM: f64 = 0.2;

/// A stub whose free end lies within this of a recognised circle's rim is a
/// stem to that circle (an actuator mark, a drain point), not pipe.
const STEM_END_MM: f64 = 0.1;

/// Whether point `p` lies on stroke `q` (within `eps`).
fn point_on_prim(p: Point, q: &Prim, eps: f64) -> bool {
    if q.kind == PrimKind::Circle {
        let d = (p.0 - q.pts[0].0).hypot(p.1 - q.pts[0].1);
        return (d - q.r).abs() <= eps;
    }
    q.pts
        .windows(2)
        .any(|w| point_segment_distance(p, w[0], w[1]) <= eps)
}

/// Whether a straight run along `axis` that is not one of the part's own
/// strokes (`own`) enters the part from outside: it lies within the part's
/// width across the axis and reaches either of its edges along the axis, or
/// passes straight through. That is a pipe (or an instrument leader) drawn
/// into the symbol. `runs` are the runs that can do so -- see
/// [`runs_for_group`].
fn threaded(
    runs: &[SheetRun],
    own: impl Fn(usize) -> bool,
    bbox: BBox,
    axis: Axis,
    eps: f64,
) -> bool {
    let ((lo, hi), _) = extents(bbox, axis);
    runs.iter().any(|r| {
        r.run.axis == axis
            && r.prim.is_none_or(|i| !own(i))
            && r.run.through(bbox, eps)
            && (((r.run.hi - lo).abs() <= REACH_MM && r.run.lo < lo)
                || ((r.run.lo - hi).abs() <= REACH_MM && r.run.hi > hi)
                || (r.run.lo <= lo + REACH_MM && r.run.hi >= hi - REACH_MM))
    })
}

/// The runs that can enter a component's parts from outside and so keep a
/// bridge from being cut: the pipe runs (no stroke of the pass) and the
/// component's own strokes -- the stubs trimmed off it are pipe too. Another
/// symbol's stroke is neither: the stem arrow drawn 0.07 mm off a gate valve
/// has a 0.2 mm base that would otherwise "enter" the valve and hold the
/// three valves of SP02-05's relief branch together. Empty when the
/// component is too small for [`split_at_bridges`] to cut at all.
fn runs_for_group(runs: &[SheetRun], group: &[usize], min_strokes: usize) -> Vec<SheetRun> {
    if min_strokes == 0 || group.len() < 2 * min_strokes + 1 {
        return Vec::new();
    }
    runs.iter()
        .filter(|r| r.prim.is_none_or(|i| group.contains(&i)))
        .copied()
        .collect()
}

/// Cut a component where a piece of pipe joins two symbols: a straight
/// axis-aligned stroke whose removal leaves at least two parts of
/// `min_strokes` strokes and some width and height, running through the
/// body of each part rather than along an edge -- unless the pipe enters one
/// of those parts the other way, in which case the stroke is a stem or a
/// branch and belongs to the symbol. The pipe piece is dropped and each part
/// is cut again the same way. `runs` as [`runs_for_group`] gives them.
fn split_at_bridges(
    prims: &[Prim],
    runs: &[SheetRun],
    idxs: Vec<usize>,
    min_strokes: usize,
    eps: f64,
) -> Vec<Vec<usize>> {
    if min_strokes == 0 || idxs.len() < 2 * min_strokes + 1 {
        return vec![idxs];
    }
    for &candidate in &idxs {
        let Some(bridge) = prims[candidate].axis_run() else {
            continue;
        };
        let parts = parts_without(prims, &idxs, candidate, eps);
        let substantial: Vec<(&Vec<usize>, BBox)> = parts
            .iter()
            .filter_map(|part| {
                let bbox = group_bbox(prims, part)?;
                let side = (bbox.2 - bbox.0).min(bbox.3 - bbox.1);
                (part.len() >= min_strokes && side >= MIN_PART_SIDE_MM).then_some((part, bbox))
            })
            .collect();
        if substantial.len() < 2 || !substantial.iter().all(|(_, b)| bridge.through(*b, eps)) {
            continue;
        }
        let crossed = substantial.iter().any(|(part, bbox)| {
            threaded(runs, |i| part.contains(&i), *bbox, bridge.axis.other(), eps)
        });
        if crossed {
            continue;
        }
        return parts
            .into_iter()
            .flat_map(|part| split_at_bridges(prims, runs, part, min_strokes, eps))
            .collect();
    }
    vec![idxs]
}

/// Drop the pipe left touching a symbol: a straight axis-aligned stroke
/// attached to the rest at one end only, whose free end sticks out past the
/// rest along its own axis while it lies within the rest's width -- the
/// pipe entering the symbol, or turning a corner at its edge -- and whose
/// free end touches no recognised circle (a stem to an actuator mark or a
/// drain point looks the same and is part of the symbol). A tick at the
/// symbol's edge ends where the body ends and so does not stick out. Done
/// until nothing changes, so a stub drawn in two pieces goes too. A symbol
/// so has one id whatever length of pipe was drawn against it.
#[derive(Clone, Copy)]
struct TrimmedStub {
    prim: usize,
    attached: Point,
}

fn trim_pipe_stubs(
    prims: &[Prim],
    mut idxs: Vec<usize>,
    circles: &[(Point, f64)],
    eps: f64,
    trimmed: &mut Vec<TrimmedStub>,
) -> Vec<usize> {
    loop {
        if idxs.len() < 2 {
            return idxs;
        }
        let stub = idxs.iter().enumerate().find_map(|(at, &i)| {
            let p = &prims[i];
            let run = p.axis_run()?;
            let attached = |e: Point| {
                idxs.iter()
                    .any(|&j| j != i && point_on_prim(e, &prims[j], eps))
            };
            let (attached, free) = match (attached(p.pts[0]), attached(p.pts[1])) {
                (true, false) => (p.pts[0], p.pts[1]),
                (false, true) => (p.pts[1], p.pts[0]),
                _ => return None,
            };
            let rest: Vec<usize> = idxs.iter().copied().filter(|&j| j != i).collect();
            let core = group_bbox(prims, &rest)?;
            let ((lo, hi), (across_lo, across_hi)) = extents(core, run.axis);
            let along = match run.axis {
                Axis::Horizontal => free.0,
                Axis::Vertical => free.1,
            };
            let sticks_out = along < lo - eps || along > hi + eps;
            let within = run.at >= across_lo - eps && run.at <= across_hi + eps;
            let to_a_circle = circles
                .iter()
                .any(|&(c, r)| ((free.0 - c.0).hypot(free.1 - c.1) - r).abs() <= STEM_END_MM);
            (sticks_out && within && !to_a_circle)
                .then_some((at, TrimmedStub { prim: i, attached }))
        });
        match stub {
            Some((at, stub)) => {
                if !trimmed.iter().any(|item| item.prim == stub.prim) {
                    trimmed.push(stub);
                }
                idxs.remove(at);
            }
            None => return idxs,
        }
    }
}

/// The eight symmetries of the square.
const SYMMETRIES: [fn(Point) -> Point; 8] = [
    |(x, y)| (x, y),
    |(x, y)| (-y, x),
    |(x, y)| (-x, -y),
    |(x, y)| (y, -x),
    |(x, y)| (-x, y),
    |(x, y)| (y, x),
    |(x, y)| (x, -y),
    |(x, y)| (-y, -x),
];

/// A string that is the same for every placement of a shape at any rotation
/// by 90° or mirror: strokes about the box centre, rounded to `q`, under the
/// symmetry that sorts lowest.
fn signature(prims: &[Prim], idxs: &[usize], centre: (f64, f64), q: f64) -> String {
    // (stroke kind, points about the centre, radius in quanta)
    let tokens: Vec<(char, Vec<Point>, i64)> = idxs
        .iter()
        .map(|&i| {
            let p = &prims[i];
            let rel = |pt: Point| (pt.0 - centre.0, pt.1 - centre.1);
            let pts = match p.kind {
                PrimKind::Circle => vec![rel(p.pts[0])],
                PrimKind::Arc | PrimKind::Ellipse => vec![
                    rel(p.pts[0]),
                    rel(p.pts[p.pts.len() - 1]),
                    rel(p.pts[p.pts.len() / 2]),
                ],
                _ => p.pts.iter().map(|&pt| rel(pt)).collect(),
            };
            (p.kind.letter(), pts, (p.r / q).round() as i64)
        })
        .collect();
    let mut best: Option<String> = None;
    for sym in SYMMETRIES {
        let mut rows: Vec<String> = tokens
            .iter()
            .map(|(kind, pts, r)| {
                let mut q_pts: Vec<(i64, i64)> = pts
                    .iter()
                    .map(|&pt| {
                        let (x, y) = sym(pt);
                        ((x / q).round() as i64, (y / q).round() as i64)
                    })
                    .collect();
                // A stroke reads the same from either end.
                let reversed: Vec<(i64, i64)> = q_pts.iter().rev().copied().collect();
                if reversed < q_pts {
                    q_pts = reversed;
                }
                format!("{kind}{r}:{q_pts:?}")
            })
            .collect();
        rows.sort();
        let s = rows.join("|");
        if best.as_ref().is_none_or(|b| s < *b) {
            best = Some(s);
        }
    }
    best.unwrap_or_default()
}

/// How many units the longest side of a shape is divided into for its
/// family id: coarse enough that the same symbol drawn a little taller or
/// shorter stays in the family, fine enough to tell a ball valve from a gate.
const FAMILY_GRID: f64 = 12.0;

/// A shape's family id: its signature with the size taken out -- strokes
/// about the box centre in twelfths of the longest side rather than in
/// tenths of a millimetre. One symbol drawn 2 mm long on one sheet and
/// 3.5 mm on the next has two shape ids and one family. Written with a
/// leading `~`, so that it is never taken for a shape id.
fn family_id(prims: &[Prim], idxs: &[usize], bbox: BBox, centre: (f64, f64)) -> String {
    let longest = (bbox.2 - bbox.0).max(bbox.3 - bbox.1);
    let hash = fnv1a(signature(prims, idxs, centre, longest / FAMILY_GRID).as_bytes());
    format!("~{:08x}", (hash >> 32) as u32 ^ hash as u32)
}

pub(super) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// A saturated, mid-light colour that differs between shape ids.
pub fn hash_color(hash: u64) -> [u8; 3] {
    let hue = (hash % 360) as f64;
    let (s, l): (f64, f64) = (0.85, 0.55);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (hue / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let byte = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    [byte(r), byte(g), byte(b)]
}

struct Component {
    body: Body,
    /// Box in paper mm.
    bbox: (f64, f64, f64, f64),
    centre: (f64, f64),
    id: String,
    /// The id with the size taken out ([`family_id`]).
    family: String,
    hash: u64,
    /// The strokes, as indices into the pass's stroke list.
    idxs: Vec<usize>,
}

impl Component {
    /// A component of `idxs` with its box, centre and shape id, unless its
    /// box is too small for a symbol or too big for one.
    fn of(prims: &[Prim], idxs: Vec<usize>, rules: &ShapeRules) -> Option<Component> {
        let idxs = if rules.gate_body.is_some() && idxs.len() > 4 {
            valve_body::gate_core(prims, &idxs).unwrap_or(idxs)
        } else {
            idxs
        };
        let bbox = group_bbox(prims, &idxs)?;
        let longest = (bbox.2 - bbox.0).max(bbox.3 - bbox.1);
        if longest < rules.min_box_mm || longest > rules.max_box_mm {
            return None;
        }
        let centre = ((bbox.0 + bbox.2) / 2.0, (bbox.1 + bbox.3) / 2.0);
        let sig = signature(prims, &idxs, centre, rules.quantum_mm);
        let hash = fnv1a(sig.as_bytes());
        Some(Component {
            body: valve_body::inspect(prims, &idxs),
            bbox,
            centre,
            id: format!("{:08x}", (hash >> 32) as u32 ^ hash as u32),
            family: family_id(prims, &idxs, bbox, centre),
            hash,
            idxs,
        })
    }

    /// What the dictionary says this shape is: under its id, else under its
    /// family -- a rule for one size of a symbol outranks the rule for all.
    fn named<'a>(&self, rules: &'a ShapeRules) -> Option<&'a BlockRule> {
        let named = rules
            .dictionary
            .get(&self.id)
            .or_else(|| rules.dictionary.get(&self.family));
        named.or_else(|| {
            if self.body == Body::Gate {
                rules.gate_body.as_ref().filter(|rule| rule.class == "gate")
            } else {
                None
            }
        })
    }

    // With a project gate marker, a shared family alone cannot name
    // an unclaimed cross. Keep exact definitions and tag claims intact.
    fn unclaimed_name<'a>(&self, rules: &ShapeRules, rule: &'a BlockRule) -> (&'a str, &'a str) {
        if self.body == Body::Cross
            && rule.any_tag
            && rule.class == "gate"
            && rules.gate_body.as_ref().is_some_and(|r| r.class == "gate")
            && !rules.dictionary.contains_key(&self.id)
        {
            (valve_tags::UNRESOLVED, "交叉阀体（阀型待核）")
        } else {
            (&rule.class, &rule.label)
        }
    }

    fn strokes(&self) -> usize {
        self.idxs.len()
    }

    /// The entities drawn as this component's strokes.
    fn handles(&self, prims: &[Prim]) -> Vec<Handle> {
        self.idxs
            .iter()
            .flat_map(|&i| prims[i].handles.iter().copied())
            .collect()
    }

    fn size(&self) -> (f64, f64) {
        (self.bbox.2 - self.bbox.0, self.bbox.3 - self.bbox.1)
    }
}

fn component_ports(
    component: &Component,
    prims: &[Prim],
    trimmed: &[TrimmedStub],
    runs: &[SheetRun],
    eps: f64,
) -> Vec<Point> {
    let mut ports = Vec::new();
    let touches_component = |point| {
        component
            .idxs
            .iter()
            .any(|&index| point_on_prim(point, &prims[index], eps))
    };
    let component_handles: HashSet<Handle> = component
        .idxs
        .iter()
        .flat_map(|&index| prims[index].handles.iter().copied())
        .collect();
    let mut push = |point: Point| {
        if !ports
            .iter()
            .any(|existing: &Point| (existing.0 - point.0).hypot(existing.1 - point.1) <= eps)
        {
            ports.push(point);
        }
    };
    for stub in trimmed {
        if touches_component(stub.attached) {
            push(stub.attached);
        }
    }
    for run in runs
        .iter()
        .filter(|run| run.pipe_source && !component_handles.contains(&run.handle))
    {
        for point in run.ends {
            if touches_component(point) {
                push(point);
            }
        }
    }
    ports
}

pub(super) struct Exploded {
    pub(super) symbols: Vec<(Recognized, TagRule)>,
    pub(super) unknown: Vec<UnknownShape>,
    pub(super) unknown_locations: BTreeMap<String, Vec<ExceptionLocation>>,
    pub(super) ports: Vec<(usize, Port)>,
    pub(super) pipe_strokes: Vec<pid_pipes::PipeStroke>,
    /// The bubbles whose tag named a component, as indices into the
    /// `bubbles` the pass was given.
    pub(super) named_by_bubble: Vec<usize>,
    /// (component in this result, bubble in the caller's recognition).
    pub(super) tag_sources: Vec<(usize, usize)>,
}

/// Components of loose geometry, named by the tag beside them or by the
/// shape dictionary, or boxed as repeated unknowns.
pub(super) fn exploded_symbols(
    doc: &Document,
    upm: f64,
    rules: &Rules,
    shape_rules: &ShapeRules,
    excluded: &ExplodedExclusions<'_>,
    lettering: &[Lettering],
    taken_text: &mut [bool],
    bubbles: &[BubbleTag],
) -> Exploded {
    let loose = loose_prims(doc, upm, shape_rules, excluded);
    let prims = loose.prims.as_slice();
    // Everything that can name a component, the lettering first so that its
    // indices are the caller's, then the bubbles; `taken` runs alongside.
    let namers: Vec<Namer<'_>> = lettering
        .iter()
        .map(|l| Namer {
            text_mid: l.reads.map(|_| (l.mid.0 / upm, l.mid.1 / upm)),
            at: (l.at.0 / upm, l.at.1 / upm),
            value: l.value.as_str(),
            handle: Some(l.handle),
            bubble: false,
            r: 0.0,
            leads: Vec::new(),
        })
        .chain(bubbles.iter().map(|b| Namer {
            text_mid: None,
            at: (b.at.0 / upm, b.at.1 / upm),
            value: b.value.as_str(),
            handle: None,
            bubble: true,
            r: b.r / upm,
            leads: b.leads.iter().map(|p| (p.0 / upm, p.1 / upm)).collect(),
        }))
        .collect();
    let mut taken: Vec<bool> = taken_text.to_vec();
    taken.resize(namers.len(), false);
    let mut comps: Vec<Component> = Vec::new();
    let eps = shape_rules.touch_mm;
    let min_strokes = shape_rules.split_min_strokes;
    // Take the pipe out: stubs off each component, then a cut wherever a
    // piece of pipe joins two symbols, then the stubs that cut left behind.
    let mut trimmed_stubs = Vec::new();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for group in components(prims, eps) {
        let group = if min_strokes > 0 {
            trim_pipe_stubs(prims, group, &loose.circles, eps, &mut trimmed_stubs)
        } else {
            group
        };
        let runs = runs_for_group(&loose.runs, &group, min_strokes);
        for part in split_at_bridges(prims, &runs, group, min_strokes, eps) {
            groups.push(if min_strokes > 0 {
                trim_pipe_stubs(prims, part, &loose.circles, eps, &mut trimmed_stubs)
            } else {
                part
            });
        }
    }
    for idxs in groups {
        if idxs.is_empty()
            || (idxs.len() < 2
                && prims[idxs[0]].kind != PrimKind::Circle
                && valve_body::inspect(prims, &idxs) != Body::Gate)
        {
            continue;
        }
        if let Some(comp) = Component::of(prims, idxs, shape_rules) {
            comps.push(comp);
        }
    }

    // ── a tag lettered beside a component names it
    let mut claims: Vec<(f64, usize, usize, usize)> = Vec::new(); // (mm, text, comp, rule)
    for (ri, rule) in rules.tag_classes.iter().enumerate() {
        let reach = rule.radius_mm.unwrap_or(rules.radius_mm);
        if reach <= 0.0 {
            continue;
        }
        for (k, namer) in namers.iter().enumerate() {
            if taken[k]
                || namer.bubble != (rule.written == TagWritten::Bubble)
                || !rules.accepts_tag(namer.value)
                || !shape_matches(&rule.shape, namer.value)
            {
                continue;
            }
            for (ci, c) in comps.iter().enumerate() {
                let (w, h) = c.size();
                if w < rule.min_side_mm || h < rule.min_side_mm {
                    continue;
                }
                // A component its leader runs to is a bubble's however far
                // off the bubble stands.
                let d = namer.distance_to(c);
                if d <= reach || namer.drawn_to(c, prims) {
                    claims.push((d, k, ci, ri));
                }
            }
        }
    }
    add_extent_claims(&mut claims, &comps, &namers, rules, shape_rules, &taken);
    filter_valve_claims(&mut claims, &comps, &namers, rules, shape_rules);
    claims.sort_by(|a, b| a.0.total_cmp(&b.0));
    // First the bubbles that say which valve they name. A bubble's tag goes
    // to the component the bubble is drawn to -- the leader from its rim --
    // or to a shape the dictionary knows as the very thing the tag says, the
    // valve drawn with its actuator. Either is better evidence than being
    // nearest. Without it, lettering written beside the same valve (a relief
    // valve's tag under a motorised valve) takes the valve.
    let own: Vec<usize> = (0..claims.len())
        .filter(|&e| {
            let (_, k, ci, ri) = claims[e];
            namers[k].bubble
                && (namers[k].drawn_to(&comps[ci], prims)
                    || comps[ci].named(shape_rules).is_some_and(|named| {
                        !named.any_tag && named.class == rules.tag_classes[ri].class
                    }))
        })
        .collect();
    let own_pairs: Vec<(f64, usize, usize)> = own
        .iter()
        .map(|&e| (claims[e].0, claims[e].1, claims[e].2))
        .collect();
    let first: Vec<usize> = match_pairs(&own_pairs)
        .into_iter()
        .map(|p| own[p])
        .collect();
    let mut text_first = vec![false; namers.len()];
    let mut comp_first = vec![false; comps.len()];
    for &e in &first {
        text_first[claims[e].1] = true;
        comp_first[claims[e].2] = true;
    }
    // Then the lettering, over the components those bubbles left, as it has
    // always paired. The bubbles still without a valve come after it and
    // take what lettering did not: a bubble stands off from its valve, and
    // being near a neighbouring valve does not outweigh that valve's own tag.
    let lettered = |e: usize| !namers[claims[e].1].bubble && !comp_first[claims[e].2];
    let mut text_used = vec![false; namers.len()];
    let mut comp_used = comp_first.clone();
    // Nearest free pair first, to learn which classes have a symbol on this
    // sheet at all. One none of whose tags finds one (the flame arresters,
    // drawn in pipe-length strokes and filtered out) sits out the pairing
    // below: with no symbol of its own to be had, it could only take another
    // class's.
    let mut found: HashSet<&str> = first
        .iter()
        .map(|&e| rules.tag_classes[claims[e].3].class.as_str())
        .collect();
    for (e, &(_, k, ci, ri)) in claims.iter().enumerate() {
        if !lettered(e) || text_used[k] || comp_used[ci] {
            continue;
        }
        text_used[k] = true;
        comp_used[ci] = true;
        found.insert(rules.tag_classes[ri].class.as_str());
    }
    // Then pair for real, keeping as many tags matched as the candidates
    // allow and, of such pairings, the shortest. A row of valves lettered at
    // one offset (SP02-10's GV0326A..GV0327D: 7 mm apart, each tag 6 mm left
    // of its own valve and 3 mm right of the neighbour's) defeats
    // nearest-first: the whole row shifts by one, the end tag is orphaned and
    // the end valve goes unnamed, though pairing all seven is possible. A
    // shape the dictionary names as some other class is left out here, so
    // that being matched at all never pulls a tag onto it.
    let eligible: Vec<usize> = (0..claims.len())
        .filter(|&e| {
            let (_, _, ci, ri) = claims[e];
            let rule = &rules.tag_classes[ri];
            lettered(e)
                && (found.contains(rule.class.as_str())
                    || (comps[ci].body == Body::Gate && rule.class == "gate")
                    || (comps[ci].body == Body::Cross && rule.class == "globe-valve")
                    || (comps[ci].body == Body::Ball && rule.class == "ball-valve"))
                && !comps[ci]
                    .named(shape_rules)
                    .is_some_and(|named| !named.any_tag && named.class != rule.class)
        })
        .collect();
    let pairs: Vec<(f64, usize, usize)> = eligible
        .iter()
        .map(|&e| (claims[e].0, claims[e].1, claims[e].2))
        .collect();
    let mut chosen: Vec<usize> = match_pairs(&pairs)
        .into_iter()
        .map(|p| eligible[p])
        .collect();
    // What that could not place takes the nearest free component as before:
    // a tag whose only candidate the dictionary names otherwise (SP02-05's
    // PSV0407A, lettered beside a valve drawn like the bleed valves) still
    // names it -- the tag is the stronger evidence.
    text_used.fill(false);
    comp_used.clone_from(&comp_first);
    for &e in &chosen {
        text_used[claims[e].1] = true;
        comp_used[claims[e].2] = true;
    }
    for (e, &(_, k, ci, _)) in claims.iter().enumerate() {
        if !lettered(e) || text_used[k] || comp_used[ci] {
            continue;
        }
        text_used[k] = true;
        comp_used[ci] = true;
        chosen.push(e);
    }
    // Last the bubbles still without a valve: the components nothing has
    // taken and the dictionary does not name as something else, one to one,
    // least clear space first.
    let left: Vec<usize> = (0..claims.len())
        .filter(|&e| {
            let (_, k, ci, ri) = claims[e];
            namers[k].bubble
                && !text_first[k]
                && !comp_used[ci]
                && !comps[ci].named(shape_rules).is_some_and(|named| {
                    !named.any_tag && named.class != rules.tag_classes[ri].class
                })
        })
        .collect();
    let left_pairs: Vec<(f64, usize, usize)> = left
        .iter()
        .map(|&e| (claims[e].0, claims[e].1, claims[e].2))
        .collect();
    chosen.extend(match_pairs(&left_pairs).into_iter().map(|p| left[p]));
    chosen.extend(first.iter().copied());
    // comp -> (rule, text, mm) of its claim, then any further tags.
    let mut claimed: HashMap<usize, (usize, usize, f64, Vec<usize>)> = HashMap::new();
    for e in chosen {
        let (d, k, ci, ri) = claims[e];
        taken[k] = true;
        claimed.insert(ci, (ri, k, d, Vec::new()));
    }
    // Tags still free may join an assembly: a long component already claimed
    // (valves on one branch drawn touching), which then lists them all. The
    // tag has to sit beside the assembly's box, not merely within reach of
    // its centre, or the next branch's tags would drift in.
    if shape_rules.assembly_mm > 0.0 {
        let mut joins: Vec<(f64, usize, usize)> = Vec::new();
        for &(_, k, ci, _) in &claims {
            // A valve its bubble named carries that one tag.
            if taken[k]
                || namers[k].bubble
                || comp_first[ci]
                || !claimed.contains_key(&ci)
                || valve_tags::token(namers[k].value).is_some()
            {
                continue;
            }
            let c = &comps[ci];
            let longest = (c.bbox.2 - c.bbox.0).max(c.bbox.3 - c.bbox.1);
            if longest < shape_rules.assembly_mm {
                continue;
            }
            let at = namers[k].at;
            let dx = (c.bbox.0 - at.0).max(0.0).max(at.0 - c.bbox.2);
            let dy = (c.bbox.1 - at.1).max(0.0).max(at.1 - c.bbox.3);
            let gap = dx.hypot(dy);
            if gap <= shape_rules.assembly_mm {
                joins.push((gap, k, ci));
            }
        }
        joins.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, k, ci) in joins {
            if taken[k] {
                continue;
            }
            if let Some(entry) = claimed.get_mut(&ci) {
                taken[k] = true;
                entry.3.push(k);
            }
        }
    }

    // ── the rest: dictionary, or repeated unknowns
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for (ci, c) in comps.iter().enumerate() {
        let (w, h) = c.size();
        if !claimed.contains_key(&ci)
            && c.named(shape_rules).is_none()
            && w.min(h) >= shape_rules.min_side_mm
        {
            *counts.entry(c.id.as_str()).or_default() += 1;
        }
    }
    let mut summaries: BTreeMap<&str, UnknownShape> = BTreeMap::new();
    let mut nearby: HashMap<&str, HashMap<&str, usize>> = HashMap::new();
    let mut unknown_locations: BTreeMap<String, Vec<ExceptionLocation>> = BTreeMap::new();
    let mut symbols = Vec::new();
    let mut tag_sources = Vec::new();
    let mut record_source = |component: usize, namer: usize| {
        if let Some(index) = namer.checked_sub(lettering.len()) {
            tag_sources.push((component, bubbles[index].symbol));
        }
    };
    let scale = |b: (f64, f64, f64, f64)| (b.0 * upm, b.1 * upm, b.2 * upm, b.3 * upm);
    // Strokes of the components that became symbols (named, ignored or
    // boxed): the second pass leaves them alone.
    let mut in_symbol = vec![false; prims.len()];
    let mut ports = Vec::new();
    for (ci, c) in comps.iter().enumerate() {
        let symbol_index = symbols.len();
        let at = (c.centre.0 * upm, c.centre.1 * upm);
        let source = format!("shape {} ({} strokes)", c.id, c.strokes());
        let repeated = counts.get(c.id.as_str()).copied().unwrap_or(0) >= shape_rules.min_count;
        if claimed.contains_key(&ci) || c.named(shape_rules).is_some() || repeated {
            for &i in &c.idxs {
                in_symbol[i] = true;
            }
        }
        if let Some((ri, k, d, more)) = claimed.get(&ci) {
            let rule = &rules.tag_classes[*ri];
            record_source(symbol_index, *k);
            let mut tag = namers[*k].value.to_string();
            let mut tag_handles: Vec<Handle> = namers[*k].handle.into_iter().collect();
            for &m in more {
                tag.push_str(" + ");
                tag.push_str(namers[m].value);
                record_source(symbol_index, m);
                tag_handles.extend(namers[m].handle);
            }
            symbols.push((
                Recognized {
                    class: rule.class.clone(),
                    label: rule.label.clone(),
                    color: rule.color,
                    at,
                    bbox: scale(c.bbox),
                    source,
                    group: None,
                    known: true,
                    inner_text: Vec::new(),
                    tag: Some(tag),
                    tag_distance_mm: Some(*d),
                    wants_tag: true,
                    report_untagged: rule.report_orphans,
                    lines: Vec::new(),
                    handles: c.handles(prims),
                    tag_handles,
                },
                TagRule::default(),
            ));
        } else if let Some(rule) = c.named(shape_rules) {
            if rule.class == IGNORE_CLASS {
                continue;
            }
            let (class, label) = c.unclaimed_name(shape_rules, rule);
            symbols.push((
                Recognized {
                    class: class.into(),
                    label: label.into(),
                    color: rule.color,
                    at,
                    bbox: scale(c.bbox),
                    source,
                    group: None,
                    known: true,
                    inner_text: Vec::new(),
                    tag: None,
                    tag_distance_mm: None,
                    wants_tag: rule.class == "gate" || rule.tag.wants_tag(),
                    report_untagged: rule.tag.reports_untagged(),
                    lines: Vec::new(),
                    handles: c.handles(prims),
                    tag_handles: Vec::new(),
                },
                if matches!(rule.class.as_str(), "gate" | "globe-valve" | "ball-valve") {
                    TagRule::default()
                } else {
                    rule.tag.clone()
                },
            ));
        } else if repeated {
            let (w, h) = c.size();
            symbols.push((
                Recognized {
                    class: format!("{SHAPE_CLASS_PREFIX}{}", c.id),
                    label: format!("图形 {}", c.id),
                    color: hash_color(c.hash),
                    at,
                    bbox: scale(c.bbox),
                    source,
                    group: None,
                    known: false,
                    inner_text: Vec::new(),
                    tag: None,
                    tag_distance_mm: None,
                    wants_tag: false,
                    report_untagged: false,
                    lines: Vec::new(),
                    handles: c.handles(prims),
                    tag_handles: Vec::new(),
                },
                TagRule::default(),
            ));
            let summary = summaries
                .entry(c.id.as_str())
                .or_insert_with(|| UnknownShape {
                    id: c.id.clone(),
                    family: c.family.clone(),
                    count: 0,
                    size_mm: (w, h),
                    strokes: c.strokes(),
                    example_at: at,
                    nearby: Vec::new(),
                });
            summary.count += 1;
            unknown_locations
                .entry(c.id.clone())
                .or_default()
                .push(ExceptionLocation {
                    value: c.id.clone(),
                    at,
                    bbox: scale(c.bbox),
                    handles: c.handles(prims),
                });
            let reach = w.max(h) * 0.75 + 4.0;
            let near = nearby.entry(c.id.as_str()).or_default();
            for l in lettering {
                let (lx, ly) = (l.at.0 / upm, l.at.1 / upm);
                if (lx - c.centre.0).abs() <= reach && (ly - c.centre.1).abs() <= reach {
                    *near.entry(l.value.as_str()).or_default() += 1;
                }
            }
        }
        if symbols.len() > symbol_index {
            ports.extend(
                component_ports(c, prims, &trimmed_stubs, &loose.runs, eps)
                    .into_iter()
                    .map(|point| (symbol_index, Port::At((point.0 * upm, point.1 * upm)))),
            );
        }
    }
    let mut unknown: Vec<UnknownShape> = summaries
        .into_iter()
        .map(|(id, mut summary)| {
            let mut near: Vec<(String, usize)> = nearby
                .remove(id)
                .unwrap_or_default()
                .into_iter()
                .map(|(v, n)| (v.to_string(), n))
                .collect();
            near.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            near.truncate(4);
            summary.nearby = near;
            summary
        })
        .collect();
    unknown.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.id.cmp(&b.id)));

    // ── second pass: the tags still free, over the strokes the pipe rule took
    let mut recovered_symbol_handles = HashSet::new();
    if shape_rules.recover_min_runs > 0 && shape_rules.pipe_stub_mm > 0.0 {
        for RecoveredSymbol {
            component: comp,
            handles,
            claim,
            ports: component_ports,
        } in recovered_symbols(&loose, &in_symbol, rules, shape_rules, &namers, &mut taken)
        {
            if claim.is_some() || comp.named(shape_rules).is_some() {
                recovered_symbol_handles.extend(handles.iter().copied());
            }
            let symbol_index = symbols.len();
            let at = (comp.centre.0 * upm, comp.centre.1 * upm);
            let source = format!(
                "shape {} ({} strokes, second pass)",
                comp.id,
                comp.strokes()
            );
            if let Some((ri, k, d)) = claim {
                record_source(symbol_index, k);
                let rule = &rules.tag_classes[ri];
                symbols.push((
                    Recognized {
                        class: rule.class.clone(),
                        label: rule.label.clone(),
                        color: rule.color,
                        at,
                        bbox: scale(comp.bbox),
                        source,
                        group: None,
                        known: true,
                        inner_text: Vec::new(),
                        tag: Some(namers[k].value.to_string()),
                        tag_distance_mm: Some(d),
                        wants_tag: true,
                        report_untagged: rule.report_orphans,
                        lines: Vec::new(),
                        handles,
                        tag_handles: namers[k].handle.into_iter().collect(),
                    },
                    TagRule::default(),
                ));
            } else if let Some(rule) = comp.named(shape_rules) {
                if rule.class == IGNORE_CLASS {
                    continue;
                }
                let (class, label) = comp.unclaimed_name(shape_rules, rule);
                symbols.push((
                    Recognized {
                        class: class.into(),
                        label: label.into(),
                        color: rule.color,
                        at,
                        bbox: scale(comp.bbox),
                        source,
                        group: None,
                        known: true,
                        inner_text: Vec::new(),
                        tag: None,
                        tag_distance_mm: None,
                        wants_tag: rule.class == "gate" || rule.tag.wants_tag(),
                        report_untagged: rule.tag.reports_untagged(),
                        lines: Vec::new(),
                        handles,
                        tag_handles: Vec::new(),
                    },
                    if matches!(rule.class.as_str(), "gate" | "globe-valve" | "ball-valve") {
                        TagRule::default()
                    } else {
                        rule.tag.clone()
                    },
                ));
            }
            if symbols.len() > symbol_index {
                ports.extend(
                    component_ports
                        .into_iter()
                        .map(|point| (symbol_index, Port::At((point.0 * upm, point.1 * upm)))),
                );
            }
        }
    }
    let mut symbol_handles: HashSet<Handle> = symbols
        .iter()
        .flat_map(|(symbol, _)| symbol.handles.iter().copied())
        .collect();
    symbol_handles.extend(
        in_symbol
            .iter()
            .enumerate()
            .filter(|(_, used)| **used)
            .flat_map(|(index, _)| prims[index].handles.iter().copied()),
    );
    symbol_handles.extend(recovered_symbol_handles);
    valve_faces::complete(doc, &loose, &mut symbols, &mut symbol_handles);
    let handles_of = |run: &SheetRun| -> Vec<Handle> {
        match (run.prim, run.pipe) {
            (Some(prim), _) => loose.prims[prim].handles.clone(),
            (None, Some(pipe)) => loose.pipe_prims[pipe].handles.clone(),
            (None, None) => vec![run.handle],
        }
    };
    let mut pipe_strokes: Vec<pid_pipes::PipeStroke> = Vec::new();
    for run in loose.runs.iter().filter(|run| run.pipe_source) {
        let handles = handles_of(run);
        if handles.iter().any(|handle| symbol_handles.contains(handle)) {
            continue;
        }
        let start = (run.ends[0].0 * upm, run.ends[0].1 * upm);
        let end = (run.ends[1].0 * upm, run.ends[1].1 * upm);
        let same = |stroke: &pid_pipes::PipeStroke| {
            let close = |a: Point, b: Point| {
                (a.0 - b.0).abs() <= eps * upm && (a.1 - b.1).abs() <= eps * upm
            };
            (close(stroke.start, start) && close(stroke.end, end))
                || (close(stroke.start, end) && close(stroke.end, start))
        };
        if let Some(existing) = pipe_strokes.iter_mut().find(|stroke| same(stroke)) {
            for handle in handles {
                if !existing.handles.contains(&handle) {
                    existing.handles.push(handle);
                }
            }
        } else {
            pipe_strokes.push(pid_pipes::PipeStroke {
                handles,
                start,
                end,
            });
        }
    }
    if shape_rules.pipe_gap_mm > 0.0 {
        let free = |run: &&SheetRun| {
            !handles_of(run)
                .iter()
                .any(|handle| symbol_handles.contains(handle))
        };
        // The piece of a line between two crossings close together is too
        // short to have been offered as pipe.
        let links: Vec<pid_pipes::PipeStroke> = loose
            .runs
            .iter()
            .filter(|run| run.prim.is_some())
            .filter(free)
            .filter(|run| {
                handles_of(run).iter().any(|handle| {
                    doc.get_entity(*handle).is_some_and(|entity| {
                        shape_rules.is_pipe_source_layer(&entity.common().layer)
                    })
                })
            })
            .map(|run| pid_pipes::PipeStroke {
                handles: handles_of(run),
                start: (run.ends[0].0 * upm, run.ends[0].1 * upm),
                end: (run.ends[1].0 * upm, run.ends[1].1 * upm),
            })
            .collect();
        // What a pipe steps over: any long stroke of the sheet, pipe or not,
        // that is no part of a symbol.
        let crossers: Vec<AxisRun> = loose
            .runs
            .iter()
            .filter(|run| run.prim.is_none())
            .filter(free)
            .map(|run| run.run)
            .collect();
        // What stands in a gap and makes it a symbol's place instead: any
        // short stroke, a pipe-length one a symbol holds, a recognised
        // circle.
        let no_handles: &[Handle] = &[];
        let obstacles: Vec<(BBox, &[Handle])> = loose
            .prims
            .iter()
            .chain(loose.pipe_prims.iter().filter(|prim| {
                prim.handles
                    .iter()
                    .any(|handle| symbol_handles.contains(handle))
            }))
            .map(|prim| (prim.bbox, prim.handles.as_slice()))
            .chain(loose.circles.iter().map(|&(centre, r)| {
                (
                    (centre.0 - r, centre.1 - r, centre.0 + r, centre.1 + r),
                    no_handles,
                )
            }))
            .collect();
        pipe_strokes = join_across_crossings(
            pipe_strokes,
            links,
            &crossers,
            &obstacles,
            upm,
            CrossingRules {
                gap_mm: shape_rules.pipe_gap_mm,
                clear_mm: rules.pipes.snap_mm,
                eps,
            },
        );
    }
    taken_text.copy_from_slice(&taken[..lettering.len()]);
    let named_by_bubble = (0..bubbles.len())
        .filter(|bubble| taken[lettering.len() + bubble])
        .collect();
    Exploded {
        symbols,
        unknown,
        unknown_locations,
        ports,
        pipe_strokes,
        named_by_bubble,
        tag_sources,
    }
}

/// The distances [`join_across_crossings`] works to, paper mm.
#[derive(Clone, Copy)]
struct CrossingRules {
    /// The widest gap a line is drawn with where it steps over another.
    gap_mm: f64,
    /// An end nearer a stroke than this is on it: a tee, not a crossing.
    clear_mm: f64,
    /// Two strokes this close across their axis are on one line.
    eps: f64,
}

/// Pipe is drawn broken where another line crosses it without joining it,
/// and the pieces are one pipe. Two on one line with a gap of no more than
/// `gap_mm` between them and nothing else of that line in it are joined when
/// a stroke at right angles passes through the gap: clear of both ends by
/// more than `clear_mm`, and out past the line on both sides by as much --
/// an end nearer than that is a tee onto the stroke and not a step over it.
/// The gap has nothing else in it: one that an `obstacles` box reaches into
/// along the line is where a symbol sits (a valve on a skid's edge has the
/// edge running through it), and the pipe ends at the symbol.
///
/// `links` are pieces too short to have been offered as pipe. One joins only
/// with a crossing on each side of it, as the piece between two lines
/// crossed close together has; one with a crossing on one side alone is left
/// where it was.
///
/// A joined stroke runs from the first piece's far end to the last's,
/// carries the handles of them all in that order, and takes the first one's
/// place among `strokes`. `crossers` and `obstacles` (a box and the handles
/// of what it bounds) are in paper mm, the strokes in drawing units.
fn join_across_crossings(
    strokes: Vec<pid_pipes::PipeStroke>,
    links: Vec<pid_pipes::PipeStroke>,
    crossers: &[AxisRun],
    obstacles: &[(BBox, &[Handle])],
    upm: f64,
    rules: CrossingRules,
) -> Vec<pid_pipes::PipeStroke> {
    let CrossingRules {
        gap_mm,
        clear_mm,
        eps,
    } = rules;
    let pipes = strokes.len();
    let mut pieces = strokes;
    pieces.extend(links);
    let runs: Vec<Option<AxisRun>> = pieces
        .iter()
        .map(|piece| {
            AxisRun::of(
                (piece.start.0 / upm, piece.start.1 / upm),
                (piece.end.0 / upm, piece.end.1 / upm),
            )
        })
        .collect();
    // The pieces line by line: one axis then the other, and across it.
    let mut order: Vec<(usize, AxisRun)> = runs
        .iter()
        .enumerate()
        .filter_map(|(piece, run)| run.map(|run| (piece, run)))
        .collect();
    order.sort_by(|(_, a), (_, b)| {
        (a.axis == Axis::Vertical)
            .cmp(&(b.axis == Axis::Vertical))
            .then(a.at.total_cmp(&b.at))
            .then(a.lo.total_cmp(&b.lo))
    });

    // The gaps a crossing stroke passes through: (piece before, piece after).
    let mut gaps: Vec<(usize, usize)> = Vec::new();
    for (k, &(i, a)) in order.iter().enumerate() {
        // The pieces on this one's line sit next to it in `order`.
        let on_line = |b: &AxisRun| b.axis == a.axis && (b.at - a.at).abs() <= eps;
        let first = order[..k]
            .iter()
            .rposition(|(_, b)| !on_line(b))
            .map_or(0, |p| p + 1);
        let last = order[k + 1..]
            .iter()
            .position(|(_, b)| !on_line(b))
            .map_or(order.len(), |p| k + 1 + p);
        let line = &order[first..last];
        for &(j, b) in line {
            let gap = b.lo - a.hi;
            if j == i || gap <= 0.0 || gap > gap_mm {
                continue;
            }
            let at = (a.at + b.at) / 2.0;
            let stepped_over = crossers.iter().any(|c| {
                c.axis != a.axis
                    && c.at > a.hi + clear_mm
                    && c.at < b.lo - clear_mm
                    && c.lo < at - clear_mm
                    && c.hi > at + clear_mm
            });
            let filled = line
                .iter()
                .any(|&(m, c)| m != i && m != j && c.lo < b.lo && c.hi > a.hi);
            if !stepped_over || filled {
                continue;
            }
            // The gap as a box: its length along the line, a hair across.
            let reach = match a.axis {
                Axis::Horizontal => (a.hi - eps, at - eps, b.lo + eps, at + eps),
                Axis::Vertical => (at - eps, a.hi - eps, at + eps, b.lo + eps),
            };
            let own = |handle: &Handle| {
                pieces[i].handles.contains(handle) || pieces[j].handles.contains(handle)
            };
            let occupied = obstacles.iter().any(|(bbox, handles)| {
                bbox.0 <= reach.2
                    && bbox.2 >= reach.0
                    && bbox.1 <= reach.3
                    && bbox.3 >= reach.1
                    && !handles.iter().any(own)
            });
            if !occupied {
                gaps.push((i, j));
            }
        }
    }

    // A link stays only in the middle of a chain. Taking one out can leave
    // the next one at an end, so round and round until none goes.
    let mut live = vec![true; gaps.len()];
    loop {
        let mut before = vec![false; pieces.len()];
        let mut after = vec![false; pieces.len()];
        for (&(a, b), _) in gaps.iter().zip(&live).filter(|(_, live)| **live) {
            after[a] = true;
            before[b] = true;
        }
        let at_an_end = |piece: usize| piece >= pipes && !(before[piece] && after[piece]);
        let mut changed = false;
        for (&(a, b), live) in gaps.iter().zip(live.iter_mut()) {
            if *live && (at_an_end(a) || at_an_end(b)) {
                *live = false;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    // Chains, each under its lowest piece: a stroke, since every chain ends
    // in strokes and the links come after them.
    let mut chain: Vec<usize> = (0..pieces.len()).collect();
    fn head(chain: &mut [usize], mut piece: usize) -> usize {
        while chain[piece] != piece {
            chain[piece] = chain[chain[piece]];
            piece = chain[piece];
        }
        piece
    }
    for (&(a, b), _) in gaps.iter().zip(&live).filter(|(_, live)| **live) {
        let (a, b) = (head(&mut chain, a), head(&mut chain, b));
        chain[a.max(b)] = a.min(b);
    }
    let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for piece in 0..pieces.len() {
        let first = head(&mut chain, piece);
        if first != piece {
            members
                .entry(first)
                .or_insert_with(|| vec![first])
                .push(piece);
        }
    }

    let along = |point: Point, axis: Axis| match axis {
        Axis::Horizontal => point.0,
        Axis::Vertical => point.1,
    };
    let mut out = Vec::with_capacity(pipes);
    for piece in 0..pipes {
        if head(&mut chain, piece) != piece {
            continue;
        }
        let Some(joined) = members.get(&piece) else {
            out.push(pieces[piece].clone());
            continue;
        };
        let mut joined: Vec<(usize, AxisRun)> = joined
            .iter()
            .filter_map(|&member| runs[member].map(|run| (member, run)))
            .collect();
        joined.sort_by(|(_, a), (_, b)| a.lo.total_cmp(&b.lo));
        let (Some(&(first, AxisRun { axis, .. })), Some(&(last, _))) = (
            joined.first(),
            joined.iter().max_by(|(_, a), (_, b)| a.hi.total_cmp(&b.hi)),
        ) else {
            out.push(pieces[piece].clone());
            continue;
        };
        let ends = |member: usize| {
            let stroke = &pieces[member];
            if along(stroke.start, axis) <= along(stroke.end, axis) {
                (stroke.start, stroke.end)
            } else {
                (stroke.end, stroke.start)
            }
        };
        let mut handles: Vec<Handle> = Vec::new();
        for (member, _) in &joined {
            for handle in &pieces[*member].handles {
                if !handles.contains(handle) {
                    handles.push(*handle);
                }
            }
        }
        out.push(pid_pipes::PipeStroke {
            handles,
            start: ends(first).0,
            end: ends(last).1,
        });
    }
    out
}

/// A tag's claim on a component: `(tag rule, text, mm)`.
type Claim = (usize, usize, f64);

struct RecoveredSymbol {
    component: Component,
    handles: Vec<Handle>,
    claim: Option<Claim>,
    ports: Vec<Point>,
}

/// The candidate components of the second pass, each with the entities its
/// strokes came from and the claim a tag no first-pass component took makes
/// on it, or none. A candidate nobody claims is the caller's to name by the
/// dictionary.
///
/// A symbol drawn in pipe-length strokes -- the flame arrester's frame of
/// 2.7 and 3.2 mm lines, the flow indicator's 3.7 x 4.9 mm body -- loses all
/// of them to `pipe_stub_mm` and leaves nothing for its tag to claim. Here
/// the strokes not yet part of a symbol are clustered again together with
/// those pipe-length runs (`Loose::pipe_prims`) that are *framed*: held at
/// two or more points by other strokes of this pool, not counting a run
/// along the same line. A frame's side has the two neighbouring sides on
/// it, a T's bar has its stem and a side; a pipe leading off the symbol is
/// held at one end, by the symbol, and the pipe between two valves is held
/// by the valves, which are symbols already and so not in the pool. The
/// pipe is then taken out of each component as in the first pass, and a
/// component of at least three strokes, `recover_min_runs` of them such
/// runs, is a candidate. Tags pair with candidates as in the first pass:
/// most pairs, then shortest -- a candidate the dictionary names as another
/// class left out of that -- then nearest free for the rest.
fn recovered_symbols(
    loose: &Loose,
    in_symbol: &[bool],
    rules: &Rules,
    shape_rules: &ShapeRules,
    namers: &[Namer<'_>],
    taken: &mut [bool],
) -> Vec<RecoveredSymbol> {
    let eps = shape_rules.touch_mm;
    let free: Vec<usize> = (0..loose.prims.len()).filter(|&i| !in_symbol[i]).collect();
    if loose.pipe_prims.is_empty() {
        return Vec::new();
    }
    // The pool: the free strokes first, then every pipe-length run.
    let mut pool: Vec<Prim> = free.iter().map(|&i| loose.prims[i].clone()).collect();
    pool.extend(loose.pipe_prims.iter().cloned());
    let n_free = free.len();
    let collinear = |a: &Prim, b: &Prim| match (a.axis_run(), b.axis_run()) {
        (Some(ra), Some(rb)) => ra.axis == rb.axis && (ra.at - rb.at).abs() <= eps,
        _ => false,
    };
    let framed: Vec<bool> = (0..pool.len())
        .map(|i| {
            if i < n_free {
                return true;
            }
            let (run, bi) = (&pool[i], pool[i].bbox);
            let held = pool
                .iter()
                .enumerate()
                .filter(|&(j, other)| {
                    let bj = other.bbox;
                    j != i
                        && !(bi.0 > bj.2 + eps
                            || bj.0 > bi.2 + eps
                            || bi.1 > bj.3 + eps
                            || bj.1 > bi.3 + eps)
                        && !collinear(run, other)
                        && touches(run, other, eps)
                })
                .count();
            held >= 2
        })
        .collect();
    // Renumber to the strokes of the pass: the free strokes (all of them, so
    // they keep the indices 0..n_free), then the framed runs.
    let mut prims: Vec<Prim> = Vec::new();
    let mut of_prim: HashMap<usize, usize> = HashMap::new(); // Loose::prims index -> pass index
    let mut of_pipe: HashMap<usize, usize> = HashMap::new(); // Loose::pipe_prims index -> pass index
    for (p, prim) in pool.into_iter().enumerate() {
        if !framed[p] {
            continue;
        }
        if p < n_free {
            of_prim.insert(free[p], prims.len());
        } else {
            of_pipe.insert(p - n_free, prims.len());
        }
        prims.push(prim);
    }
    if prims.len() == n_free {
        return Vec::new();
    }
    // The sheet's runs in this pass's numbering: a symbol's stroke is gone
    // (it can no more thread a component here than in the first pass), a
    // pipe-length run is a stroke of the pass when framed and pipe when not.
    let runs: Vec<SheetRun> = loose
        .runs
        .iter()
        .filter_map(|r| {
            let prim = match (r.prim, r.pipe) {
                (Some(i), _) => Some(*of_prim.get(&i)?),
                (None, Some(p)) => of_pipe.get(&p).copied(),
                (None, None) => None,
            };
            Some(SheetRun {
                run: r.run,
                prim,
                pipe: None,
                ends: r.ends,
                handle: r.handle,
                pipe_source: r.pipe_source,
            })
        })
        .collect();
    let min_strokes = shape_rules.split_min_strokes;
    let mut trimmed_stubs = Vec::new();
    let mut comps: Vec<Component> = Vec::new();
    for group in components(&prims, eps) {
        let group = if min_strokes > 0 {
            trim_pipe_stubs(&prims, group, &loose.circles, eps, &mut trimmed_stubs)
        } else {
            group
        };
        let runs = runs_for_group(&runs, &group, min_strokes);
        for part in split_at_bridges(&prims, &runs, group, min_strokes, eps) {
            let idxs = if min_strokes > 0 {
                trim_pipe_stubs(&prims, part, &loose.circles, eps, &mut trimmed_stubs)
            } else {
                part
            };
            let held_runs = idxs.iter().filter(|&&i| i >= n_free).count();
            if idxs.len() < 3 || held_runs < shape_rules.recover_min_runs {
                continue;
            }
            if let Some(comp) = Component::of(&prims, idxs, shape_rules) {
                comps.push(comp);
            }
        }
    }
    // Pair as the first pass does.
    let mut claims: Vec<(f64, usize, usize, usize)> = Vec::new(); // (mm, text, comp, rule)
    for (ri, rule) in rules.tag_classes.iter().enumerate() {
        let reach = rule.radius_mm.unwrap_or(rules.radius_mm);
        if reach <= 0.0 {
            continue;
        }
        for (k, namer) in namers.iter().enumerate() {
            if taken[k]
                || namer.bubble != (rule.written == TagWritten::Bubble)
                || !rules.accepts_tag(namer.value)
                || !shape_matches(&rule.shape, namer.value)
            {
                continue;
            }
            for (ci, c) in comps.iter().enumerate() {
                let (w, h) = c.size();
                if w < rule.min_side_mm || h < rule.min_side_mm {
                    continue;
                }
                let d = namer.distance_to(c);
                if d <= reach {
                    claims.push((d, k, ci, ri));
                }
            }
        }
    }
    add_extent_claims(&mut claims, &comps, namers, rules, shape_rules, taken);
    filter_valve_claims(&mut claims, &comps, namers, rules, shape_rules);
    claims.sort_by(|a, b| a.0.total_cmp(&b.0));
    let eligible: Vec<usize> = (0..claims.len())
        .filter(|&e| {
            let (_, _, ci, ri) = claims[e];
            !comps[ci]
                .named(shape_rules)
                .is_some_and(|named| !named.any_tag && named.class != rules.tag_classes[ri].class)
        })
        .collect();
    let pairs: Vec<(f64, usize, usize)> = eligible
        .iter()
        .map(|&e| (claims[e].0, claims[e].1, claims[e].2))
        .collect();
    let mut chosen: Vec<usize> = match_pairs(&pairs)
        .into_iter()
        .map(|p| eligible[p])
        .collect();
    let mut text_used = vec![false; namers.len()];
    let mut comp_used = vec![false; comps.len()];
    for &e in &chosen {
        text_used[claims[e].1] = true;
        comp_used[claims[e].2] = true;
    }
    for (e, &(_, k, ci, _)) in claims.iter().enumerate() {
        if namers[k].bubble || text_used[k] || comp_used[ci] {
            continue;
        }
        text_used[k] = true;
        comp_used[ci] = true;
        chosen.push(e);
    }
    let mut taken_comp: Vec<Option<Claim>> = vec![None; comps.len()];
    for e in chosen {
        let (d, k, ci, ri) = claims[e];
        taken[k] = true;
        taken_comp[ci] = Some((ri, k, d));
    }
    comps
        .into_iter()
        .zip(taken_comp)
        .map(|(comp, claim)| {
            let handles = comp.handles(&prims);
            let ports = component_ports(&comp, &prims, &trimmed_stubs, &runs, eps);
            RecoveredSymbol {
                component: comp,
                handles,
                claim,
                ports,
            }
        })
        .collect()
}

/// Recover a label starting outside the normal radius only when its
/// printed extent approaches one unclaimed, marked gate. Do not enlarge
/// the search for nearby unmarked valves, tables or a second label.
fn add_extent_claims(
    claims: &mut Vec<(f64, usize, usize, usize)>,
    comps: &[Component],
    namers: &[Namer<'_>],
    rules: &Rules,
    shapes: &ShapeRules,
    taken: &[bool],
) {
    if shapes.gate_body.is_none() {
        return;
    }
    let mut extra = Vec::new();
    for (ri, rule) in rules.tag_classes.iter().enumerate() {
        if rule.class != "gate" || rule.written != TagWritten::Lettering {
            continue;
        }
        let reach = rule.radius_mm.unwrap_or(rules.radius_mm);
        if reach <= 0. {
            continue;
        }
        for (k, namer) in namers.iter().enumerate() {
            let Some(mid) = namer.text_mid else { continue };
            if taken[k]
                || !rules.accepts_tag(namer.value)
                || !shape_matches(&rule.shape, namer.value)
                || !valve_tags::token(namer.value).is_some_and(|(kind, _)| kind == "gate")
                || claims
                    .iter()
                    .any(|&(_, t, c, _)| t == k && comps[c].body == Body::Gate)
            {
                continue;
            }
            for (ci, c) in comps.iter().enumerate() {
                if c.body != Body::Gate
                    || c.size().0.min(c.size().1) < rule.min_side_mm
                    || claims.iter().any(|&(_, _, b, _)| b == ci)
                {
                    continue;
                }
                let distance = namer.distance_to(c);
                let to_mid = (mid.0 - c.centre.0).hypot(mid.1 - c.centre.1);
                if distance > reach && to_mid <= reach && distance - to_mid > 0.5 {
                    extra.push((distance, k, ci, ri));
                }
            }
        }
    }
    let ids: Vec<_> = extra.iter().map(|&(_, k, c, _)| (k, c)).collect();
    let unique = valve_tags::forced(&ids);
    claims.extend(
        extra
            .into_iter()
            .filter(|&(_, k, c, _)| unique.contains(&(k, c))),
    );
}

/// Remove invalid edges *before* the optimal and fallback pairing passes.
/// Exact ties without a leader remain unclaimed, including their fallback edges.
fn filter_valve_claims(
    claims: &mut Vec<(f64, usize, usize, usize)>,
    comps: &[Component],
    namers: &[Namer<'_>],
    rules: &Rules,
    shapes: &ShapeRules,
) {
    let manual = |r: usize| {
        matches!(
            rules.tag_classes[r].class.as_str(),
            "gate" | "ball-valve" | "globe-valve"
        )
    };
    claims.retain(|&(_, k, c, r)| {
        if !manual(r) {
            return true;
        }
        let kind = rules.tag_classes[r].class.as_str();
        let named = comps[c]
            .named(shapes)
            .map(|n| (n.class.as_str(), n.any_tag));
        let value = namers[k].value;
        let prefix = value.bytes().take_while(u8::is_ascii_uppercase).count();
        // A local explicit tag pattern may name another project family.
        // Do not interpret a wildcard or an unknown suffix as approval.
        let custom = prefix > 0
            && valve_tags::family(&value[..prefix]).is_none()
            && rules.tag_classes[r].shape.starts_with(&value[..prefix])
            && !rules.tag_classes[r].shape.contains('*')
            && valve_tags::serial(&value[prefix..]);
        (custom || valve_tags::token(value).is_some_and(|(family, _)| family == kind))
            && valve_body::eligible(comps[c].body, named, kind)
    });
    // Where a sheet uses a plain bow tie for several purposes, a marked
    // gate is stronger evidence than a nearer flexible dictionary entry.
    // Otherwise the greedy class-presence pass can suppress the whole
    // neighbouring globe class before the one-to-one solver even runs.
    let marked: BTreeSet<_> = claims
        .iter()
        .filter_map(|&(_, k, c, r)| {
            (rules.tag_classes[r].class == "gate" && comps[c].body == Body::Gate).then_some(k)
        })
        .collect();
    claims.retain(|&(_, k, c, r)| {
        rules.tag_classes[r].class != "gate" || !marked.contains(&k) || comps[c].body == Body::Gate
    });
    let mut by_tag = BTreeMap::<usize, Vec<(f64, usize)>>::new();
    let mut by_body = BTreeMap::<usize, Vec<(f64, usize)>>::new();
    for &(d, k, c, r) in claims.iter() {
        if manual(r) && comps[c].body != Body::Other {
            by_tag.entry(k).or_default().push((d, c));
            by_body.entry(c).or_default().push((d, k));
        }
    }
    for v in by_tag.values_mut().chain(by_body.values_mut()) {
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    let ambiguous =
        |ds: &[(f64, usize)], other: &BTreeMap<usize, Vec<(f64, usize)>>, gate: bool| {
            if ds.len() < 2 {
                return false;
            }
            let gap = ds[1].0 - ds[0].0;
            // Do not decide a fork between two otherwise unclaimed marked
            // gates solely by proximity. In an offset row each label has a
            // second partner, so preserve the existing global row solver.
            gap < 1e-5
                || ((gate || gap < 0.4) && other[&ds[0].1].len() == 1 && other[&ds[1].1].len() == 1)
        };
    let disputed: BTreeSet<_> = by_tag
        .iter()
        .filter_map(|(&k, d)| ambiguous(d, &by_body, marked.contains(&k)).then_some(k))
        .collect();
    let contested: BTreeSet<_> = by_body
        .iter()
        .filter_map(|(&c, d)| {
            // Identical overprinted labels agree on the inscription of a
            // complete round body, but not its text owner. Keep the body
            // and both handles in the review and duplicate inventories.
            let first = &namers[d[0].1];
            let overprint = comps[c].body == Body::Ball
                && d.len() > 1
                && d.iter().all(|&(_, k)| {
                    namers[k].value == first.value
                        && namers[k].at == first.at
                        && namers[k].text_mid == first.text_mid
                });
            (!overprint && ambiguous(d, &by_tag, comps[c].body == Body::Gate)).then_some(c)
        })
        .collect();
    claims
        .retain(|&(_, k, c, r)| !manual(r) || (!disputed.contains(&k) && !contested.contains(&c)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bowtie(x: f64, y: f64, turn: fn((f64, f64)) -> (f64, f64)) -> Vec<Prim> {
        // Two triangles tip to tip, 2.4 x 1.2 mm, placed with `turn`.
        let p = |dx: f64, dy: f64| {
            let (tx, ty) = turn((dx, dy));
            (x + tx, y + ty)
        };
        vec![
            Prim::new(PrimKind::Line, vec![p(-1.2, -0.6), p(-1.2, 0.6)], 0.0).unwrap(),
            Prim::new(PrimKind::Line, vec![p(-1.2, 0.6), p(1.2, -0.6)], 0.0).unwrap(),
            Prim::new(PrimKind::Line, vec![p(1.2, -0.6), p(1.2, 0.6)], 0.0).unwrap(),
            Prim::new(PrimKind::Line, vec![p(1.2, 0.6), p(-1.2, -0.6)], 0.0).unwrap(),
        ]
    }

    #[test]
    fn a_shape_has_the_same_id_however_it_is_turned_or_mirrored() {
        let upright = bowtie(10.0, 10.0, |(x, y)| (x, y));
        let quarter = bowtie(50.0, 80.0, |(x, y)| (-y, x));
        let mirrored = bowtie(90.0, 20.0, |(x, y)| (-x, y));
        let other = bowtie(90.0, 20.0, |(x, y)| (x * 1.5, y));
        let id = |prims: &[Prim]| {
            let idxs: Vec<usize> = (0..prims.len()).collect();
            let mut bbox = None;
            for p in prims {
                grow(&mut bbox, p.bbox.0, p.bbox.1);
                grow(&mut bbox, p.bbox.2, p.bbox.3);
            }
            let b = bbox.unwrap();
            signature(prims, &idxs, ((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0), 0.1)
        };
        assert_eq!(id(&upright), id(&quarter));
        assert_eq!(id(&upright), id(&mirrored));
        assert_ne!(id(&upright), id(&other), "a wider valve is another shape");
    }

    /// One symbol drawn at two sizes has two ids and one family, however it
    /// is turned; a symbol of other proportions is another family. The
    /// dictionary takes either key, and the id outranks the family.
    #[test]
    fn a_family_is_a_shape_whatever_its_size() {
        let rules = ShapeRules::default();
        let of = |prims: Vec<Prim>| {
            let idxs: Vec<usize> = (0..prims.len()).collect();
            Component::of(&prims, idxs, &rules).expect("a symbol-sized box")
        };
        let small = of(bowtie(10.0, 10.0, |(x, y)| (x, y)));
        let large = of(bowtie(50.0, 80.0, |(x, y)| (x * 1.75, y * 1.75)));
        let turned = of(bowtie(90.0, 20.0, |(x, y)| (-y * 1.3, x * 1.3)));
        let wider = of(bowtie(90.0, 50.0, |(x, y)| (x * 1.5, y)));
        assert_ne!(small.id, large.id, "the sizes differ, so do the ids");
        assert_eq!(small.family, large.family);
        assert_eq!(small.family, turned.family);
        assert_ne!(
            small.family, wider.family,
            "a wider valve is another family"
        );
        assert!(small.family.starts_with('~') && small.family != small.id);

        let rule = |class: &str| -> BlockRule {
            serde_json::from_str(&format!(
                r#"{{"class": "{class}", "label": "-", "color": [0, 0, 0]}}"#
            ))
            .unwrap()
        };
        let class = |c: &Component, rules: &ShapeRules| c.named(rules).map(|r| r.class.clone());
        let mut named = ShapeRules::default();
        assert_eq!(class(&large, &named), None);
        named.dictionary.insert(small.family.clone(), rule("gate"));
        assert_eq!(class(&large, &named).as_deref(), Some("gate"));
        assert_eq!(class(&turned, &named).as_deref(), Some("gate"));
        assert_eq!(class(&wider, &named), None);
        named
            .dictionary
            .insert(large.id.clone(), rule("globe-valve"));
        assert_eq!(class(&large, &named).as_deref(), Some("globe-valve"));
        assert_eq!(class(&small, &named).as_deref(), Some("gate"));
        assert!(
            !rule("gate").any_tag,
            "a named shape takes tags of its own class only"
        );
    }

    #[test]
    fn a_stroke_a_hair_off_square_is_still_an_axis_run() {
        let run = AxisRun::of((275.47, 241.07), (277.35, 241.03)).expect("0.04 mm off over 1.9 mm");
        assert_eq!(run.axis, Axis::Horizontal);
        assert!((run.len() - 1.88).abs() < 1e-9);
        assert!((run.at - 241.05).abs() < 1e-9);
        assert!(
            AxisRun::of((0.0, 0.0), (1.0, 0.3)).is_none(),
            "a slope is not a run"
        );
        assert!(
            AxisRun::of((1.0, 1.0), (1.0, 1.0)).is_none(),
            "nor is a point"
        );
        let v = AxisRun::of((5.0, 9.0), (5.02, 1.0)).unwrap();
        assert_eq!(v.axis, Axis::Vertical);
        assert!((v.at - 5.01).abs() < 1e-9 && v.lo == 1.0 && v.hi == 9.0);
        // Through a box's body, not along its edge.
        assert!(v.through((4.0, 0.0, 6.0, 10.0), 0.05));
        assert!(!v.through((5.0, 0.0, 6.0, 10.0), 0.05));
    }

    #[test]
    fn touching_strokes_form_one_component_and_a_gap_breaks_it() {
        let mut prims = bowtie(0.0, 0.0, |(x, y)| (x, y));
        prims.extend(bowtie(20.0, 0.0, |(x, y)| (x, y)));
        // A leader that ends on the first valve's right edge joins it.
        prims.push(Prim::new(PrimKind::Line, vec![(1.2, 0.0), (1.2, 4.0)], 0.0).unwrap());
        let groups = components(&prims, 0.05);
        let mut sizes: Vec<usize> = groups.iter().map(Vec::len).collect();
        sizes.sort_unstable();
        assert_eq!(sizes, [4, 5]);
    }

    #[test]
    fn hash_colours_are_bright() {
        for h in [0u64, 1, 12345, u64::MAX, 0xdead_beef] {
            let [r, g, b] = hash_color(h);
            assert!(r.max(g).max(b) >= 200, "{h}: {r} {g} {b}");
        }
        assert_ne!(hash_color(1), hash_color(100));
    }
}
