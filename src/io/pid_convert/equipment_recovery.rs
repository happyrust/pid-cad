//! Pair an explicit equipment schedule with its separate, underlined flow label.
//! No equipment is added for a table row alone. Recovered items do not
//! supply pipe endpoints or own adjoining pipe strokes.
use super::recognize::{ConfidenceThresholds, ConvertedSymbol};
use document::{Document, EntityType};
use std::collections::{BTreeMap, BTreeSet};

type Point = (f64, f64);
struct Inscription<'a> {
    value: &'a str,
    at: Point,
    height: f64,
    handle: u64,
    underlined: bool,
}

fn unmark(value: &str) -> (&str, bool) {
    let t = value.trim();
    for (a, b) in [("%%U", "%%U"), ("%%u", "%%u"), (r"\L", r"\l")] {
        if let Some(raw) = t.strip_prefix(a) {
            return (raw.strip_suffix(b).unwrap_or(raw).trim(), true);
        }
    }
    (t, false)
}

fn names(t: &str) -> Option<Vec<String>> {
    let (kind, rest) = t.split_once('-')?;
    if !matches!(kind, "P" | "IE" | "CT" | "V" | "E" | "F" | "TK") {
        return None;
    }
    let mut stem = "";
    let mut tags = Vec::new();
    for part in rest.split('/') {
        let n = part.bytes().take_while(u8::is_ascii_digit).count();
        if n != 0 {
            if !(3..=8).contains(&n) {
                return None;
            }
            stem = &part[..n];
        }
        let suffix = &part[n..];
        if stem.is_empty()
            || (n == 0 && suffix.is_empty())
            || suffix.len() > 1
            || !suffix.bytes().all(|b| b.is_ascii_uppercase())
        {
            return None;
        }
        let tag = format!("{kind}-{stem}{suffix}");
        if tags.contains(&tag) || tags.len() > 16 {
            return None;
        }
        tags.push(tag);
    }
    Some(tags)
}

fn category(prefix: &str, desc: &str) -> Option<(&'static str, &'static str)> {
    Some(match prefix {
        "P" if desc.contains("注入泵") || desc.contains("计量泵") => {
            ("PIDMechanicalEquipment#02", "Metering Pump.sym")
        }
        "P" if desc.contains("离心泵") => ("PIDMechanicalEquipment#03", "Centrifugal Pump.sym"),
        "IE" if desc.contains("注入器") => ("PIDProcessEquipment#01", "Chemical Injector.sym"),
        "CT" if desc.contains("采气树") || desc.contains("井口") => {
            ("PIDProcessEquipment#02", "Wellhead Christmas Tree 02.sym")
        }
        "F" | "V" if desc.contains("过滤分离器") => {
            ("PIDProcessVessel#05", "Filter Separator Type 2.sym")
        }
        "V" | "TK" if desc.contains("储罐") => {
            ("PIDProcessVessel#04", "Liquid Storage Vessel.sym")
        }
        "V" if desc.contains("分离器") || desc.contains("分液罐") || desc.contains("缓冲罐") => {
            ("PIDProcessVessel#06", "Horizontal Vessel.sym")
        }
        "E" if desc.contains("绕管式换热器") => (
            "PIDHeatTransferEquipment#03",
            "Coil-Wound Heat Exchanger.sym",
        ),
        "E" if desc.contains("换热器") || desc.contains("冷却器") => {
            ("PIDHeatTransferEquipment#03", "Heat Exchanger.sym")
        }
        _ => return None,
    })
}

