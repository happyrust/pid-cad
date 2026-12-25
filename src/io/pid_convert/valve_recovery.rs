//! Fallback for an explicitly tagged valve drawn as a break in the line.
//! An unadorned drafting gap or a nearby label alone is never sufficient.
use super::recognize::ConvertedSymbol;
use super::{valve_notes, LegendClassMap};
use document::{Document, EntityType};
use std::collections::BTreeSet;

type Pt = (f64, f64);
#[derive(Clone, Copy)]
struct Span {
    axis: usize,
    lo: f64,
    hi: f64,
    cross: f64,
    low_cross: f64,
    high_cross: f64,
    handle: u64,
}
impl Span {
    fn new(h: u64, a: Pt, b: Pt) -> Option<Self> {
        let axis = usize::from((b.1 - a.1).abs() > (b.0 - a.0).abs());
        let (x, y) = project(a, axis);
        let (z, w) = project(b, axis);
        // A long hand-drafted pipe can be off-axis by a small fraction
        // of a degree. Only admit almost axial segments and use each
        // measured endpoint at the break instead of the centre line.
        ((y - w).abs() <= (1e-5_f64).max((x - z).abs() * 0.003) && (x - z).abs() > 1e-6).then_some(
            Self {
                axis,
                lo: x.min(z),
                hi: x.max(z),
                cross: (y + w) / 2.,
                low_cross: if x < z { y } else { w },
                high_cross: if x < z { w } else { y },
                handle: h,
            },
        )
    }
}

fn project(p: Pt, axis: usize) -> Pt {
    if axis == 0 {
        p
    } else {
        (p.1, p.0)
    }
}

struct Mark {
    h: u64,
    pos: Pt,
    size: f64,
    raw: String,
    tag: String,
}
struct Body {
    at: Pt,
    axis: usize,
    len: f64,
    mark: usize,
    diameter: Option<String>,
    cost: f64,
    source: Vec<u64>,
}
fn diameter(s: &str) -> Option<String> {
    let mut words = s.split_whitespace();
    let v = words.next()?.replace('″', "\"");
    if !(v.ends_with('"') || v.starts_with("DN"))
        || !words.all(|v| matches!(v, "LO" | "LC" | "NO" | "NC"))
    {
        return None;
    }
    crate::io::pid_publish::format_nominal_diameter_attr(&v)
}

