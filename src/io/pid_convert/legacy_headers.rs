//! Disambiguate legacy pipe strokes, annotations and inline fittings using the original drawing.
use super::{is_sppid_line_label, ConvertedSymbol, PipeLabelHit, PipeSegmentHit};
use document::{Document, EntityType};
use std::collections::BTreeSet;

type Point = (f64, f64);

fn horizontal_span(a: Point, b: Point, eps: f64) -> Option<(f64, f64, f64)> {
    ((a.1 - b.1).abs() <= eps && (a.0 - b.0).abs() > eps).then_some((
        a.0.min(b.0),
        a.0.max(b.0),
        (a.1 + b.1) * 0.5,
    ))
}

fn terminal(symbols: &[ConvertedSymbol], at: Point, tolerance: f64) -> Option<usize> {
    let mut found = symbols.iter().enumerate().filter(|(_, s)| {
        s.sppid_class == "PIDBranchPoint"
            && s.to_from_text
                .as_deref()
                .is_some_and(|t| !t.trim().is_empty())
            && [s.bbox.0, s.bbox.2]
                .iter()
                .any(|x| (at.0 - x).hypot(at.1 - s.at.1) <= tolerance)
    });
    let (i, _) = found.next()?;
    found.next().is_none().then_some(i)
}

/// A duplicate instrument frame and a relief-valve stem may also be
/// classified as runs on exploded drawings. Leave their ink in the drawing.
pub(super) fn instrument_stroke(symbols: &[ConvertedSymbol], path: &[Point]) -> bool {
    symbols.iter().any(|s| {
        let (x0, y0, x1, y1) = s.bbox;
        let size = (x1 - x0).min(y1 - y0);
        if size <= 0. || !s.source_block.starts_with("shape ") {
            return false;
        }
        let eps = size * 0.001;
        let inside =
            |(x, y): Point| x >= x0 - eps && x <= x1 + eps && y >= y0 - eps && y <= y1 + eps;
        match (s.layer.as_str(), path) {
            ("relief-valve", [a, b]) if s.sppid_class == "PIDInlineInstrument" => {
                let (p, q) = if a.1 < b.1 { (*a, *b) } else { (*b, *a) };
                inside(p)
                    && p.1 >= s.at.1
                    && (p.0 - q.0).abs() < eps
                    && q.1 > y1
                    && q.1 - p.1 <= size
                    && q.1 - y1 < size * 0.5
                    && !symbols.iter().any(|t| {
                        t.at != s.at
                            && t.bbox.0 <= q.0
                            && q.0 <= t.bbox.2
                            && t.bbox.1 <= q.1
                            && q.1 <= t.bbox.3
                    })
            }
            ("interlock", [a, b]) if s.sppid_class == "PIDControlSystemFunction" => {
                let (p, q) = if a.0 > b.0 { (*a, *b) } else { (*b, *a) };
                (p.0 - x0).abs() < eps
                    && (p.1 - s.at.1).abs() < eps
                    && (p.1 - q.1).abs() < eps
                    && p.0 - q.0 < size * 0.5
            }
            ("interlock", pts) if s.sppid_class == "PIDControlSystemFunction" && pts.len() >= 5 => {
                pts.first() == pts.last()
                    && pts
                        .windows(2)
                        .all(|w| (w[0].0 - w[1].0).abs() < eps || (w[0].1 - w[1].1).abs() < eps)
                    && pts.iter().all(|&p| {
                        inside(p)
                            && ((p.0 - x0).abs() < eps
                                || (p.0 - x1).abs() < eps
                                || (p.1 - y0).abs() < eps
                                || (p.1 - y1).abs() < eps)
                    })
                    && [(x0, y0), (x0, y1), (x1, y0), (x1, y1)]
                        .iter()
                        .all(|c| pts.iter().any(|p| (c.0 - p.0).hypot(c.1 - p.1) < eps))
            }
            _ => false,
        }
    })
}

fn shown(doc: &Document, e: &EntityType) -> bool {
    let c = e.common();
    !c.invisible
        && !c.layer.eq_ignore_ascii_case("Defpoints")
        && doc
            .layers
            .get(&c.layer)
            .is_none_or(|l| l.is_visible() && l.is_plottable)
}

