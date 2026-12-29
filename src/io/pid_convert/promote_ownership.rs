//! Bind converted pipe ends to their own run before writing either side of a link.
use super::*;
use crate::pid::topology::{ROLE_PIPE_LINE, ROLE_PIPE_RUN, TYPE_PIPE_LINE, TYPE_PIPE_RUN};

/// A recognised exploded two-way valve has two drawn end faces. Its
/// bounding-box centre and transverse sides are not additional ports.
#[derive(Clone, Copy)]
pub(in crate::io::pid_convert) struct Faces {
    pub points: [Pt; 2],
    vertical: bool,
    half_width: f64,
}

impl Faces {
    pub fn from_members(
        doc: &Document,
        members: impl Iterator<Item = Handle>,
        bbox: (f64, f64, f64, f64),
    ) -> Option<Self> {
        Self::read_faces(doc, members, bbox, false)
    }

    pub(in crate::io::pid_convert) fn control_valve(
        doc: &Document,
        members: impl Iterator<Item = Handle>,
        bbox: (f64, f64, f64, f64),
    ) -> Option<Self> {
        Self::read_faces(doc, members, bbox, true)
    }

    fn read_faces(
        doc: &Document,
        members: impl Iterator<Item = Handle>,
        bbox: (f64, f64, f64, f64),
        control: bool,
    ) -> Option<Self> {
        let (x0, y0, x1, y1) = bbox;
        let vertical = y1 - y0 > x1 - x0;
        let project = |(x, y): Pt| if vertical { (y, x) } else { (x, y) };
        let (lo, bottom) = project((x0, y0));
        let (hi, top) = project((x1, y1));
        let width = top - bottom;
        if !width.is_finite() || width <= 0. || hi - lo <= width {
            return None;
        }
        let mut ends = [None; 2];
        let mut tapers = [false; 2];
        // An in-line control valve can have two slightly offset end caps.
        // Use the actual face centres and require the outer taper at each cap.
        let cap_tol = if control { width * 0.04 } else { 0.0 };
        // Coordinates in the author record round to four decimal places.
        let eps = (width * 0.015).max(0.0001);
        for h in members {
            let e = doc.get_entity(h)?;
            if e.common().invisible {
                return None;
            }
            for (a, b) in polyline_or_line_segments(e) {
                let (u, v) = project(a);
                let (w, z) = project(b);
                for (k, face) in [lo, hi].into_iter().enumerate() {
                    let on_face = |u: f64| (u - face).abs() <= eps;
                    if on_face(u)
                        && on_face(w)
                        && (v.min(z) - bottom).abs() <= eps.max(cap_tol)
                        && (v.max(z) - top).abs() <= eps.max(cap_tol)
                        && ends[k]
                            .replace(project(((u + w) * 0.5, (v + z) * 0.5)))
                            .is_some()
                    {
                        return None;
                    }
                    let taper = |u: f64, v: f64, w: f64, z: f64| {
                        on_face(u)
                            && ((v - bottom).abs() <= eps.max(cap_tol)
                                || (v - top).abs() <= eps.max(cap_tol))
                            && (w - face).abs() > width * 0.25
                            && (v - z).abs() > width * 0.15
                    };
                    tapers[k] |= taper(u, v, w, z) || taper(w, z, u, v);
                }
            }
        }
        if !tapers.into_iter().all(|yes| yes) {
            return None;
        }
        Some(Self {
            points: [ends[0]?, ends[1]?],
            vertical,
            half_width: width * 0.5,
        })
    }

    pub(in crate::io::pid_convert) fn meets(
        &self,
        port: usize,
        pt: Pt,
        far: Pt,
        tolerance: f64,
    ) -> bool {
        let Some(&(x, y)) = self.points.get(port) else {
            return false;
        };
        let sign = if port == 0 { -1. } else { 1. };
        let (gap, offset, along, cross) = if self.vertical {
            (pt.1 - y, pt.0 - x, far.1 - pt.1, far.0 - pt.0)
        } else {
            (pt.0 - x, pt.1 - y, far.0 - pt.0, far.1 - pt.1)
        };
        // Only a short gap outside the face, near its centre, with a
        // collinear outward stroke. Reject side entries and through-lines.
        gap * sign >= -0.0001
            && gap * sign <= tolerance.min(self.half_width)
            && offset.abs() <= self.half_width * 0.1
            && along * sign > 0.
            && cross.abs() <= along.abs() * 0.02
    }
}

