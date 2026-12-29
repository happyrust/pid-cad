//! A sub-threshold LINE needs more evidence than a proximity snap.
//! Keep the ordinary pass (including its two fallbacks) independent of this check.
use super::*;
use crate::io::pid_convert::export::nominally_equal;
use crate::io::pid_legend::valve_tags::annotation_layer;

fn visible(doc: &Document, h: Handle) -> bool {
    doc.get_entity(h).is_some_and(|entity| {
        let common = entity.common();
        !common.invisible
            && !annotation_layer(common.layer.trim())
            && doc
                .layers
                .get(&common.layer)
                .is_none_or(|l| l.is_visible() && l.is_plottable)
    })
}

fn valve_end(doc: &Document, symbols: &[PromotedSym], tip: Pt, far: Pt, snap: f64) -> Option<Slot> {
    let mut found = None;
    for sym in symbols {
        if sym.sppid_class != "PIDPipingComponent" || sym.ports.len() != 2 {
            continue;
        }
        for (port, &(x, y)) in sym.ports.iter().enumerate() {
            let gap = (x - tip.0).hypot(y - tip.1);
            if !gap.is_finite() || gap > snap {
                continue;
            }
            if let Some(faces) = sym.faces {
                if !faces.meets(port, tip, far, snap) {
                    continue;
                }
            } else {
                // For an INSERT only placed POINTs qualify. A stroke must
                // leave the port along the axis away from the other POINT.
                let Some(EntityType::Insert(insert)) = doc.get_entity(sym.handle) else {
                    continue;
                };
                let other = sym.ports[1 - port];
                let axis = (x - other.0, y - other.1);
                let out = (far.0 - tip.0, far.1 - tip.1);
                let along = axis.0 * out.0 + axis.1 * out.1;
                let cross = axis.0 * out.1 - axis.1 * out.0;
                if gap > 0.0001
                    || insert.insert_point.z.abs() > 1e-6
                    || !(along > 0. && cross.abs() <= along * 0.02)
                {
                    continue;
                }
            }
            let author = PidAuthor::load(doc, sym.handle)?;
            if author.type_code != "VALVE"
                || author.topology != ROLE_FITTING
                || !author.ports.split(',').eq(VALVE_PORT_NAMES)
                || !visible(doc, sym.handle)
                || found.replace((sym.handle, port)).is_some()
            {
                return None;
            }
        }
    }
    found
}

fn touches(a: Pt, b: Pt, c: Pt, d: Pt, eps: f64) -> bool {
    // Include coincident strokes, partial overlaps and a branch at a tip.
    let side = |p: Pt, q: Pt, r: Pt| (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0);
    (side(a, b, c) * side(a, b, d) < 0. && side(c, d, a) * side(c, d, b) < 0.)
        || point_to_seg_dist(a, c, d) <= eps
        || point_to_seg_dist(b, c, d) <= eps
        || point_to_seg_dist(c, a, b) <= eps
        || point_to_seg_dist(d, a, b) <= eps
}

fn isolated(
    doc: &Document,
    rec: &SheetRecognition,
    span: Span,
    on_pipe_layer: &impl Fn(&str) -> bool,
) -> bool {
    let (h, a, b) = span;
    let Some(EntityType::Line(line)) = doc.get_entity(h) else {
        return false;
    };
    if (line.start.x, line.start.y) != a
        || (line.end.x, line.end.y) != b
        || !(line.start.z.abs() <= 1e-6 && line.end.z.abs() <= 1e-6)
        || !visible(doc, h)
        || PidAuthor::load(doc, h).is_some_and(|auth| {
            auth.type_code != TYPE_PIPE_SEGMENT || auth.topology != ROLE_PIPE_SEGMENT
        })
        || rec
            .symbols
            .iter()
            .any(|s| s.entity_handle == Some(h.value()) || s.member_handles.contains(&h.value()))
    {
        return false;
    }
    let mut seen = false;
    for part in &rec.pipe_segments {
        if part.entity_handle == Some(h.value()) {
            if seen || part.start != a || part.end != b || !on_pipe_layer(&part.layer) {
                return false;
            }
            seen = true;
        } else if on_pipe_layer(&part.layer)
            && touches(a, b, part.start, part.end, 1e-6 * rec.units_per_mm)
        {
            return false;
        }
    }
    seen
}