// A shutoff actuator can have a vertical control line drawn over several
// coincident strokes. Paired diagonal ticks at multiple stations distinguish
// it from process piping. Keep the source ink without guessing a signal port.
pub(super) fn actuator_control(
    doc: &Document,
    symbols: &[ConvertedSymbol],
    path: &[Point],
) -> bool {
    let [a, b] = path else { return false };
    let (p, q) = if a.1 < b.1 { (*a, *b) } else { (*b, *a) };
    if (p.0 - q.0).abs() > 1e-5 || q.1 <= p.1 {
        return false;
    }
    let mut actuators = symbols.iter().filter(|s| {
        let w = s.bbox.2 - s.bbox.0;
        s.layer == "shutdown-valve"
            && s.sppid_class == "PIDInlineInstrument"
            && s.known
            && s.source_block.starts_with("shape ")
            && w > 0.
            && (s.at.0 - p.0).abs() < w * 0.02
            && p.1 >= s.bbox.3 - w * 0.02
            && q.1 > s.bbox.3 + w
    });
    let Some(s) = actuators.next() else {
        return false;
    };
    if actuators.next().is_some() {
        return false;
    }
    let w = s.bbox.2 - s.bbox.0;
    let mut marks = Vec::new();
    let mut continuous = false;
    for e in doc.model_space_entities().filter(|e| shown(doc, e)) {
        let EntityType::Line(l) = e else { continue };
        let (a, b) = (l.start, l.end);
        if (a.x - p.0).abs() < w * 0.01
            && (b.x - p.0).abs() < w * 0.01
            && (a.y.min(b.y) - s.bbox.3).abs() < w * 0.02
            && a.y.max(b.y) >= q.1 - w * 0.01
        {
            continuous = true;
        }
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        if (a.x - p.0) * (b.x - p.0) >= 0.
            || !(0.12 * w..0.4 * w).contains(&dx.abs())
            || !(0.5..1.5).contains(&(dy / dx).abs())
        {
            continue;
        }
        let y = a.y + (p.0 - a.x) * dy / dx;
        if y > p.1 && y < q.1 {
            marks.push(y)
        }
    }
    marks.sort_by(f64::total_cmp);
    let mut last = None;
    for pair in marks.windows(2) {
        if !(0.02 * w..0.15 * w).contains(&(pair[1] - pair[0])) {
            continue;
        }
        if last.is_some_and(|y| pair[0] - y > w * 0.5) {
            return continuous;
        }
        last = Some(pair[1]);
    }
    false
}

// A labelled slope arrow has a horizontal tail, a short upright and a
// diagonal returning to the tip. The tail alone is not a pipeline.
pub(super) fn slope_arrow(doc: &Document, path: &[Point]) -> bool {
    let [a, b] = path else { return false };
    let Some((x0, x1, y)) = horizontal_span(*a, *b, 1e-5) else {
        return false;
    };
    let span = x1 - x0;
    let eps = span * 0.001;
    let mut labelled = false;
    let mut stems = Vec::new();
    let mut tips = Vec::new();
    for e in doc.model_space_entities().filter(|e| shown(doc, e)) {
        match e {
            EntityType::Text(t)
                if t.value.trim().ends_with('‰')
                    && t.value.trim().to_ascii_lowercase().starts_with('i') =>
            {
                let p = t.insertion_point;
                labelled |= p.x > x0
                    && p.x < x1
                    && p.y > y
                    && p.y - y < 2.0 * t.height
                    && span < 20. * t.height;
            }
            EntityType::Line(l) => {
                for (p, q) in [(l.start, l.end), (l.end, l.start)] {
                    if (p.y - y).abs() > eps
                        || q.y <= y + eps
                        || q.y - y > span * 0.2
                        || q.x <= x0
                        || q.x >= x1
                    {
                        continue;
                    }
                    if (p.x - q.x).abs() < eps {
                        stems.push((q.x, q.y));
                    }
                    if (p.x - x1).abs() < eps && x1 - q.x < span * 0.5 {
                        tips.push((q.x, q.y));
                    }
                }
            }
            _ => {}
        }
    }
    labelled
        && stems
            .iter()
            .any(|p| tips.iter().any(|q| (p.0 - q.0).hypot(p.1 - q.1) < eps))
}