pub(super) fn recover(
    doc: &Document,
    map: &LegendClassMap,
    symbols: &mut Vec<ConvertedSymbol>,
    thresholds: super::ConfidenceThresholds,
) {
    let mut claimed = BTreeSet::new();
    // A named INSERT can already have a placeholder for an unknown
    // block. Only real symbol owners can reserve it. Remove that exact
    // placeholder after a successful match, never an unrelated INSERT.
    let mut placeholders = BTreeSet::new();
    for s in symbols.iter() {
        if !s.known && s.tag.is_none() && s.tag_handles.is_empty() {
            if let Some(h) = s.entity_handle {
                if matches!(
                    doc.get_entity(document::Handle::new(h)),
                    Some(EntityType::Insert(_))
                ) && s.member_handles.iter().all(|v| *v == h)
                {
                    placeholders.insert(h);
                    continue;
                }
            }
        }
        claimed.extend(
            s.member_handles
                .iter()
                .chain(&s.tag_handles)
                .copied()
                .chain(s.entity_handle),
        );
    }
    let mut marks = Vec::new();
    let mut spans = Vec::new();
    let mut sizes = Vec::new();
    let mut circles = Vec::new();
    let mut inserts = Vec::new();
    for e in doc.model_space_entities() {
        let common = e.common();
        let h = common.handle.value();
        if crate::io::pid_legend::valve_tags::annotation_layer(&common.layer)
            || common.invisible
            || common.layer.eq_ignore_ascii_case("defpoints")
            || doc
                .layers
                .get(&common.layer)
                .is_some_and(|l| !l.is_visible() || !l.is_plottable)
        {
            continue;
        }
        match e {
            EntityType::Text(t) => {
                let p = t
                    .alignment_point
                    .filter(|p| p.x.abs() + p.y.abs() > 1e-8)
                    .unwrap_or(t.insertion_point);
                let pos = (p.x, p.y);
                let r = t.height.abs();
                if !r.is_finite() || r <= 1e-6 {
                    continue;
                }
                let raw = t.value.trim();
                if let Some(label) = valve_notes::parse(raw) {
                    marks.push(Mark {
                        h,
                        pos,
                        size: r,
                        raw: raw.into(),
                        tag: label.token.to_ascii_uppercase(),
                    });
                } else if let Some(dia) = diameter(raw) {
                    sizes.push((pos, dia));
                }
            }
            EntityType::Circle(c) => circles.push(((c.center.x, c.center.y), c.radius.abs(), h)),
            EntityType::Insert(i) => {
                let v = i.block_name.as_str();
                if v.contains("球阀") || v.contains("截止阀") || v.contains("节流截止") {
                    inserts.push(((i.insert_point.x, i.insert_point.y), h, v.contains("球阀")));
                }
            }
            EntityType::Line(l) => {
                if let Some(s) = Span::new(h, (l.start.x, l.start.y), (l.end.x, l.end.y)) {
                    spans.push(s)
                }
            }
            EntityType::LwPolyline(l) if !l.is_closed => {
                for vs in l.vertices.windows(2) {
                    if vs[0].bulge.abs() > 1e-8 {
                        continue;
                    }
                    let (a, b) = (vs[0].location, vs[1].location);
                    if let Some(s) = Span::new(h, (a.x, a.y), (b.x, b.y)) {
                        spans.push(s)
                    }
                }
            }
            _ => {}
        }
    }
    if marks.is_empty() {
        return;
    }
    pair_bodies(&marks, symbols, &mut claimed, thresholds);
    let mut proposals = Vec::new();
    for (mi, mark) in marks.iter().enumerate() {
        if claimed.contains(&mark.h) {
            continue;
        }
        let ht = mark.size;
        let ball = mark.tag.starts_with("BV") || mark.tag.starts_with("FBV");
        let near: Vec<_> = spans
            .iter()
            .filter(|q| {
                let (u, v) = project(mark.pos, q.axis);
                (v - q.cross).abs() < 7. * ht && q.lo < u + 8. * ht && q.hi > u - 8. * ht
            })
            .collect();
        for &a in &near {
            if a.hi - a.lo < ht * 0.32 {
                continue;
            }
            for &b in &near {
                if a.axis != b.axis
                    || a.handle == b.handle
                    || (a.high_cross - b.low_cross).abs() > ht * 0.055
                    || b.hi - b.lo < ht * 0.32
                {
                    continue;
                }
                let len = b.lo - a.hi;
                if !(0.98..=3.55).contains(&(len / ht)) {
                    continue;
                }
                let u = (b.lo + a.hi) / 2.;
                let v = (a.high_cross + b.low_cross) / 2.;
                let at = project((u, v), a.axis);
                let delta = |p: Pt| {
                    let (x, y) = project(p, a.axis);
                    ((x - u).abs() / ht, (y - v).abs() / ht)
                };
                let (along, offset) = delta(mark.pos);
                if along > 2.05 || !(0.28..=6.65).contains(&offset) {
                    continue;
                }
                // Do not fill a gap containing a crossing or another run.
                if near.iter().any(|s| {
                    if s.axis == a.axis {
                        (s.cross - v).abs() < 0.09 * ht
                            && s.lo < u + len * 0.35
                            && s.hi > u - len * 0.35
                    } else {
                        (s.cross - u).abs() < len * 0.39 && s.lo <= v && s.hi >= v
                    }
                }) {
                    continue;
                }
                if symbols.iter().any(|s| {
                    let (x, y) = delta(s.at);
                    s.known && x * ht < len * 0.44 && y < 0.43
                }) {
                    continue;
                }
                let faces: Vec<_> = near
                    .iter()
                    .copied()
                    .filter(|g| {
                        g.axis != a.axis
                            && (g.cross - u).abs() <= len * 0.56
                            && (g.cross - u).abs() >= len * 0.29
                            && ((g.hi + g.lo) / 2. - v).abs() < 0.11 * ht
                            && (0.25..=0.68).contains(&((g.hi - g.lo) / len))
                    })
                    .collect();
                let both = faces.iter().any(|f| f.cross > u) && faces.iter().any(|f| f.cross < u);
                let circle = circles.iter().find(|(p, r, _)| {
                    let (x, y) = delta(*p);
                    x.hypot(y) * ht < len * 0.12 && (0.1..0.3).contains(&(r / len))
                });
                let mut diameter_votes = BTreeSet::new();
                for (p, n) in &sizes {
                    let (x, y) = delta(*p);
                    if x < 1.36 && y < 4.05 {
                        diameter_votes.insert(n.clone());
                    }
                }
                // A vertical break can have its size below the tag, outside
                // the ends of the break. Accept only a single visible callout,
                // in the same small label column and at a standard body width.
                if diameter_votes.is_empty()
                    && a.axis == 1
                    && ball
                    && !both
                    && circle.is_none()
                    && (2.60..=2.87).contains(&(len / ht))
                    && along < 1.1
                    && offset < 4.1
                {
                    let mut offset_sizes = sizes.iter().filter(|(p, _)| {
                        let (x, y) = delta(*p);
                        (1.36..=2.4).contains(&x)
                            && y < 4.05
                            && (p.1 - mark.pos.1).abs() < 2.2 * ht
                            && (p.0 - mark.pos.0).abs() < 2.1 * ht
                    });
                    if let Some((_, size)) = offset_sizes.next() {
                        if offset_sizes.next().is_none() {
                            diameter_votes.insert(size.clone());
                        }
                    }
                }
                let diameter =
                    (diameter_votes.len() == 1).then(|| diameter_votes.pop_first().unwrap());
                let mut here = inserts.iter().filter(|(p, _, _)| {
                    let (x, y) = delta(*p);
                    x < 0.4 && y < 0.55
                });
                let insert = here.next();
                if here.next().is_some()
                    || insert.is_some_and(|(_, _, kind)| *kind != ball)
                    || (insert.is_none() && along > 1.68)
                {
                    continue;
                }
                let mut source = Vec::new();
                if let Some((_, h, _)) = insert {
                    source.push(*h);
                } else if both && (ball == circle.is_some()) {
                    if let Some((_, _, h)) = circle {
                        source.push(*h);
                    }
                    source.extend(faces.iter().map(|v| v.handle));
                    source.sort_unstable();
                    source.dedup();
                } else if !both
                    && circle.is_none()
                    && ball
                    && diameter.is_some()
                    && (2.35..=3.15).contains(&(len / ht))
                    && along < 1.25
                    && offset < 4.5
                {
                    // A blank break with a size callout is a provisional placement.
                    // It owns only the inscription, never either pipe stroke.
                    source.push(mark.h);
                } else {
                    continue;
                }
                if source.iter().any(|h| claimed.contains(h)) {
                    continue;
                }
                let cost = along * 2.0 + offset * 0.35 + if source == [mark.h] { 0.65 } else { 0. };
                proposals.push(Body {
                    at,
                    axis: a.axis,
                    len,
                    mark: mi,
                    diameter,
                    cost,
                    source,
                });
            }
        }
    }
    proposals.sort_by(|a, b| a.cost.total_cmp(&b.cost).then(a.mark.cmp(&b.mark)));
    let mut seen = BTreeSet::new();
    for p in &proposals {
        let mark = &marks[p.mark];
        if seen.contains(&p.mark)
            || claimed.contains(&mark.h)
            || p.source.iter().any(|h| claimed.contains(h))
        {
            continue;
        }
        let close = |at: Pt| (at.0 - p.at.0).hypot(at.1 - p.at.1) < 0.27 * p.len;
        let ambiguous = proposals.iter().any(|q| {
            let local = close(q.at);
            ((p.mark == q.mark && !local) || (p.mark != q.mark && local)) && q.cost <= p.cost + 0.15
        });
        if ambiguous || symbols.iter().any(|q| q.known && close(q.at)) {
            continue;
        }
        let kind = if mark.tag.starts_with("GLV") || mark.tag.starts_with("ATV") {
            "globe-valve"
        } else {
            "ball-valve"
        };
        let Some(mapping) = map.resolve_legacy_class(kind) else {
            continue;
        };
        if mapping.class != "PIDPipingComponent" || map.is_legacy_ignored(kind) {
            continue;
        }
        let w = p.len * 0.5;
        let (dx, dy) = project((w, w * 0.45), p.axis);
        let (x, y) = p.at;
        let raw_text = p.source == [mark.h];
        let mut s = ConvertedSymbol {
            sppid_class: mapping.class.clone(),
            variant_id: Some(mapping.variant_id.clone()),
            symbol_path: mapping.symbol_path.clone(),
            source_block: if raw_text {
                "shape labelled pipe gap".into()
            } else {
                "shape recovered valve".into()
            },
            layer: kind.into(),
            at: p.at,
            bbox: (x - dx, y - dy, x + dx, y + dy),
            ports: vec![(x - dx, y), (x + dx, y), (x, y - dy), (x, y + dy), p.at],
            tag: Some(mark.tag.clone()),
            description: None,
            to_from_text: None,
            lines: Vec::new(),
            nominal_diameter: p.diameter.clone(),
            entity_handle: Some(p.source[0]),
            member_handles: p.source.clone(),
            tag_handles: vec![mark.h],
            confidence: 0.72,
            tier: thresholds.classify(0.72),
            known: true,
        };
        if raw_text {
            s.ports.clear();
        } else if kind == "ball-valve" && p.source.len() >= 3 {
            if let Some(arms) =
                crate::io::pid_legend::recovered_arms(doc, &s.member_handles, &claimed)
            {
                claimed.extend(arms.iter().copied());
                s.member_handles.extend(arms);
            }
        }
        valve_notes::apply(&mut s, &mark.raw);
        claimed.extend(p.source.iter().copied());
        claimed.insert(mark.h);
        seen.insert(p.mark);
        if placeholders.contains(&p.source[0]) {
            if let Some(slot) = symbols
                .iter_mut()
                .find(|item| !item.known && item.entity_handle == s.entity_handle)
            {
                *slot = s;
                continue;
            }
        }
        symbols.push(s);
    }
}

