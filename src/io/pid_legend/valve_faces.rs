//! Complete a labelled valve only with strokes that close its own body.
//! Never reassign a run another symbol owns. Work in paper millimetres,
//! before the remaining free runs are offered to the pipe pass.
use super::{
    valve_body, Body, Document, Handle, HashSet, Loose, Point, Prim, PrimKind, Recognized, TagRule,
};
use std::collections::BTreeMap;

fn distance(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn visible(doc: &Document, h: Handle) -> Option<&str> {
    let e = doc.get_entity(h)?;
    let c = e.common();
    (!c.invisible
        && !super::valve_tags::annotation_layer(&c.layer)
        && !doc
            .layers
            .get(&c.layer)
            .is_some_and(|l| !l.is_visible() || !l.is_plottable))
    .then_some(c.layer.as_str())
}

/// A polyline is equivalent to one straight stroke only when the
/// entire entity can be consumed. Never take a chord out of a curve.
pub(crate) fn straight_stroke(entity: &document::EntityType) -> Option<(Point, Point)> {
    use document::EntityType;
    match entity {
        EntityType::Line(l) => Some(((l.start.x, l.start.y), (l.end.x, l.end.y))),
        EntityType::LwPolyline(l)
            if !l.is_closed
                && l.vertices.len() == 2
                && l.vertices.iter().all(|p| p.bulge.abs() < 1e-8) =>
        {
            let (a, b) = (l.vertices[0].location, l.vertices[1].location);
            Some(((a.x, a.y), (b.x, b.y)))
        }
        _ => None,
    }
}

fn single(p: &Prim) -> bool {
    matches!(p.kind, PrimKind::Line | PrimKind::Poly) && p.pts.len() == 2
}

fn matches_ends(p: &Prim, a: Point, b: Point, eps: f64) -> bool {
    if !single(p) {
        return false;
    }
    let (x, y) = (p.pts[0], p.pts[1]);
    (distance(x, a) <= eps && distance(y, b) <= eps)
        || (distance(y, a) <= eps && distance(x, b) <= eps)
}

fn globe(core: &[&Prim], runs: &[Prim]) -> Option<Vec<Handle>> {
    let [first, second] = core else { return None };
    if !single(first) || !single(second) {
        return None;
    }
    let (a, b) = (first.pts[0], first.pts[1]);
    let (mut c, mut d) = (second.pts[0], second.pts[1]);
    if distance(a, c) > distance(a, d) {
        std::mem::swap(&mut c, &mut d)
    }
    let eps = distance(a, b) * 0.025;
    let mut body = vec![(*first).clone(), (*second).clone()];
    let mut extra = Vec::new();
    for (u, v) in [(a, c), (b, d)] {
        let mut faces = runs.iter().filter(|p| matches_ends(p, u, v, eps));
        let p = faces.next()?;
        if faces.next().is_some() || p.handles.len() != 1 {
            return None;
        }
        extra.push(p.handles[0]);
        body.push(p.clone());
    }
    (extra[0] != extra[1] && valve_body::inspect(&body, &[0, 1, 2, 3]) == Body::Cross)
        .then_some(extra)
}

fn hub(p: &Prim) -> Option<(Point, f64)> {
    let (x, y, u, v) = p.bbox;
    match p.kind {
        PrimKind::Circle => Some((p.pts[0], p.r)),
        PrimKind::Ellipse if (u - x).min(v - y) > 1.8 * p.r => {
            Some((((x + u) * 0.5, (y + v) * 0.5), p.r))
        }
        _ => None,
    }
}

fn radial(mut a: Point, mut b: Point, o: Point, r: f64) -> Option<Point> {
    if distance(a, o) > distance(b, o) {
        std::mem::swap(&mut a, &mut b)
    }
    let inner = distance(a, o);
    let outer = distance(b, o);
    ((0.80..=1.23).contains(&(inner / r))
        && (1.65..=4.).contains(&(outer / r))
        && distance(a, b) < outer - inner + 0.09 * r)
        .then_some(b)
}

fn ball(core: &[&Prim], loose: &Loose) -> Option<Vec<Handle>> {
    let circle = *core.iter().find(|p| hub(p).is_some())?;
    let (o, r) = hub(circle)?;
    let mut tips = Vec::new();
    let mut extra = Vec::new();
    // The centre can be drawn a small distance from the four ends.
    // Follow each radius out to the exact endpoint of its own end face.
    for line in &loose.prims {
        if !single(line) {
            continue;
        }
        if let Some(tip) = radial(line.pts[0], line.pts[1], o, r) {
            if line.handles.len() != 1 {
                return None;
            }
            if !core.iter().any(|p| p.handles == line.handles) {
                extra.push(line.handles[0]);
            }
            tips.push(tip);
        }
    }
    if tips.len() != 4 || core.len() + extra.len() != 5 {
        return None;
    }
    let mut ends = Vec::new();
    let mut occupied = [false; 4];
    for face in loose.pipe_prims.iter().chain(&loose.prims) {
        if !single(face) {
            continue;
        }
        let p = face.pts[0];
        let q = face.pts[1];
        let w = distance(p, q);
        let m = ((p.0 + q.0) * 0.5, (p.1 + q.1) * 0.5);
        if !(1.6..=3.6).contains(&(distance(m, o) / r)) || !(1.45..=3.95).contains(&(w / r)) {
            continue;
        }
        let hit = |point| tips.iter().position(|&v| distance(point, v) < 0.1 * r);
        let (Some(i), Some(j)) = (hit(p), hit(q)) else {
            continue;
        };
        if i == j || occupied[i] || occupied[j] || face.handles.len() != 1 {
            return None;
        }
        occupied[i] = true;
        occupied[j] = true;
        ends.push((p, q));
        extra.push(face.handles[0]);
    }
    if !occupied.iter().all(|v| *v) {
        return None;
    }
    let [(a, b), (c, d)] = ends[..] else {
        return None;
    };
    opposed(a, b, c, d, o, r).then_some(extra)
}
fn opposed(a: Point, b: Point, c: Point, d: Point, o: Point, r: f64) -> bool {
    let mid = |a: Point, b: Point| ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
    let (u, v) = (mid(a, b), mid(c, d));
    let width = distance(a, b);
    let span = distance(u, v);
    distance(mid(u, v), o) <= 0.18 * r
        && (width - distance(c, d)).abs() <= 0.1 * r
        && (0.30..=0.83).contains(&(width / span))
        && (distance(a, o) - distance(b, o)).abs() <= 0.35 * r
        && (distance(c, o) - distance(d, o)).abs() <= 0.35 * r
        && distance(mid(a, c), o).min(distance(mid(a, d), o)) <= 0.22 * r
}

pub(super) fn complete(
    doc: &Document,
    loose: &Loose,
    symbols: &mut [(Recognized, TagRule)],
    owned: &mut HashSet<Handle>,
) {
    let ink: BTreeMap<_, _> = loose
        .prims
        .iter()
        .flat_map(|p| p.handles.iter().map(move |h| (*h, p)))
        .collect();
    let mut proposals = Vec::new();
    let mut usage = BTreeMap::<Handle, usize>::new();
    for (i, (s, _)) in symbols.iter().enumerate() {
        let round = s.class == "ball-valve" && matches!(s.handles.len(), 1 | 5);
        if s.tag.is_none() || (!round && (s.class != "globe-valve" || s.handles.len() != 2)) {
            continue;
        }
        // A ring can be on a separate symbol layer. Both faces and all
        // four arms must belong to the same visible linework layer.
        let Some(layer) = s
            .handles
            .iter()
            .find(|h| ink.get(h).is_some_and(|p| single(p)))
            .or_else(|| s.handles.first())
            .and_then(|h| visible(doc, *h))
        else {
            continue;
        };
        if !s.handles.iter().all(|h| {
            visible(doc, *h).is_some_and(|l| {
                l == layer
                    || (round && s.handles.len() == 5 && ink.get(h).and_then(|p| hub(p)).is_some())
            })
        }) {
            continue;
        }
        let core: Vec<_> = s
            .handles
            .iter()
            .filter_map(|h| ink.get(h).copied())
            .collect();
        if core.len() != s.handles.len() {
            continue;
        }
        let result = if round {
            ball(&core, loose)
        } else {
            globe(&core, &loose.pipe_prims)
        };
        let Some(extra) = result else {
            continue;
        };
        if extra.iter().any(|h| {
            owned.contains(h)
                || visible(doc, *h) != Some(layer)
                || doc.get_entity(*h).and_then(straight_stroke).is_none()
        }) || s.handles.iter().any(|h| {
            ink.get(h).is_some_and(|p| p.kind == PrimKind::Poly)
                && doc.get_entity(*h).and_then(straight_stroke).is_none()
        }) {
            continue;
        }
        for &h in &extra {
            *usage.entry(h).or_default() += 1;
        }
        proposals.push((i, extra));
    }
    for (i, extra) in proposals {
        if extra.iter().all(|h| usage[h] == 1) {
            owned.extend(extra.iter().copied());
            let sym = &mut symbols[i].0;
            // The original component signature remains the local dictionary
            // key. Keep its matching window until the separate callout
            // pass has run. The conversion then derives the full outline.
            sym.handles.extend(extra);
        }
    }
}

fn supported_round(strokes: &[Prim]) -> bool {
    // Check for four distinct diagonal arms around a real central mark.
    // A polyline may carry an entire wing. Count its segments individually.
    let Some((o, r)) = strokes.iter().find_map(hub) else {
        return false;
    };
    let mut tips = Vec::new();
    for p in strokes {
        if !matches!(p.kind, PrimKind::Line | PrimKind::Poly) {
            continue;
        }
        for ends in p.pts.windows(2) {
            if let Some(tip) = radial(ends[0], ends[1], o, r) {
                if !tips.iter().any(|&prev| distance(tip, prev) < 0.1 * r) {
                    tips.push(tip);
                }
            }
        }
    }
    if tips.len() != 4 {
        return false;
    }
    // The four outer endpoints must also have two real sides.
    // A centre with four rays alone could be an instrument or a junction.
    let has_face = |u: Point, v: Point| {
        strokes.iter().any(|p| {
            matches!(p.kind, PrimKind::Line | PrimKind::Poly)
                && p.pts.windows(2).any(|edge| {
                    let (a, b) = (edge[0], edge[1]);
                    distance(u, a)
                        .max(distance(v, b))
                        .min(distance(u, b).max(distance(v, a)))
                        <= 0.1 * r
                })
        })
    };
    let [a, b, c, d] = tips[..] else { return false };
    [(a, b, c, d), (a, c, b, d), (a, d, b, c)]
        .into_iter()
        .any(|(a, b, c, d)| has_face(a, b) && has_face(c, d) && opposed(a, b, c, d, o, r))
}

// Read the original strokes again when applying a saved inventory. Old
// inventories may predate the review flag. Blocks and manual groups have
// their own evidence, separate from the exploded drawing rules.
pub(crate) fn loose_valve_hold(
    doc: &Document,
    kind: &str,
    name: &str,
    members: &[u64],
) -> Option<&'static str> {
    use document::EntityType;
    if kind == "ball-valve"
        && members.len() == 2
        && members
            .iter()
            .all(|h| matches!(doc.get_entity(Handle::new(*h)), Some(EntityType::Line(_))))
    {
        return Some("两条直线不能证明球阀，保留原始重号证据");
    }
    if name == "shape labelled pipe gap" {
        return Some("断口和尺寸推断，缺少独立阀体");
    }
    if !name.starts_with("shape ") || !matches!(kind, "globe-valve" | "ball-valve") {
        return None;
    }
    let mut strokes = Vec::new();
    for &id in members {
        let h = Handle::new(id);
        if visible(doc, h).is_none() {
            return Some("阀体图元不可见或失效，须复核原图");
        }
        let prim = match doc.get_entity(h) {
            Some(EntityType::Insert(_)) if members.len() == 1 => return None,
            Some(EntityType::Circle(c)) => {
                Prim::new(PrimKind::Circle, vec![(c.center.x, c.center.y)], c.radius)
            }
            Some(EntityType::Ellipse(e))
                if e.minor_axis_ratio >= 0.90
                    && (e.end_parameter - e.start_parameter).abs()
                        >= std::f64::consts::TAU - 1e-5 =>
            {
                Prim::new(
                    PrimKind::Circle,
                    vec![(e.center.x, e.center.y)],
                    e.major_axis.x.hypot(e.major_axis.y),
                )
            }
            Some(EntityType::Line(l)) => Prim::new(
                PrimKind::Line,
                vec![(l.start.x, l.start.y), (l.end.x, l.end.y)],
                0.,
            ),
            Some(EntityType::LwPolyline(p)) if p.vertices.iter().all(|v| v.bulge.abs() < 1e-8) => {
                let mut pts: Vec<Point> = p
                    .vertices
                    .iter()
                    .map(|v| (v.location.x, v.location.y))
                    .collect();
                if p.is_closed && pts.len() > 2 {
                    pts.push(pts[0]);
                }
                Prim::new(PrimKind::Poly, pts, 0.)
            }
            _ => None,
        };
        if let Some(p) = prim {
            strokes.push(p);
        }
    }
    if kind == "ball-valve" {
        return (!supported_round(&strokes))
            .then_some("球阀缺少中心圆、成对端面或完整斜线，保留原文字待核");
    }
    let all: Vec<_> = (0..strokes.len()).collect();
    (valve_body::inspect(&strokes, &all) != Body::Cross)
        .then_some("截止阀缺少闭合交叉体或带其他型式标记，请核对原图")
}