pub(super) fn is_control_valve(
    class: &str,
    props: &serde_json::Map<String, serde_json::Value>,
) -> bool {
    class == "PIDInlineInstrument"
        && props
            .get("_symbol_path")
            .and_then(|v| v.as_str())
            .is_some_and(|path| {
                path.replace('\\', "/")
                    .to_ascii_lowercase()
                    .contains("/control valves/")
            })
}

pub(super) struct PromotedSym {
    pub faces: Option<Faces>,
    pub handle: Handle,
    pub sppid_class: String,
    pub source_block: String,
    pub nominal_diameter: Option<String>,
    pub tag: Option<String>,
    pub to_from_text: Option<String>,
    pub ports: Vec<(f64, f64)>,
}

type Pt = (f64, f64);
type Slot = (Handle, usize);

fn unique_nearest<T: Copy + Eq>(choices: impl Iterator<Item = (f64, T)>, limit: f64) -> Option<T> {
    let mut best: Option<(f64, T)> = None;
    let mut ambiguous = false;
    for (distance, target) in choices.filter(|(d, _)| d.is_finite() && *d <= limit) {
        match best {
            Some((previous, old)) if (distance - previous).abs() <= 1e-8 => {
                ambiguous |= old != target;
            }
            Some((previous, _)) if previous < distance => (),
            _ => {
                best = Some((distance, target));
                ambiguous = false;
            }
        }
    }
    best.filter(|_| !ambiguous).map(|(_, target)| target)
}

fn port_candidates(symbol: &PromotedSym) -> impl Iterator<Item = (Slot, Pt)> + '_ {
    symbol
        .ports
        .iter()
        .enumerate()
        .filter_map(move |(i, &point)| {
            let slot = match symbol.sppid_class.as_str() {
                "PIDBranchPoint" => 0,
                "PIDPipingComponent" | "PIDInlineInstrument" if symbol.ports.len() <= 2 => i,
                "PIDMechanicalEquipment" | "PIDNozzle" | "PIDProcessEquipment" => i,
                _ => return None,
            };
            Some(((symbol.handle, slot), point))
        })
}

#[path = "promote_short.rs"]
mod short;

use super::super::recognize::SheetRecognition;
type Span = (Handle, Pt, Pt);

struct Assignments {
    labels: Vec<String>,
    links: Vec<[Option<Slot>; 2]>,
}