pub(crate) fn valve_model(s: &ConvertedSymbol) -> Option<&'static str> {
    let tag = s.tag.as_deref()?;
    if !s.known || s.sppid_class != "PIDPipingComponent" || !s.source_block.starts_with("shape ") {
        return None;
    }
    match s.layer.as_str() {
        "ball-valve" if tag.starts_with("BV") => Some("Ball valve"),
        "globe-valve" if tag.starts_with("GLV") => Some("Globe valve"),
        _ => None,
    }
}

fn flange_pair(doc: &Document, s: &ConvertedSymbol, all: &[ConvertedSymbol]) -> bool {
    if s.layer != "check-valve"
        || s.tag.is_some()
        || !s.source_block.starts_with("shape ")
        || s.member_handles.len() != 3
    {
        return false;
    }
    let (x0, y0, x1, y1) = s.bbox;
    let width = x1 - x0;
    let eps = 0.06 * width;
    if width <= 0. || y1 - y0 >= width {
        return false;
    }
    let mut bars = [false; 2];
    let mut stem = false;
    for h in &s.member_handles {
        let Some(EntityType::Line(l)) = doc.get_entity(document::Handle::new(*h)) else {
            return false;
        };
        let (a, b) = (l.start, l.end);
        if (a.x - s.at.0).abs() < eps
            && (b.x - s.at.0).abs() < eps
            && ((a.y - b.y).abs() - (y1 - y0)).abs() < eps
        {
            stem = true
        }
        for (i, y) in [y0, y1].iter().enumerate() {
            if (a.y - y).abs() < eps
                && (b.y - y).abs() < eps
                && ((a.x - b.x).abs() - width).abs() < eps
            {
                bars[i] = true
            }
        }
    }
    let mut neighbours = [0, 0];
    for t in all
        .iter()
        .filter(|t| valve_model(t).is_some() && (t.at.0 - s.at.0).abs() < eps)
    {
        if ((t.bbox.2 - t.bbox.0) - width).abs() > eps {
            continue;
        }
        let gap = 0.4 * width;
        if t.bbox.3 < y0 && y0 - t.bbox.3 < gap {
            neighbours[0] += 1
        }
        if t.bbox.1 > y1 && t.bbox.1 - y1 < gap {
            neighbours[1] += 1
        }
    }
    stem && bars == [true, true] && neighbours == [1, 1]
}

pub(super) fn refine_valves(doc: &Document, symbols: &mut Vec<ConvertedSymbol>) {
    let skip: Vec<_> = symbols
        .iter()
        .filter(|s| flange_pair(doc, s, symbols))
        .map(|s| s.member_handles.clone())
        .collect();
    symbols.retain(|s| !skip.contains(&s.member_handles));
    let mut votes = vec![BTreeSet::new(); symbols.len()];
    for e in doc.model_space_entities().filter(|e| shown(doc, e)) {
        let EntityType::Text(t) = e else { continue };
        let text = t.value.trim().replace('″', "\"");
        let Some((value, tail)) = text.split_once('"') else {
            continue;
        };
        if t.height <= 0.
            || t.rotation.sin().abs() > 0.02
            || value.matches('/').count() > 1
            || value.matches('-').count() > 1
            || (value.contains('-') && !value.contains('/'))
            || !matches!(tail.trim(), "" | "NC" | "NO" | "LO" | "LC")
            || !value
                .split(['-', '/'])
                .all(|p| p.parse::<u16>().is_ok_and(|n| n > 0))
        {
            continue;
        }
        let Some(dia) = crate::io::pid_publish::format_nominal_diameter_attr(&format!("{value}\""))
        else {
            continue;
        };
        let at = (t.insertion_point.x, t.insertion_point.y);
        let mut matches: Vec<_> = symbols
            .iter()
            .enumerate()
            .filter(|(_, s)| valve_model(s).is_some())
            .filter_map(|(idx, s)| {
                let w = s.bbox.2 - s.bbox.0;
                let h = s.bbox.3 - s.bbox.1;
                let size = w.max(h);
                let dist = (s.at.0 - at.0).hypot(s.at.1 - at.1);
                (dist < 1.65 * size
                    && (if w > h {
                        (s.at.0 - at.0).abs()
                    } else {
                        (s.at.1 - at.1).abs()
                    }) < size * 0.85)
                    .then_some((dist, idx))
            })
            .collect();
        matches.sort_by(|a, b| a.0.total_cmp(&b.0));
        if let Some(&(d, idx)) = matches.first() {
            if matches.len() == 1 || d + t.height * 0.35 < matches[1].0 {
                votes[idx].insert(dia);
            }
        }
    }
    for (s, choices) in symbols.iter_mut().zip(votes) {
        if choices.len() == 1 && s.nominal_diameter.is_none() {
            s.nominal_diameter = choices.into_iter().next();
        }
    }
}