// Pair an unused inscription with a geometrically verified, unlabelled body.
// Distance normal to the pipe may be larger when a suffix is present. The
// along-axis tolerance remains narrow even for long notes. Neither an occupied
// body nor a label with competing aligned candidates can be reassigned.
fn pair_bodies(
    marks: &[Mark],
    symbols: &mut [ConvertedSymbol],
    claimed: &mut BTreeSet<u64>,
    thresholds: super::ConfidenceThresholds,
) {
    let mut candidates = Vec::new();
    for (i, mark) in marks.iter().enumerate() {
        if claimed.contains(&mark.h) {
            continue;
        }
        let kind = if mark.tag.starts_with("BV") || mark.tag.starts_with("FBV") {
            "ball-valve"
        } else {
            "globe-valve"
        };
        for (j, sym) in symbols.iter().enumerate() {
            if !sym.known
                || sym.sppid_class != "PIDPipingComponent"
                || sym.layer != kind
                || !sym.source_block.starts_with("shape ")
                || sym.member_handles.len() < 4
                || sym.tag.is_some()
                || !sym.tag_handles.is_empty()
            {
                continue;
            }
            let (x0, y0, x1, y1) = sym.bbox;
            let (w, h) = (x1 - x0, y1 - y0);
            let axis = usize::from(h > w);
            let (x, y) = project((mark.pos.0 - sym.at.0, mark.pos.1 - sym.at.1), axis);
            let along = x.abs() / mark.size;
            let offset = y.abs() / mark.size;
            if !(0.8..=4.5).contains(&(w.max(h) / mark.size))
                || w.min(h) <= 0.
                || w.max(h) < 1.25 * w.min(h)
                || along > 1.1
                || !(0.5..=7.0).contains(&offset)
            {
                continue;
            }
            candidates.push((i, j));
        }
    }
    for &(i, j) in &candidates {
        if candidates
            .iter()
            .any(|&(a, b)| (a == i && b != j) || (a != i && b == j))
        {
            continue;
        }
        let mark = &marks[i];
        let sym = &mut symbols[j];
        sym.tag = Some(mark.tag.clone());
        sym.tag_handles = vec![mark.h];
        sym.source_block = "shape paired valve".into();
        sym.confidence = 0.82;
        sym.tier = thresholds.classify(sym.confidence);
        valve_notes::apply(sym, &mark.raw);
        claimed.insert(mark.h);
    }
}