fn assignments(
    symbols: &[PromotedSym],
    raw: &[Span],
    rec: &SheetRecognition,
    opts: &ConvertOptions,
) -> Assignments {
    let upm = rec.units_per_mm.max(1e-6);
    // Recognition can map multiple drafting layers to a common process pipe layer.
    // Use that same classification as direct conversion, with no ambiguous override.
    let mut pipe_layers: BTreeMap<u64, Option<&str>> = BTreeMap::new();
    for part in &rec.pipe_segments {
        if let Some(h) = part.entity_handle {
            pipe_layers
                .entry(h)
                .and_modify(|old| {
                    if *old != Some(part.layer.as_str()) {
                        *old = None;
                    }
                })
                .or_insert(Some(part.layer.as_str()));
        }
    }
    let ports: Vec<_> = symbols.iter().flat_map(port_candidates).collect();
    let faces: BTreeMap<_, _> = symbols
        .iter()
        .filter_map(|s| s.faces.map(|v| (s.handle, v)))
        .collect();
    let mut slots: BTreeMap<Slot, Vec<(usize, usize)>> = BTreeMap::new();
    let mut labels = Vec::with_capacity(raw.len());
    for (index, &(_, a, b)) in raw.iter().enumerate() {
        let label = unique_nearest(
            rec.pipe_labels
                .iter()
                .map(|lb| (point_to_seg_dist(lb.at, a, b), lb.raw_text.as_str())),
            18.0 * upm,
        )
        .unwrap_or_default();
        labels.push(label.to_owned());
        for (side, pt) in [a, b].into_iter().enumerate() {
            if let Some(slot) = unique_nearest(
                ports
                    .iter()
                    .filter(|((h, j), _)| {
                        faces.get(h).is_none_or(|f| {
                            f.meets(
                                *j,
                                pt,
                                if side == 0 { b } else { a },
                                opts.snap_tol_mm * upm,
                            )
                        })
                    })
                    .map(|&(slot, p)| ((pt.0 - p.0).hypot(pt.1 - p.1), slot)),
                opts.snap_tol_mm * upm,
            ) {
                slots.entry(slot).or_default().push((index, side));
            }
        }
    }
    // A slot claimed by two ends is not a reciprocal link.
    let mut hits: BTreeMap<Handle, Vec<(usize, usize, usize)>> = BTreeMap::new();
    for ((handle, port), claims) in slots {
        if let [(index, side)] = claims.as_slice() {
            hits.entry(handle).or_default().push((*index, *side, port));
        }
    }
    let mut links: Vec<[Option<Slot>; 2]> = vec![[None; 2]; raw.len()];
    for (&h, ends) in &hits {
        let distinct: BTreeSet<_> = ends.iter().map(|&(i, _, _)| i).collect();
        if distinct.len() != ends.len() {
            continue;
        }
        let names: BTreeSet<_> = ends
            .iter()
            .filter_map(|&(i, _, _)| (!labels[i].is_empty()).then_some(labels[i].as_str()))
            .collect();
        if names.len() > 1 {
            continue;
        }
        let sole = names.first().copied().map(str::to_owned);
        if let ([(first, _, _), (second, _, _)], Some(tag)) = (ends.as_slice(), sole) {
            let layer = |i: usize| pipe_layers.get(&raw[i].0.value()).copied().flatten();
            let same_layer = layer(*first)
                .zip(layer(*second))
                .is_some_and(|(a, b)| a == b);
            let matching_valve = symbols.iter().find(|s| s.handle == h).is_some_and(|s| {
                s.sppid_class == "PIDPipingComponent"
                    && s.faces.is_some()
                    && s.nominal_diameter.as_ref().is_some_and(|size| {
                        parse_sppid_line_number(&tag).is_some_and(|line| {
                            super::super::export::nominally_equal(size, &line.nominal_diameter_attr)
                        })
                    })
            });
            if same_layer && matching_valve {
                for &(i, _, _) in ends {
                    if labels[i].is_empty()
                        && !rec
                            .pipe_labels
                            .iter()
                            .any(|lb| point_to_seg_dist(lb.at, raw[i].1, raw[i].2) <= 18.0 * upm)
                    {
                        labels[i] = tag.clone();
                    }
                }
            }
        }
        for &(index, side, port) in ends {
            // A verified physical contact can survive without a pipe number.
            // Do not manufacture a run, assign an OPC or relax competing claims.
            if !labels[index].is_empty()
                || symbols.iter().any(|sym| {
                    sym.handle == h
                        && matches!(
                            sym.sppid_class.as_str(),
                            "PIDNozzle" | "PIDPipingComponent" | "PIDInlineInstrument"
                        )
                })
            {
                links[index][side] = Some((h, port));
            }
        }
    }

    Assignments { labels, links }
}