fn distance(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

pub(super) fn recover(
    doc: &Document,
    symbols: &mut Vec<ConvertedSymbol>,
    thresholds: ConfidenceThresholds,
    pipes: &[super::PipeSegmentHit],
) {
    let mut words = Vec::new();
    let mut circles = Vec::new();
    let mut shapes = Vec::new();
    let mut strokes = Vec::new();
    let mut claimed: BTreeSet<u64> = symbols
        .iter()
        .flat_map(|s| {
            s.member_handles
                .iter()
                .chain(&s.tag_handles)
                .copied()
                .chain(s.entity_handle)
        })
        .collect();
    claimed.extend(pipes.iter().filter_map(|s| s.entity_handle));
    for e in doc.model_space_entities() {
        let c = e.common();
        if c.invisible
            || c.layer.eq_ignore_ascii_case("defpoints")
            || doc
                .layers
                .get(&c.layer)
                .is_some_and(|l| !l.is_visible() || !l.is_plottable)
        {
            continue;
        }
        let h = c.handle.value();
        match e {
            EntityType::Text(t) if t.height.is_finite() && t.height > 1e-6 => {
                let (value, underlined) = unmark(&t.value);
                let p = t
                    .alignment_point
                    .filter(|p| p.x.abs() + p.y.abs() > 1e-8)
                    .unwrap_or(t.insertion_point);
                words.push(Inscription {
                    value,
                    at: (p.x, p.y),
                    height: t.height,
                    handle: h,
                    underlined,
                });
            }
            EntityType::Circle(o) => circles.push((h, (o.center.x, o.center.y), o.radius.abs())),
            EntityType::Arc(o) => shapes.push((h, (o.center.x, o.center.y), o.radius.abs())),
            EntityType::Line(l) => strokes.push((h, (l.start.x, l.start.y), (l.end.x, l.end.y))),
            EntityType::LwPolyline(p) => {
                for w in p.vertices.windows(2) {
                    let a = w[0].location;
                    let b = w[1].location;
                    strokes.push((h, (a.x, a.y), (b.x, b.y)));
                }
            }
            _ => {}
        }
    }
    let mut schedule = BTreeMap::<String, Vec<_>>::new();
    let mut labels = BTreeMap::<String, Vec<_>>::new();
    for mark in &words {
        let Some(tags) = names(mark.value) else {
            continue;
        };
        let Some((kind, _)) = mark.value.split_once('-') else {
            continue;
        };
        let mut choices = words.iter().filter_map(|t| {
            let dx = (t.at.0 - mark.at.0).abs() / mark.height;
            let dy = (mark.at.1 - t.at.1) / mark.height;
            if dx > 5.5 || !(0.48..=3.1).contains(&dy) || t.value.chars().count() > 40 {
                return None;
            }
            Some((t.value, category(kind, t.value)?))
        });
        if let Some((desc, cat)) = choices.next().filter(|_| choices.next().is_none()) {
            for tag in &tags {
                schedule
                    .entry(tag.clone())
                    .or_default()
                    .push((mark, desc, cat));
            }
        }
        if tags.len() == 1 && mark.underlined {
            labels.entry(tags[0].clone()).or_default().push(mark);
        }
    }
    for (tag, marks) in labels {
        if symbols
            .iter()
            .any(|s| s.known && s.tag.as_deref() == Some(tag.as_str()))
        {
            continue;
        }
        let Some(entries) = schedule.get(&tag) else {
            continue;
        };
        let mut hits = Vec::new();
        for label in marks {
            let ht = label.height;
            let mut matches = entries.iter().filter(|(row, _, _)| {
                row.handle != label.handle && distance(row.at, label.at) > ht * 8.
            });
            let Some(&(row, desc, cat)) = matches.next() else {
                continue;
            };
            if matches.next().is_some() || claimed.contains(&label.handle) {
                continue;
            }
            if entries.iter().any(|(v, _, _)| v.handle == label.handle) && row.at.1 <= label.at.1 {
                // A local caption may also match the schedule's name. In
                // this case only a distinct, higher schedule can corroborate it.
                continue;
            }
            hits.push((label, desc, cat));
        }
        let [(label, desc, (variant, file))] = hits.as_slice() else {
            continue;
        };
        let ht = label.height;
        let tag_at = label.at;
        let local = |p: Point| distance(p, tag_at) / ht;
        let small = circles
            .iter()
            .filter(|(_, p, r)| local(*p) < 8.0 && (0.1..=0.65).contains(&(r / ht)))
            .count();
        let near: Vec<_> = strokes
            .iter()
            .filter(|(_, p, q)| local(*p).min(local(*q)) < 7. && distance(*p, *q) > ht * 0.05)
            .collect();
        let active = near.len();
        let mut candidates = Vec::new();
        for &(h, p, r) in &circles {
            if claimed.contains(&h) || local(p) > 6. || !(1.35..=4.5).contains(&(r / ht)) {
                continue;
            }
            let axial = |side: f64| {
                strokes.iter().any(|&(_, a, b)| {
                    let test = |u: Point, v: Point| {
                        distance(u, (p.0 + side * r, p.1)) < 0.08 * ht
                            && (v.0 - u.0) * side > 0.5 * ht
                            && (v.1 - u.1).abs() < 0.1 * ht
                    };
                    test(a, b) || test(b, a)
                })
            };
            if tag.starts_with("P-") && axial(-1.) && axial(1.) {
                candidates.push((h, p, r));
            }
        }
        let prefix = tag.split_once('-').unwrap().0;
        let (owner, at, dx, dy, kind) = if let [(h, p, r)] = candidates.as_slice() {
            (*h, *p, *r, *r, "axial")
        } else {
            if !candidates.is_empty() {
                continue;
            }
            let has_arc = shapes
                .iter()
                .any(|(_, p, r)| local(*p) < 11. && *r > 1.3 * ht);
            let supportive = match prefix {
                "CT" => small >= 4 && active >= 12,
                "P" => {
                    active >= 10
                        && (small >= 1 || near.iter().any(|(_, a, b)| distance(*a, *b) > ht * 1.6))
                }
                "IE" => {
                    active >= 11
                        && (small >= 1 || near.iter().any(|(_, a, b)| distance(*a, *b) > ht * 2.))
                }
                "V" | "E" | "TK" | "F" => {
                    has_arc
                        || (active >= 9
                            && near
                                .iter()
                                .filter(|(_, a, b)| distance(*a, *b) > ht * 1.7)
                                .count()
                                >= 2)
                }
                _ => false,
            };
            if !supportive {
                continue;
            }
            // The flow label provides a searchable anchor. Its original
            // outline remains ordinary CAD ink, without a guessed nozzle.
            (label.handle, tag_at, ht * 0.4, ht * 0.4, "label")
        };
        if claimed.contains(&owner) {
            continue;
        }
        let Some((class, _)) = variant.split_once('#') else {
            continue;
        };
        let catalog = crate::io::pid_publish::default_class_map();
        let Some(path) = catalog
            .variants
            .iter()
            .find(|v| v.class == class && v.variant_id == *variant)
            .and_then(|v| {
                v.symbol_paths
                    .iter()
                    .find(|p| p.rsplit('\\').next() == Some(*file))
            })
        else {
            continue;
        };
        let (x, y) = at;
        let score = if owner == label.handle { 0.65 } else { 0.83 };
        let block = if prefix == "P" { "pump" } else { "equipment" };
        symbols.push(ConvertedSymbol {
            sppid_class: class.into(),
            variant_id: Some((*variant).into()),
            symbol_path: Some(path.clone()),
            source_block: format!("schedule {block} {kind}"),
            layer: prefix.into(),
            at,
            bbox: (x - dx, y - dy, x + dx, y + dy),
            ports: vec![],
            tag: Some(tag),
            description: Some((*desc).into()),
            to_from_text: None,
            lines: vec![],
            nominal_diameter: None,
            entity_handle: Some(owner),
            member_handles: vec![owner],
            tag_handles: vec![label.handle],
            confidence: score,
            tier: thresholds.classify(score),
            known: true,
        });
        claimed.insert(owner);
        claimed.insert(label.handle);
    }
}