/// Extending the geometric envelope must not make an unrelated size
/// inscription eligible. A ring completed after the loose-stroke pass
/// still has the circle's original box here. Do not move its anchor.
pub(super) fn expand_ring_bounds(doc: &Document, sym: &mut ConvertedSymbol) {
    if sym.layer != "ball-valve"
        || sym.member_handles.len() != 7
        || !sym.source_block.starts_with("shape ")
    {
        return;
    }
    let Some(EntityType::Circle(c)) = sym
        .entity_handle
        .and_then(|h| doc.get_entity(document::Handle::new(h)))
    else {
        return;
    };
    let (x, y) = sym.at;
    let (a, b, u, v) = sym.bbox;
    if (u - a).max(v - b) > 2.01 * c.radius {
        return;
    }
    for &id in &sym.member_handles {
        if let Some((a, b)) = doc
            .get_entity(document::Handle::new(id))
            .and_then(crate::io::pid_legend::straight_stroke)
        {
            for (x, y) in [a, b] {
                sym.bbox.0 = sym.bbox.0.min(x);
                sym.bbox.1 = sym.bbox.1.min(y);
                sym.bbox.2 = sym.bbox.2.max(x);
                sym.bbox.3 = sym.bbox.3.max(y);
            }
        }
    }
    let (a, b, u, v) = sym.bbox;
    sym.ports = vec![(a, y), (u, y), (x, b), (x, v), sym.at];
}