pub(super) fn recover(
    doc: &Document,
    symbols: &[ConvertedSymbol],
    segs: &mut Vec<PipeSegmentHit>,
    labels: &mut Vec<PipeLabelHit>,
    upm: f64,
) {
    if symbols
        .iter()
        .filter(|s| s.sppid_class == "PIDBranchPoint")
        .count()
        < 2
    {
        return;
    }
    let eps = 0.25 * upm;
    let mut headers = Vec::new();
    let mut annotated = Vec::new();
    for e in doc.model_space_entities() {
        let common = e.common();
        if !shown(doc, e) {
            continue;
        }
        match e {
            EntityType::Line(l) => {
                let a = (l.start.x, l.start.y);
                let b = (l.end.x, l.end.y);
                let Some((x0, x1, y)) = horizontal_span(a, b, eps) else {
                    continue;
                };
                let (Some(i), Some(j)) = (terminal(symbols, a, eps), terminal(symbols, b, eps))
                else {
                    continue;
                };
                if i != j {
                    headers.push((x0, x1, y, common.handle.value()));
                }
            }
            EntityType::Text(t)
                if is_sppid_line_label(&t.value) && t.rotation.sin().abs() < 0.02 =>
            {
                annotated.push((
                    t.insertion_point.x,
                    t.insertion_point.y,
                    t.height.abs(),
                    t.value.trim(),
                ));
            }
            _ => {}
        }
    }
    if headers.is_empty() {
        return;
    }
    let mut by_header = vec![BTreeSet::new(); headers.len()];
    for (x, y, h, name) in annotated {
        let mut candidates = headers.iter().enumerate().filter(|(_, (a, b, row, _))| {
            x > *a && x < *b && (y - row).abs() <= (1.6 * h).min(5.0 * upm)
        });
        if let Some((idx, _)) = candidates.next() {
            if candidates.next().is_none() {
                by_header[idx].insert(name);
            }
        }
    }
    for (i, (x0, x1, y, handle)) in headers.iter().copied().enumerate() {
        if by_header[i].len() != 1 {
            continue;
        }
        let name = *by_header[i].first().unwrap();
        if by_header.iter().filter(|v| v.contains(name)).count() != 1 {
            continue;
        }
        let drawn = segs.iter().any(|s| s.entity_handle == Some(handle));
        if !drawn {
            if segs.iter().any(|s| {
                horizontal_span(s.start, s.end, eps)
                    .is_some_and(|(a, b, row)| (y - row).abs() <= eps && x0.max(a) < x1.min(b))
            }) {
                continue;
            }
            segs.push(PipeSegmentHit {
                start: (x0, y),
                end: (x1, y),
                layer: "PIPE".into(),
                entity_handle: Some(handle),
            });
        }
        // A tee can split the through-line. Keep a number on each piece,
        // rather than moving both anchors to a shared junction.
        let mut anchors: Vec<_> = segs
            .iter()
            .filter(|s| s.entity_handle == Some(handle))
            .filter_map(|s| horizontal_span(s.start, s.end, eps))
            .filter(|&(left, right, row)| {
                (row - y).abs() <= eps && left >= x0 - eps && right <= x1 + eps
            })
            .map(|(left, right, _)| ((left + right) * 0.5, y))
            .collect();
        if anchors.is_empty() {
            anchors.push(((x0 + x1) * 0.5, y));
        }
        labels.retain(|l| {
            l.raw_text != name
                || !headers.iter().any(|&(a, b, row, _)| {
                    l.at.0 >= a && l.at.0 <= b && (l.at.1 - row).abs() <= eps
                })
        });
        labels.extend(anchors.into_iter().map(|at| PipeLabelHit {
            raw_text: name.into(),
            at,
            layer: "PIPE".into(),
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::pid_convert::ConfidenceTier;
    use document::{
        entities::{Line, Text},
        types::Vector3,
    };
    fn connector(x: f64, y: f64) -> ConvertedSymbol {
        ConvertedSymbol {
            sppid_class: "PIDBranchPoint".into(),
            variant_id: None,
            symbol_path: None,
            source_block: "outline".into(),
            layer: "sheet-ref".into(),
            at: (x, y),
            bbox: (x - 2., y - 1., x + 2., y + 1.),
            ports: vec![],
            tag: None,
            description: None,
            to_from_text: Some("target".into()),
            lines: vec![],
            nominal_diameter: None,
            entity_handle: None,
            member_handles: vec![],
            tag_handles: vec![],
            confidence: 1.,
            tier: ConfidenceTier::High,
            known: true,
        }
    }
    #[test]
    fn duplicate_frame_and_relief_stem_are_local_to_the_legacy_symbol() {
        let mut s = connector(0., 0.);
        s.bbox = (-2., -2., 2., 2.);
        s.layer = "interlock".into();
        s.source_block = "shape outline".into();
        s.sppid_class = "PIDControlSystemFunction".into();
        let outline = [
            (-2., 0.),
            (-2., 2.),
            (2., 2.),
            (2., -2.),
            (-2., -2.),
            (-2., 0.),
        ];
        assert!(instrument_stroke(std::slice::from_ref(&s), &outline));
        assert!(!instrument_stroke(std::slice::from_ref(&s), &outline[..5]));
        s.layer = "relief-valve".into();
        s.sppid_class = "PIDInlineInstrument".into();
        assert!(instrument_stroke(
            std::slice::from_ref(&s),
            &[(0., 1.), (0., 3.)]
        ));
        assert!(!instrument_stroke(&[s], &[(0., 1.), (0., 6.)]));
    }
    #[test]
    fn repeated_signal_ticks_exclude_only_strokes_from_a_matching_actuator() {
        let mut doc = Document::new();
        let mut valve = connector(10., 5.);
        valve.layer = "shutdown-valve".into();
        valve.source_block = "shape actuator".into();
        valve.sppid_class = "PIDInlineInstrument".into();
        let syms = [valve];
        let path = [(10., 6.), (10., 26.)];
        let add = |doc: &mut Document, a, b, c, d| {
            doc.add_entity(EntityType::Line(Line::from_points(
                Vector3::new(a, b, 0.),
                Vector3::new(c, d, 0.),
            )))
            .unwrap();
        };
        add(&mut doc, 10., 6., 10., 26.);
        for y in [9., 9.25] {
            add(&mut doc, 9.6, y, 10.4, y + 0.7);
        }
        assert!(!actuator_control(&doc, &syms, &path));
        for y in [14., 14.25] {
            add(&mut doc, 9.6, y, 10.4, y + 0.7);
        }
        assert!(actuator_control(&doc, &syms, &path));
        assert!(!actuator_control(&doc, &[], &path));
        assert!(!actuator_control(&doc, &syms, &[(11., 6.), (11., 26.)]));
    }
    #[test]
    fn slope_label_needs_the_complete_arrow_and_no_hidden_strokes() {
        let mut doc = Document::new();
        let path = [(10., 3.), (30., 3.)];
        for (x, y, a, b) in [(10., 3., 30., 3.), (24., 3., 24., 5.), (24., 5., 30., 3.)] {
            doc.add_entity(EntityType::Line(Line::from_points(
                Vector3::new(x, y, 0.),
                Vector3::new(a, b, 0.),
            )))
            .unwrap();
        }
        assert!(!slope_arrow(&doc, &path));
        let mut t = Text::with_value("i≥2‰", Vector3::new(13., 4., 0.)).with_height(2.);
        t.common.invisible = true;
        doc.add_entity(EntityType::Text(t)).unwrap();
        assert!(!slope_arrow(&doc, &path));
        doc.add_entity(EntityType::Text(
            Text::with_value("i≥2‰", Vector3::new(13., 4., 0.)).with_height(2.),
        ))
        .unwrap();
        assert!(slope_arrow(&doc, &path));
        assert!(!slope_arrow(&doc, &[(10., 2.), (30., 2.)]));
    }
    #[test]
    fn matching_valves_and_flange_faces_do_not_invent_a_middle_valve() {
        let mut doc = Document::new();
        let mut check = connector(12., 12.);
        check.layer = "check-valve".into();
        check.source_block = "shape candidate".into();
        check.bbox = (11., 11.5, 13., 12.5);
        for (x, y, a, b) in [
            (11., 11.5, 13., 11.5),
            (11., 12.5, 13., 12.5),
            (12., 11.5, 12., 12.5),
        ] {
            check.member_handles.push(
                doc.add_entity(EntityType::Line(Line::from_points(
                    Vector3::new(x, y, 0.),
                    Vector3::new(a, b, 0.),
                )))
                .unwrap()
                .value(),
            );
        }
        let valve = |y: f64| {
            let mut v = connector(12., y);
            v.sppid_class = "PIDPipingComponent".into();
            v.source_block = "shape valve".into();
            v.layer = "ball-valve".into();
            v.tag = Some("BV123".into());
            v.bbox = (11., y - 2., 13., y + 2.);
            v
        };
        let mut all = vec![valve(9.), valve(15.)];
        assert!(!flange_pair(&doc, &check, &all[..1]));
        assert!(flange_pair(&doc, &check, &all));
        all.push(check);
        doc.add_entity(EntityType::Text(
            Text::with_value("2″", Vector3::new(9., 9., 0.)).with_height(2.),
        ))
        .unwrap();
        refine_valves(&doc, &mut all);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].nominal_diameter.as_deref(), Some("2 in"));
        assert!(all[1].nominal_diameter.is_none());
    }
    #[test]
    fn parallel_opc_headers_preserve_distinct_numbers_and_need_two_ends() {
        let mut doc = Document::new();
        let mut symbols = vec![];
        let mut segs = vec![];
        for (y, tag) in [(20., "150-GA-123-A1"), (29., "50-AI-456-B2")] {
            let h = doc
                .add_entity(EntityType::Line(Line::from_points(
                    Vector3::new(2., y, 0.),
                    Vector3::new(98., y, 0.),
                )))
                .unwrap();
            doc.add_entity(EntityType::Text(
                Text::with_value(tag, Vector3::new(48., y + 0.7, 0.)).with_height(2.5),
            ))
            .unwrap();
            symbols.extend([connector(0., y), connector(100., y)]);
            if y == 29. {
                segs.push(PipeSegmentHit {
                    start: (2., y),
                    end: (98., y),
                    layer: "PIPE".into(),
                    entity_handle: Some(h.value()),
                });
            }
        }
        let mut labels = vec![PipeLabelHit {
            raw_text: "150-GA-123-A1".into(),
            at: (50., 29.),
            layer: "PIPE".into(),
        }];
        let mut missing = segs.clone();
        recover(&doc, &symbols[1..], &mut missing, &mut Vec::new(), 1.);
        assert_eq!(missing.len(), 1);
        recover(&doc, &symbols, &mut segs, &mut labels, 1.);
        assert_eq!((segs.len(), labels.len()), (2, 2));
        assert!(labels
            .iter()
            .any(|l| l.raw_text.contains("-AI-") && l.at.1 == 29.));
        assert!(labels
            .iter()
            .any(|l| l.raw_text.contains("-GA-") && l.at.1 == 20.));
        let mut pieces = vec![segs[0].clone(), segs[0].clone()];
        pieces[0].end.0 = 50.;
        pieces[1].start.0 = 50.;
        let mut anchored = Vec::new();
        recover(&doc, &symbols[2..], &mut pieces, &mut anchored, 1.);
        assert_eq!(
            anchored.iter().map(|l| l.at.0).collect::<Vec<_>>(),
            [26., 74.]
        );
        doc.add_entity(EntityType::Text(
            Text::with_value("80-AI-999-B1", Vector3::new(25., 20.7, 0.)).with_height(2.5),
        ))
        .unwrap();
        let mut ambiguous = Vec::new();
        recover(&doc, &symbols[..2], &mut ambiguous, &mut Vec::new(), 1.);
        assert!(ambiguous.is_empty());
    }
}