pub(super) fn resolve(
    doc: &mut Document,
    symbols: &[PromotedSym],
    mut raw: Vec<Span>,
    rec: &SheetRecognition,
    opts: &ConvertOptions,
    report: &mut PromoteReport,
    on_pipe_layer: impl Fn(&str) -> bool,
) -> Result<TopologyTable, String> {
    let (Assignments { labels, links }, unlabelled) =
        short::plan(doc, symbols, &mut raw, rec, opts, on_pipe_layer);
    let old = TopologyTable::load(doc);
    let mut topo = TopologyTable::default();
    let mut groups: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, label) in labels.iter().enumerate() {
        groups.entry(label).or_default().push(index);
    }
    let mut owners: BTreeMap<Handle, BTreeSet<String>> = BTreeMap::new();
    let mut hosts: BTreeMap<Handle, BTreeSet<(String, String)>> = BTreeMap::new();
    let mut bound = BTreeMap::new();
    let mut parts: BTreeMap<Handle, Vec<String>> = BTreeMap::new();
    for (label, indices) in groups {
        let run = if label.is_empty() {
            String::new()
        } else {
            let tag = format!("{label}-01");
            let mut props = BTreeMap::new();
            if let Some(parsed) = parse_sppid_line_number(label) {
                props.insert("size".to_string(), parsed.nominal_diameter_attr);
                props.insert("fluid".to_string(), parsed.fluid_code);
                props.insert("spec".to_string(), parsed.materials_class);
            }
            let first = raw[indices[0]].1;
            let line_h = owner_marker(
                doc,
                old.line_by_tag(label).map(|l| l.handle.as_str()),
                (TYPE_PIPE_LINE, ROLE_PIPE_LINE),
                label,
                String::new(),
                first,
                &props,
            )?;
            let prev_run = old
                .pipe_runs
                .iter()
                .find(|r| r.tag == tag && r.line_tag == label);
            let run_h = owner_marker(
                doc,
                prev_run.map(|r| r.handle.as_str()),
                (TYPE_PIPE_RUN, ROLE_PIPE_RUN),
                &tag,
                handle_text(line_h),
                first,
                &props,
            )?;
            topo.append_line(label, line_h, props.clone())
                .next_run_ordinal = old
                .line_by_tag(label)
                .map_or(2, |l| l.next_run_ordinal.max(2));
            topo.append_run(label, &tag, run_h, props, Vec::new());
            report.pipe_lines_promoted += 1;
            report.pipe_runs_promoted += 1;
            tag
        };
        let run_handle = topo
            .pipe_runs
            .last()
            .filter(|r| r.tag == run)
            .map(|r| r.handle.clone())
            .unwrap_or_default();
        for index in indices {
            let (segment, a, b) = raw[index];
            let mut attach = |pt: Pt, slot: Option<Slot>| {
                let Some((h, p)) = slot else {
                    return SegmentEnd::open([pt.0, pt.1]);
                };
                if !run.is_empty() {
                    hosts
                        .entry(h)
                        .or_default()
                        .insert((run.clone(), label.to_owned()));
                }
                let name = format!("连接点{}", p + 1);
                bound.insert((h, name.clone()), handle_text(segment));
                SegmentEnd::joined([pt.0, pt.1], h, &name)
            };
            let start = attach(a, links[index][0]);
            let end = attach(b, links[index][1]);
            topo.append_segment(&run, segment, start, end);
            owners
                .entry(segment)
                .or_default()
                .insert(run_handle.clone());
            report.pipe_segments_promoted += 1;
            parts.entry(segment).or_default().push(format!(
                "{:.4},{:.4},{:.4},{:.4}|{}",
                a.0, a.1, b.0, b.1, label
            ));
        }
    }
    for (h, encoded) in parts {
        let mut auth = PidAuthor::load(doc, h).unwrap_or_default();
        auth.type_code = TYPE_PIPE_SEGMENT.to_string();
        auth.topology = ROLE_PIPE_SEGMENT.to_string();
        let choices = &owners[&h];
        auth.owner = if choices.len() == 1 {
            choices.first().unwrap().clone()
        } else {
            String::new()
        };
        let mut props = parse_props_map(&auth.props);
        props.remove("_line_label");
        props.remove("_unlabelled_valve_tail");
        if unlabelled.contains(&h) {
            props.insert("_unlabelled_valve_tail".into(), serde_json::json!(true));
        } else if let Some(run) = topo.pipe_runs.iter().find(|r| r.handle == auth.owner) {
            props.insert("_line_label".into(), serde_json::json!(run.line_tag));
        }
        if encoded.len() > 1 || !matches!(doc.get_entity(h), Some(EntityType::Line(_))) {
            props.insert("_segments".into(), serde_json::json!(encoded.join(";")));
        } else {
            props.remove("_segments");
        }
        auth.props = serde_json::Value::Object(props).to_string();
        auth.store(doc, h);
    }
    for sym in symbols {
        let Some(mut auth) = PidAuthor::load(doc, sym.handle) else {
            continue;
        };
        let host = hosts
            .get(&sym.handle)
            .filter(|s| s.len() == 1)
            .and_then(|s| s.first());
        if auth.topology == ROLE_FITTING {
            let run_tag = host.map(|v| v.0.clone()).unwrap_or_default();
            auth.owner = topo
                .pipe_runs
                .iter()
                .find(|r| r.tag == run_tag)
                .map(|r| r.handle.clone())
                .unwrap_or_default();
            let ports = VALVE_PORT_NAMES
                .into_iter()
                .map(|name| {
                    (
                        name.to_owned(),
                        bound.remove(&(sym.handle, name.to_owned())),
                    )
                })
                .collect();
            topo.fittings.push(FittingRecord {
                handle: handle_text(sym.handle),
                run_tag,
                fitting_type: sym.source_block.to_ascii_lowercase().replace(' ', "_"),
                tag: sym.tag.clone(),
                ports,
            });
            report.fittings_promoted += 1;
        } else if sym.sppid_class == "PIDBranchPoint" {
            let line = host.map(|v| v.1.clone()).unwrap_or_default();
            auth.owner = topo
                .line_by_tag(&line)
                .map(|l| l.handle.clone())
                .unwrap_or_default();
            let kind = if auth.topology == ROLE_CONNECTOR_IN {
                ConnectorKind::PipeIn
            } else {
                ConnectorKind::PipeOut
            };
            let mut record = ConnectorRecord::new(handle_text(sym.handle), kind, line);
            record.peer_drawing = sym.to_from_text.clone();
            record.upstream = host.map(|v| v.0.clone());
            if let Some(prev) = old.connector_by_handle(sym.handle).filter(|c| {
                c.line_tag == record.line_tag && c.kind == record.kind && c.peer.is_some()
            }) {
                record = prev.clone();
            }
            topo.upsert_connector(record);
            report.connectors_promoted += 1;
        } else {
            continue;
        }
        auth.store(doc, sym.handle);
    }
    Ok(topo)
}