// A number can reach a short link through either valve. Evaluate the
// two ordinary neighbours together, independently of valve handle order.
// Membership of a terminal span in a run is not a second source label.
fn host(
    candidate: (Span, [Slot; 2]),
    base: &Assignments,
    ordinary: &[Span],
    rec: &SheetRecognition,
    symbols: &[PromotedSym],
    doc: &Document,
    on_pipe_layer: &impl Fn(&str) -> bool,
) -> Option<(String, Vec<usize>)> {
    let ((handle, a, b), ends) = candidate;
    let symbol = |h| symbols.iter().find(|s| s.handle == h);
    let layer = |h: Handle| {
        let mut entries = rec
            .pipe_segments
            .iter()
            .filter(|ps| ps.entity_handle == Some(h.value()))
            .map(|ps| ps.layer.as_str());
        let first = entries.next()?;
        entries.all(|name| name == first).then_some(first)
    };
    let native = layer(handle)?;
    let mut names = BTreeSet::new();
    let mut tails = Vec::new();
    let valves = [symbol(ends[0].0)?, symbol(ends[1].0)?];
    // With no line number, known incompatible bores still rule out a
    // straight link. Missing sizes alone do not establish a conflict.
    if let [Some(left), Some(right)] = valves.map(|v| v.nominal_diameter.as_deref()) {
        if !nominally_equal(left, right) {
            return None;
        }
    }
    let radius = 18.0 * rec.units_per_mm;
    let mut local = rec
        .pipe_labels
        .iter()
        .filter(|label| point_to_seg_dist(label.at, a, b) <= radius)
        .peekable();
    let has_local_label = local.peek().is_some();
    if has_local_label {
        names.insert(unique_nearest(
            local.map(|lb| (point_to_seg_dist(lb.at, a, b), lb.raw_text.as_str())),
            radius,
        )?);
    }
    for (h, port) in ends {
        for (i, links) in base.links[..ordinary.len()].iter().enumerate() {
            if !links.contains(&Some((h, 1 - port))) {
                continue;
            }
            if layer(ordinary[i].0)? != native {
                return None;
            }
            if base.labels[i].is_empty() {
                tails.push(i);
            } else {
                names.insert(&base.labels[i]);
            }
        }
    }
    if names.len() > 1 {
        return None;
    }
    let Some(&tag) = names.first() else {
        return Some((String::new(), Vec::new()));
    };
    let line = parse_sppid_line_number(tag)?;
    for v in valves {
        if v.nominal_diameter
            .as_deref()
            .is_some_and(|dn| !nominally_equal(dn, &line.nominal_diameter_attr))
        {
            return None;
        }
        // Carry across an unlabelled span only with two verified faces
        // and matching bore. A nearby block or a tag alone cannot do it.
        if (!tails.is_empty() || !has_local_label)
            && (v.faces.is_none() || v.nominal_diameter.is_none())
        {
            return None;
        }
    }
    for &i in &tails {
        let (_, p, q) = ordinary[i];
        if !isolated(doc, rec, ordinary[i], on_pipe_layer)
            || rec
                .pipe_labels
                .iter()
                .any(|lb| point_to_seg_dist(lb.at, p, q) <= radius)
            || base.links[i].iter().flatten().any(|&(owner, _)| {
                !ends.iter().any(|s| s.0 == owner)
                    && symbol(owner).is_none_or(|s| s.sppid_class != "PIDNozzle")
            })
        {
            return None;
        }
    }
    Some((tag.to_owned(), tails))
}

pub(super) fn plan(
    doc: &Document,
    symbols: &[PromotedSym],
    raw: &mut Vec<Span>,
    rec: &SheetRecognition,
    opts: &ConvertOptions,
    on_pipe_layer: impl Fn(&str) -> bool,
) -> (Assignments, BTreeSet<Handle>) {
    let upm = rec.units_per_mm.max(1e-6);
    let snap = opts.snap_tol_mm * upm;
    let mut base = assignments(symbols, raw, rec, opts);
    let mut unlabelled = BTreeSet::new();
    let mut candidates = Vec::new();
    let mut claims = BTreeMap::<Handle, usize>::new();
    for ps in &rec.pipe_segments {
        let (a, b) = (ps.start, ps.end);
        let length = (a.0 - b.0).hypot(a.1 - b.1);
        if !(length > 1e-6 && length < 2.0 * upm && on_pipe_layer(&ps.layer)) {
            continue;
        }
        let Some(id) = ps.entity_handle else { continue };
        let h = Handle::new(id);
        let Some(left) = valve_end(doc, symbols, a, b, snap) else {
            continue;
        };
        let Some(right) = valve_end(doc, symbols, b, a, snap) else {
            continue;
        };
        if left.0 == right.0
            || raw.iter().any(|s| s.0 == h)
            || !isolated(doc, rec, (h, a, b), &on_pipe_layer)
        {
            continue;
        }
        for (owner, _) in [left, right] {
            *claims.entry(owner).or_default() += 1;
        }
        candidates.push(((h, a, b), [left, right]));
    }
    if candidates.is_empty() {
        return (base, unlabelled);
    }
    let ordinary = raw.len();
    raw.extend(candidates.iter().map(|c| c.0));
    let trial = assignments(symbols, raw, rec, opts);
    raw.truncate(ordinary);
    // Require both directed ports to survive the ordinary solver's
    // competition. Never overwrite a previously established connection.
    for (i, (span, ends)) in candidates.into_iter().enumerate() {
        let pair = ends.map(Some);
        if trial.links[ordinary + i] != pair
            || ends.iter().any(|&(h, _)| claims[&h] != 1)
            || base.links[..ordinary]
                .iter()
                .any(|slots| slots.iter().any(|s| pair.contains(s)))
        {
            continue;
        }
        let Some((label, tails)) = host(
            (span, ends),
            &base,
            &raw[..ordinary],
            rec,
            symbols,
            doc,
            &on_pipe_layer,
        ) else {
            continue;
        };
        if trial.labels[ordinary + i] != label {
            continue;
        }
        for k in tails {
            unlabelled.insert(raw[k].0);
            base.labels[k].clone_from(&label);
        }
        raw.push(span);
        base.links.push(pair);
        base.labels.push(label);
    }
    (base, unlabelled)
}