/// On a mixed sheet the gap pass may already own a ring and several
/// parallel bars. Complete it only if both end faces lead to two unique,
/// visible, unoccupied radial strokes. The surrounding pipe is never used.
pub(crate) fn recovered_arms(
    doc: &Document,
    members: &[u64],
    occupied: &std::collections::BTreeSet<u64>,
) -> Option<Vec<u64>> {
    use document::EntityType;
    let mut centres = members
        .iter()
        .filter_map(|id| match doc.get_entity(Handle::new(*id))? {
            EntityType::Circle(c) => Some(((c.center.x, c.center.y), c.radius)),
            _ => None,
        });
    let (o, r) = centres.next()?;
    if centres.next().is_some() || r <= 0. {
        return None;
    }
    let mut rows = Vec::new();
    for e in doc.model_space_entities() {
        let EntityType::Line(l) = e else { continue };
        let a = (l.start.x, l.start.y);
        let b = (l.end.x, l.end.y);
        if distance(a, o) > 4. * r || distance(b, o) > 4. * r {
            continue;
        }
        if let Some(tip) = radial(a, b, o, r) {
            rows.push((l.common.handle, tip));
        }
    }
    if rows.len() != 4 || rows.iter().any(|(h, _)| occupied.contains(&h.value())) {
        return None;
    }
    let layer = visible(doc, rows[0].0)?;
    if rows.iter().any(|(h, _)| visible(doc, *h) != Some(layer)) {
        return None;
    }
    let mut tips = Vec::new();
    let mut ends = Vec::new();
    for &id in members {
        let h = Handle::new(id);
        let EntityType::Line(l) = doc.get_entity(h)? else {
            continue;
        };
        if visible(doc, h) != Some(layer) {
            return None;
        }
        let a = (l.start.x, l.start.y);
        let b = (l.end.x, l.end.y);
        let matching = |p| rows.iter().position(|(_, q)| distance(p, *q) <= r * 0.1);
        if let (Some(i), Some(j)) = (matching(a), matching(b)) {
            if i == j || tips.contains(&i) || tips.contains(&j) {
                return None;
            }
            tips.extend([i, j]);
            ends.push((a, b));
        }
    }
    let [(a, b), (c, d)] = ends[..] else {
        return None;
    };
    if !opposed(a, b, c, d, o, r) {
        return None;
    }
    Some(rows.into_iter().map(|(h, _)| h.value()).collect())
}