// Dedicated, non-drawing anchors keep line/run identities separate from the first
// segment. Reuse only our own anchors when repeating conversion.
fn owner_marker(
    doc: &mut Document,
    previous: Option<&str>,
    kind: (&str, &str),
    tag: &str,
    owner: String,
    at: Pt,
    props: &BTreeMap<String, String>,
) -> Result<Handle, String> {
    if let Some(h) = previous.and_then(parse_handle) {
        if PidAuthor::load(doc, h).is_some_and(|a| {
            a.topology == kind.1 && a.type_code == kind.0 && a.tag == tag && a.owner == owner
        }) {
            return Ok(h);
        }
    }
    let mut point = document::entities::Point::at(document::types::Vector3::new(at.0, at.1, 0.));
    point.common.invisible = true;
    let handle = doc
        .add_entity(EntityType::Point(point))
        .map_err(|e| format!("无法建立管线或管路归属：{e:?}"))?;
    let mut author = PidAuthor::new(kind.0, tag);
    author.topology = kind.1.into();
    author.owner = owner;
    author.tag_source = "auto".into();
    author.tag_status = "ok".into();
    let mut values = serde_json::json!(props);
    values["_source"] = serde_json::json!("convert:pipe-owner");
    author.props = values.to_string();
    author.store(doc, handle);
    Ok(handle)
}

/// Only move existing, reciprocal two-port links on a straight host. A stale
/// segment, a rotated port or a move through the far end requires review.
pub(super) fn sync_moved_fittings(doc: &mut Document, table: &mut TopologyTable) -> usize {
    use crate::pid::symbols::placed_ports;

    let mut by_segment = BTreeMap::new();
    for (i, seg) in table.pipe_segments.iter().enumerate() {
        by_segment
            .entry(seg.handle.as_str())
            .and_modify(|v| *v = None)
            .or_insert(Some(i));
    }
    let mut moves = Vec::new();
    for fit in &table.fittings {
        let Some(handle) = parse_handle(&fit.handle) else {
            continue;
        };
        let Some(EntityType::Insert(ins)) = doc.get_entity(handle) else {
            continue;
        };
        let Some(auth) = PidAuthor::load(doc, handle) else {
            continue;
        };
        let names: Vec<_> = auth.ports.split(',').collect();
        let positions = placed_ports(doc, ins);
        if positions.len() != 2
            || names.len() != 2
            || names[0] == names[1]
            || fit.ports.len() != 2
            || fit.run_tag.is_empty()
            || !table
                .pipe_runs
                .iter()
                .any(|r| r.tag == fit.run_tag && r.handle == auth.owner)
        {
            continue;
        }
        let check = |index: usize| {
            let name = names[index];
            let h = fit.ports.get(name)?.as_deref()?;
            let i = (*by_segment.get(h)?)?;
            let seg = &table.pipe_segments[i];
            if seg.run_tag != fit.run_tag {
                return None;
            }
            let peer = format!("{}:{name}", fit.handle);
            let start = seg.start.peer.as_deref() == Some(peer.as_str());
            if start == (seg.end.peer.as_deref() == Some(peer.as_str())) {
                return None;
            }
            let line_h = parse_handle(h)?;
            let Some(EntityType::Line(line)) = doc.get_entity(line_h) else {
                return None;
            };
            let (near, far, slot) = if start {
                (&line.start, &line.end, &seg.start)
            } else {
                (&line.end, &line.start, &seg.end)
            };
            let (x, y) = positions[index];
            let (vx, vy) = (near.x - far.x, near.y - far.y);
            let (dx, dy) = (x - near.x, y - near.y);
            let length = vx.hypot(vy);
            if !x.is_finite()
                || !y.is_finite()
                || length <= 1e-8
                || (near.x - slot.point[0]).hypot(near.y - slot.point[1]) > 1e-6
                || (dx * vy - dy * vx).abs() > 1e-6 * length
                || (x - far.x) * vx + (y - far.y) * vy <= 0.0
            {
                return None;
            }
            Some((i, line_h, start, [x, y], (dx, dy)))
        };
        let (Some(a), Some(b)) = (check(0), check(1)) else {
            continue;
        };
        if a.0 == b.0
            || (a.4 .0 - b.4 .0).hypot(a.4 .1 - b.4 .1) > 1e-6
            || a.4 .0.hypot(a.4 .1) < 1e-7
        {
            continue;
        }
        moves.push((handle, auth, a, b));
    }
    let count = moves.len() * 2;
    for (h, mut auth, a, b) in moves {
        for (i, line_h, start, point, _) in [a, b] {
            let seg = &mut table.pipe_segments[i];
            let end = if start { &mut seg.start } else { &mut seg.end };
            end.point = point;
            if let Some(EntityType::Line(line)) = doc.get_entity_mut(line_h) {
                let vertex = if start {
                    &mut line.start
                } else {
                    &mut line.end
                };
                vertex.x = point[0];
                vertex.y = point[1];
            }
        }
        let (dx, dy) = a.4;
        let mut props = parse_props_map(&auth.props);
        if let Some((x, y)) = props
            .get("_at")
            .and_then(|v| v.as_str())
            .and_then(parse_pair_f64)
        {
            props.insert(
                "_at".into(),
                serde_json::json!(format!("{},{}", x + dx, y + dy)),
            );
            if let Some((x, y, w, z)) = props
                .get("_bbox")
                .and_then(|v| v.as_str())
                .and_then(parse_quad_f64)
            {
                props.insert(
                    "_bbox".into(),
                    serde_json::json!(format!("{},{},{},{}", x + dx, y + dy, w + dx, z + dy)),
                );
            }
            auth.props = serde_json::Value::Object(props).to_string();
            auth.store(doc, h);
        }
    }
    count
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn export_bindings(
    doc: &Document,
    table: &TopologyTable,
    runs: &mut [PipeRunInput],
    sources: &[Vec<Option<u64>>],
    handles: impl Iterator<Item = Handle>,
    endpoints: &mut [SymbolEndpointRef],
    snap_tol: f64,
) -> Vec<[crate::io::pid_publish::relations::EndBinding; 2]> {
    use crate::io::pid_publish::relations::EndBinding;
    let by_handle: BTreeMap<_, _> = handles
        .enumerate()
        .map(|(i, h)| (handle_text(h), i))
        .collect();
    let fittings: BTreeMap<_, _> = table
        .fittings
        .iter()
        .map(|f| (f.handle.as_str(), f))
        .collect();
    let connectors: BTreeMap<_, _> = table
        .connectors
        .iter()
        .map(|c| (c.handle.as_str(), c))
        .collect();
    let lines: BTreeMap<_, _> = table
        .pipe_runs
        .iter()
        .map(|r| (r.tag.as_str(), r))
        .collect();
    let mut segments: BTreeMap<&str, Vec<_>> = BTreeMap::new();
    for segment in &table.pipe_segments {
        segments.entry(&segment.handle).or_default().push(segment);
    }
    // A geometry-only end on an older drawing cannot consume a bound port.
    for (h, &index) in &by_handle {
        if fittings.contains_key(h.as_str()) || connectors.contains_key(h.as_str()) {
            endpoints[index].ports.clear();
        }
    }
    let mut assigned: BTreeMap<(usize, usize), Vec<(usize, usize)>> = BTreeMap::new();
    let mut bindings = vec![[EndBinding::Infer; 2]; runs.len()];
    for (i, (run, source)) in runs.iter_mut().zip(sources).enumerate() {
        let [Some(raw)] = source.as_slice() else {
            continue;
        };
        let handle = handle_text(Handle::new(*raw));
        let Some(rows) = segments.get(handle.as_str()) else {
            continue;
        };
        let close = |a: [f64; 2], b: Pt| (a[0] - b.0).hypot(a[1] - b.1) <= 0.0001;
        let mut matches = rows
            .iter()
            .copied()
            .filter(|seg| close(seg.start.point, run.start) && close(seg.end.point, run.end));
        let Some(seg) = matches.next() else {
            bindings[i] = [EndBinding::Open; 2];
            continue;
        };
        if matches.next().is_some() {
            bindings[i] = [EndBinding::Open; 2];
            continue;
        }
        let owner = lines.get(seg.run_tag.as_str());
        if let Some(line) = owner.map(|r| &r.line_tag).filter(|s| !s.is_empty()) {
            // The author table records the physical host. A proven short
            // connection does not supply a label to an unnumbered outer arm.
            let unlabelled = run.line_label.is_none()
                && PidAuthor::load(doc, Handle::new(*raw)).is_some_and(|a| {
                    parse_props_map(&a.props)
                        .get("_unlabelled_valve_tail")
                        .and_then(serde_json::Value::as_bool)
                        == Some(true)
                });
            if !unlabelled {
                run.line_label = Some(line.clone());
            }
        }
        for (side, end) in [&seg.start, &seg.end].into_iter().enumerate() {
            bindings[i][side] = EndBinding::Open;
            let Some((peer, name)) = end.peer.as_deref().and_then(|v| v.split_once(':')) else {
                continue;
            };
            let Some(&symbol) = by_handle.get(peer) else {
                continue;
            };
            let Some(h) = parse_handle(peer) else {
                continue;
            };
            let Some(auth) = PidAuthor::load(doc, h) else {
                continue;
            };
            let port = if let Some(fit) = fittings.get(peer) {
                let same_owner = match owner {
                    Some(r) => auth.owner == r.handle && r.segments.contains(&handle),
                    None => {
                        fit.run_tag.is_empty() && auth.owner.is_empty() && run.line_label.is_none()
                    }
                };
                if !same_owner
                    || fit.run_tag != seg.run_tag
                    || fit.ports.get(name).and_then(Option::as_ref) != Some(&handle)
                {
                    continue;
                }
                let mut positions = auth
                    .ports
                    .split(',')
                    .enumerate()
                    .filter_map(|(j, n)| (n == name).then_some(j));
                let Some(j) = positions.next() else { continue };
                if positions.next().is_some() {
                    continue;
                }
                if let Some(EntityType::Insert(ins)) = doc.get_entity(h) {
                    let points = crate::pid::symbols::placed_ports(doc, ins);
                    if !points.get(j).is_some_and(|&pt| close(end.point, pt)) {
                        continue;
                    }
                } else {
                    let props = parse_props_map(&auth.props);
                    let control = is_control_valve(&endpoints[symbol].sppid_class, &props);
                    if !control && !crate::io::pid_convert::valve_properties::legacy_faces(&props) {
                        continue;
                    }
                    let Some(bbox) = props
                        .get("_bbox")
                        .and_then(|v| v.as_str())
                        .and_then(parse_quad_f64)
                    else {
                        continue;
                    };
                    let Some(ids) = props.get("_member_handles").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    let Some(faces) = Faces::read_faces(
                        doc,
                        ids.split(',')
                            .map(parse_handle)
                            .collect::<Option<Vec<_>>>()
                            .unwrap_or_default()
                            .into_iter(),
                        bbox,
                        control,
                    ) else {
                        continue;
                    };
                    let (pt, far) = if side == 0 {
                        (run.start, run.end)
                    } else {
                        (run.end, run.start)
                    };
                    if !faces.meets(j, pt, far, snap_tol) {
                        continue;
                    }
                }
                j
            } else if let Some(conn) = connectors.get(peer) {
                if owner.is_none_or(|r| conn.line_tag != r.line_tag)
                    || conn
                        .kind_of()
                        .is_none_or(|kind| kind.role() != auth.topology)
                {
                    continue;
                }
                0
            } else if matches!(
                endpoints[symbol].sppid_class.as_str(),
                "PIDNozzle" | "PIDProcessEquipment"
            ) {
                let Some(j) = auth.ports.split(',').position(|s| s == name) else {
                    continue;
                };
                if let Some(EntityType::Insert(ins)) = doc.get_entity(h) {
                    let points = crate::pid::symbols::placed_ports(doc, ins);
                    if !points.get(j).is_some_and(|&pt| close(end.point, pt)) {
                        continue;
                    }
                } else if endpoints[symbol].sppid_class != "PIDNozzle"
                    || !parse_props_map(&auth.props).contains_key("_reviewed_receiver")
                    || !endpoints[symbol]
                        .ports
                        .get(j)
                        .is_some_and(|&pt| close(end.point, pt))
                {
                    continue;
                }
                j
            } else {
                continue;
            };
            assigned.entry((symbol, port)).or_default().push((i, side));
        }
    }
    for ((symbol, port), uses) in assigned {
        if let [(i, side)] = uses.as_slice() {
            bindings[*i][*side] = EndBinding::Connected { symbol, port };
        }
    }
    bindings
}

/// Coalesce collinear pieces of one source stroke only when their shared
/// degree-two vertex is open on both sides. Keep every real split and port.
pub(super) fn rejoin_straight_runs(
    runs: &mut Vec<PipeRunInput>,
    sources: &mut Vec<Vec<Option<u64>>>,
    bindings: &mut Vec<[crate::io::pid_publish::relations::EndBinding; 2]>,
) {
    use crate::io::pid_publish::relations::EndBinding;
    type PointKey = (u64, u64);
    let point = |p: Pt| -> PointKey {
        let bits = |x: f64| if x == 0.0 { 0 } else { x.to_bits() };
        (bits(p.0), bits(p.1))
    };
    let mut incident = BTreeMap::<PointKey, Vec<(usize, usize)>>::new();
    for (index, run) in runs.iter().enumerate() {
        for (side, p) in [run.start, run.end].into_iter().enumerate() {
            incident.entry(point(p)).or_default().push((index, side));
        }
    }
    let mut removed = BTreeSet::new();
    for uses in incident.values() {
        let &[(a, sa), (b, sb)] = uses.as_slice() else {
            continue;
        };
        if a == b
            || removed.contains(&a)
            || removed.contains(&b)
            || sources[a] != sources[b]
            || !matches!(sources[a].as_slice(), [Some(_)])
            || runs[a].line_label.is_none()
            || runs[a].line_label != runs[b].line_label
            || !matches!(bindings[a][sa], EndBinding::Open)
            || !matches!(bindings[b][sb], EndBinding::Open)
        {
            continue;
        }
        let (
            EndBinding::Connected { symbol: left, .. },
            EndBinding::Connected { symbol: right, .. },
        ) = (bindings[a][1 - sa], bindings[b][1 - sb])
        else {
            continue;
        };
        if left == right {
            continue;
        }
        let ends = |i: usize| [runs[i].start, runs[i].end];
        let (p, joint, q) = (ends(a)[1 - sa], ends(a)[sa], ends(b)[1 - sb]);
        let (u, v) = (
            (joint.0 - p.0, joint.1 - p.1),
            (q.0 - joint.0, q.1 - joint.1),
        );
        let len = (q.0 - p.0).hypot(q.1 - p.1);
        if !len.is_finite()
            || u.0 * v.0 + u.1 * v.1 <= 0.0
            || (u.0 * v.1 - u.1 * v.0).abs() > 1e-6 * len
        {
            continue;
        }
        if sa == 0 {
            runs[a].start = q;
        } else {
            runs[a].end = q;
        }
        bindings[a][sa] = bindings[b][1 - sb];
        removed.insert(b);
    }
    for index in removed.into_iter().rev() {
        runs.remove(index);
        sources.remove(index);
        bindings.remove(index);
    }
}
