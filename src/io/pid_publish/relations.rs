//! Piping network, port, process-point, branch-point, and equipment-nozzle
//! synthesis (`L4-4` / `#126`).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::model::{ExportDrawing, ExportItem, ExportRelation};
use super::names::{parse_sppid_line_number, populate_item_tag_attributes};
use super::uid::{branch_point_uid, pipeline_uid, port_uid, process_point_uid, UidAllocator};

/// Symbol connection endpoints available for snapping pipe run ends.
#[derive(Debug, Clone)]
pub struct SymbolEndpointRef {
    pub symbol_uid: String,
    pub sppid_class: String,
    pub bbox: (f64, f64, f64, f64),
    pub ports: Vec<(f64, f64)>,
}

/// One traced pipe run segment to synthesize into SPPID piping objects & relations.
#[derive(Debug, Clone)]
pub struct PipeRunInput {
    pub start: (f64, f64),
    pub end: (f64, f64),
    pub line_label: Option<String>,
    pub graphic_oid: Option<u32>,
}

/// Counts of synthesized piping objects and relations.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PipingSynthesisStats {
    pub pipelines: usize,
    pub piping_connectors: usize,
    pub process_points: usize,
    pub piping_ports: usize,
    pub piping_branch_points: usize,
    pub equipment_nozzle_links: usize,
    pub endpoint_connections: usize,
}

fn can_own_piping_port(sppid_class: &str) -> bool {
    matches!(
        sppid_class,
        "PIDPipingComponent" | "PIDInlineInstrument" | "PIDNozzle" | "PIDProcessEquipment"
    )
}

fn is_equipment_class(sppid_class: &str) -> bool {
    matches!(
        sppid_class,
        "PIDProcessVessel"
            | "PIDMechanicalEquipment"
            | "PIDProcessEquipment"
            | "PIDHeatTransferEquipment"
    )
}

fn bbox_gap(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> f64 {
    let dx = if a.2 < b.0 {
        b.0 - a.2
    } else if b.2 < a.0 {
        a.0 - b.2
    } else {
        0.0
    };
    let dy = if a.3 < b.1 {
        b.1 - a.3
    } else if b.3 < a.1 {
        a.1 - b.3
    } else {
        0.0
    };
    dx.hypot(dy)
}

#[derive(Debug, Clone)]
enum SnappedTarget {
    BranchSymbol(String),
    PortSymbol { symbol_idx: usize, port_idx: usize },
    TeeCluster(usize),
}

// A stored, reciprocal link takes precedence over proximity. An explicitly
// open end may still meet a tee, but it must not pick a nearby valve.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) enum EndBinding {
    #[default]
    Infer,
    Open,
    Connected {
        symbol: usize,
        port: usize,
    },
}

/// Synthesize SPPID piping objects (`PIDPipeline`, `PIDPipingConnector`,
/// `PIDProcessPoint`, `PIDPipingPort`, `PIDPipingBranchPoint`) and relations
/// (`EquipmentComponentComposition`, `PipingConnectors`, `ProcessPointCollection`,
/// `PipingPortComposition`, `PipingEnd1Conn`, `PipingEnd2Conn`) into `dwg`.
pub fn synthesize_piping_network(
    dwg: &mut ExportDrawing,
    alloc: &mut UidAllocator,
    endpoints: &[SymbolEndpointRef],
    runs: &[PipeRunInput],
    snap_tol: f64,
) -> Result<PipingSynthesisStats, String> {
    synthesize_bound_network(dwg, alloc, endpoints, runs, snap_tol, None)
}

pub(crate) fn synthesize_bound_network(
    dwg: &mut ExportDrawing,
    alloc: &mut UidAllocator,
    endpoints: &[SymbolEndpointRef],
    runs: &[PipeRunInput],
    snap_tol: f64,
    bindings: Option<&[[EndBinding; 2]]>,
) -> Result<PipingSynthesisStats, String> {
    if bindings.is_some_and(|ends| ends.len() != runs.len()) {
        return Err("管段与端点记录数量不一致。".into());
    }
    let tol = snap_tol.max(1e-6);
    let mut stats = PipingSynthesisStats::default();

    // Ensure existing drawing items have their segmented tag attributes populated.
    for item in &mut dwg.items {
        populate_item_tag_attributes(item);
    }

    let existing_uids: BTreeSet<String> = dwg.items.iter().map(|i| i.uid.clone()).collect();
    let mut existing_rels: BTreeSet<(String, String, String)> = dwg
        .relations
        .iter()
        .map(|r| (r.def_uid.clone(), r.uid1.clone(), r.uid2.clone()))
        .collect();

    // 1. Link PIDNozzle -> nearest touching Equipment (`EquipmentComponentComposition`).
    let equip_indices: Vec<usize> = endpoints
        .iter()
        .enumerate()
        .filter(|(_, e)| is_equipment_class(&e.sppid_class))
        .map(|(idx, _)| idx)
        .collect();

    for ep in endpoints {
        if ep.sppid_class != "PIDNozzle" {
            continue;
        }
        if dwg
            .relations
            .iter()
            .any(|r| r.def_uid == "EquipmentComponentComposition" && r.uid1 == ep.symbol_uid)
        {
            continue;
        }
        // A short neck must face a connection point on the equipment.
        // Do not widen the search until it finds an arbitrary owner.
        let mut hosts = equip_indices.iter().filter_map(|&ei| {
            let eq = &endpoints[ei];
            let gap = bbox_gap(ep.bbox, eq.bbox);
            let (x0, y0, x1, y1) = ep.bbox;
            let aligned = eq.ports.iter().any(|&(x, y)| {
                let lateral = ((x0..=x1).contains(&x) && (y < y0 || y > y1))
                    || ((y0..=y1).contains(&y) && (x < x0 || x > x1));
                lateral && bbox_gap(ep.bbox, (x, y, x, y)) <= tol * 18.0
            });
            (gap <= tol || (gap <= tol * 18.0 && aligned)).then_some(eq.symbol_uid.as_str())
        });
        if let (Some(eq_uid), None) = (hosts.next(), hosts.next()) {
            let key = (
                "EquipmentComponentComposition".to_string(),
                ep.symbol_uid.clone(),
                eq_uid.to_string(),
            );
            if existing_rels.insert(key) {
                dwg.relations.push(ExportRelation {
                    def_uid: "EquipmentComponentComposition".to_string(),
                    uid1: ep.symbol_uid.clone(),
                    uid2: eq_uid.to_string(),
                    order_value: None,
                });
                stats.equipment_nozzle_links += 1;
            }
        }
    }

    // 2. Create `PIDPipeline`, `PIDPipingConnector`, and `PIDProcessPoint` items.
    let mut pipeline_by_name: BTreeMap<String, String> = BTreeMap::new();
    for item in &dwg.items {
        if item.class == "PIDPipeline" {
            if let Some(n) = &item.name {
                pipeline_by_name.insert(n.clone(), item.uid.clone());
            }
        }
    }

    let mut conn_uids: Vec<String> = Vec::with_capacity(runs.len());
    let mut conn_diameters: Vec<Option<String>> = Vec::with_capacity(runs.len());
    let mut conn_mat_classes: Vec<Option<String>> = Vec::with_capacity(runs.len());

    for (ri, run) in runs.iter().enumerate() {
        let conn_uid = alloc.alloc_primary_uid(
            None,
            &format!(
                "pipe_conn:{ri}:{:.3},{:.3}->{:.3},{:.3}",
                run.start.0, run.start.1, run.end.0, run.end.1
            ),
        );
        let parsed = run.line_label.as_deref().and_then(parse_sppid_line_number);

        let mut attrs: BTreeMap<(String, String), String> = BTreeMap::new();
        let conn_name = if let Some(ref pl) = parsed {
            let p_name = pl.pipeline_name();
            let p_uid = match pipeline_by_name.get(&p_name) {
                Some(u) => u.clone(),
                None => {
                    let u = pipeline_uid(&dwg.plant, &p_name);
                    if !existing_uids.contains(&u) {
                        dwg.items.push(ExportItem {
                            uid: u.clone(),
                            class: "PIDPipeline".to_string(),
                            name: Some(p_name.clone()),
                            ..Default::default()
                        });
                        stats.pipelines += 1;
                    }
                    pipeline_by_name.insert(p_name.clone(), u.clone());
                    u
                }
            };

            let rel_key = (
                "PipingConnectors".to_string(),
                conn_uid.clone(),
                p_uid.clone(),
            );
            if existing_rels.insert(rel_key) {
                dwg.relations.push(ExportRelation {
                    def_uid: "PipingConnectors".to_string(),
                    uid1: conn_uid.clone(),
                    uid2: p_uid,
                    order_value: None,
                });
            }

            attrs.insert(
                (
                    "IPipingConnector".to_string(),
                    "PipingConnectorType".to_string(),
                ),
                "@EE690".to_string(),
            );
            attrs.insert(
                (
                    "IPipeCrossSectionItem".to_string(),
                    "NominalDiameter".to_string(),
                ),
                pl.nominal_diameter_attr.clone(),
            );
            attrs.insert(
                (
                    "IPipingSpecifiedItem".to_string(),
                    "PipingMaterialsClass".to_string(),
                ),
                pl.materials_class.clone(),
            );
            attrs.insert(
                (
                    "INamedPipingConnector".to_string(),
                    "PipingConnectorSeqNo".to_string(),
                ),
                pl.seq_no.clone(),
            );
            if let Some(ref ins) = pl.insulation {
                attrs.insert(
                    ("IInsulatedItem".to_string(), "InsulSpec".to_string()),
                    ins.clone(),
                );
            }
            conn_diameters.push(Some(pl.nominal_diameter_attr.clone()));
            conn_mat_classes.push(Some(pl.materials_class.clone()));
            Some(pl.connector_name())
        } else {
            conn_diameters.push(None);
            conn_mat_classes.push(None);
            None
        };

        let graphic_oids = run.graphic_oid.into_iter().collect();
        dwg.items.push(ExportItem {
            uid: conn_uid.clone(),
            class: "PIDPipingConnector".to_string(),
            name: conn_name,
            graphic_oids,
            attributes: attrs,
            ..Default::default()
        });
        stats.piping_connectors += 1;

        let ppt_uid = process_point_uid(&conn_uid)?;
        dwg.items.push(ExportItem {
            uid: ppt_uid.clone(),
            class: "PIDProcessPoint".to_string(),
            ..Default::default()
        });
        stats.process_points += 1;

        dwg.relations.push(ExportRelation {
            def_uid: "ProcessPointCollection".to_string(),
            uid1: ppt_uid,
            uid2: conn_uid.clone(),
            order_value: None,
        });

        conn_uids.push(conn_uid);
    }

    // 3. Snap run endpoints to symbol ports (`PIDPipingPort` / `PIDBranchPoint`) or tee clusters (`PIDPipingBranchPoint`).
    let snap_symbol = |pt: (f64, f64)| -> Option<SnappedTarget> {
        let mut best: Option<(f64, usize, usize)> = None;
        let mut tied = false;
        for (si, ep) in endpoints.iter().enumerate() {
            let branch = ep.sppid_class == "PIDBranchPoint";
            if !branch && !can_own_piping_port(&ep.sppid_class) {
                continue;
            }
            for (pi, &sp) in ep.ports.iter().enumerate() {
                let distance = (pt.0 - sp.0).hypot(pt.1 - sp.1);
                if !distance.is_finite() || distance > tol {
                    continue;
                }
                let slot = if branch { 0 } else { pi };
                match best {
                    Some((old, s, p)) if (old - distance).abs() <= 1e-8 => {
                        tied |= (s, p) != (si, slot);
                    }
                    Some((old, _, _)) if old < distance => (),
                    _ => {
                        best = Some((distance, si, slot));
                        tied = false;
                    }
                }
            }
        }
        let (_, symbol_idx, port_idx) = best.filter(|_| !tied)?;
        let ep = &endpoints[symbol_idx];
        if ep.sppid_class == "PIDBranchPoint" {
            Some(SnappedTarget::BranchSymbol(ep.symbol_uid.clone()))
        } else {
            Some(SnappedTarget::PortSymbol {
                symbol_idx,
                port_idx,
            })
        }
    };

    let resolve =
        |i: usize, side: usize, pt| match bindings.map_or(EndBinding::Infer, |b| b[i][side]) {
            EndBinding::Infer => snap_symbol(pt),
            EndBinding::Open => None,
            EndBinding::Connected { symbol, port } => {
                let ep = endpoints.get(symbol)?;
                if ep.sppid_class == "PIDBranchPoint" {
                    Some(SnappedTarget::BranchSymbol(ep.symbol_uid.clone()))
                } else if can_own_piping_port(&ep.sppid_class) {
                    Some(SnappedTarget::PortSymbol {
                        symbol_idx: symbol,
                        port_idx: port,
                    })
                } else {
                    None
                }
            }
        };
    let mut end1_targets: Vec<_> = runs
        .iter()
        .enumerate()
        .map(|(i, r)| resolve(i, 0, r.start))
        .collect();
    let mut end2_targets: Vec<_> = runs
        .iter()
        .enumerate()
        .map(|(i, r)| resolve(i, 1, r.end))
        .collect();

    // A single off-page symbol can accept distinct arms, but cannot be both
    // terminals of a pipe. Compare actual port coordinates, never the label box.
    for (i, run) in runs.iter().enumerate() {
        let (Some(SnappedTarget::BranchSymbol(a)), Some(SnappedTarget::BranchSymbol(b))) =
            (&end1_targets[i], &end2_targets[i])
        else {
            continue;
        };
        if a != b {
            continue;
        }
        let fixed = |side: usize| {
            bindings.is_some_and(|rows| matches!(rows[i][side], EndBinding::Connected { .. }))
        };
        let nearest = |pt: (f64, f64)| {
            endpoints
                .iter()
                .filter(|ep| ep.symbol_uid == *a)
                .flat_map(|ep| &ep.ports)
                .map(|p| (p.0 - pt.0).hypot(p.1 - pt.1))
                .filter(|d| d.is_finite())
                .fold(f64::INFINITY, f64::min)
        };
        let keep = match (fixed(0), fixed(1)) {
            (true, false) => Some(0),
            (false, true) => Some(1),
            (true, true) => None,
            (false, false) => {
                let (left, right) = (nearest(run.start), nearest(run.end));
                if left + 1e-8 < right {
                    Some(0)
                } else if right + 1e-8 < left {
                    Some(1)
                } else {
                    None
                }
            }
        };
        if keep != Some(0) {
            end1_targets[i] = None;
        }
        if keep != Some(1) {
            end2_targets[i] = None;
        }
    }

    // Do not publish a second reference to an already claimed logical port.
    let mut claims = BTreeMap::new();
    for target in end1_targets.iter().chain(&end2_targets).flatten() {
        if let SnappedTarget::PortSymbol {
            symbol_idx,
            port_idx,
        } = target
        {
            *claims.entry((*symbol_idx, *port_idx)).or_insert(0usize) += 1;
        }
    }
    for target in end1_targets.iter_mut().chain(&mut end2_targets) {
        if let Some(SnappedTarget::PortSymbol {
            symbol_idx,
            port_idx,
        }) = target
        {
            if claims[&(*symbol_idx, *port_idx)] != 1 {
                *target = None;
            }
        }
    }

    // Cluster unsnapped run endpoints to detect 3-way (or more) pipe junctions (`PIDPipingBranchPoint`).
    #[derive(Clone, Copy)]
    struct FreeEnd {
        run_idx: usize,
        is_end2: bool,
        pt: (f64, f64),
    }

    let mut free_ends: Vec<FreeEnd> = Vec::new();
    for (ri, run) in runs.iter().enumerate() {
        if end1_targets[ri].is_none() {
            free_ends.push(FreeEnd {
                run_idx: ri,
                is_end2: false,
                pt: run.start,
            });
        }
        if end2_targets[ri].is_none() {
            free_ends.push(FreeEnd {
                run_idx: ri,
                is_end2: true,
                pt: run.end,
            });
        }
    }

    let mut visited = vec![false; free_ends.len()];
    let mut tee_uids: Vec<String> = Vec::new();
    let mut bpt_owner_used: BTreeSet<usize> = BTreeSet::new();

    for i in 0..free_ends.len() {
        if visited[i] {
            continue;
        }
        let anchor = free_ends[i].pt;
        let mut members = vec![i];
        visited[i] = true;
        for j in (i + 1)..free_ends.len() {
            if !visited[j]
                && (free_ends[j].pt.0 - anchor.0).hypot(free_ends[j].pt.1 - anchor.1) <= tol
            {
                visited[j] = true;
                members.push(j);
            }
        }
        // Distinct runs meeting at this junction
        let distinct_runs: BTreeSet<usize> =
            members.iter().map(|&m| free_ends[m].run_idx).collect();
        // Crossings, repeated rays and short self-loops do not establish a tee.
        if distinct_runs.len() != 3 || members.len() != 3 {
            continue;
        }
        let mut directions = Vec::<(f64, f64)>::new();
        let distinct_arms = members.iter().all(|&m| {
            let end = &free_ends[m];
            let run = &runs[end.run_idx];
            let far = if end.is_end2 { run.start } else { run.end };
            let (x, y) = (far.0 - end.pt.0, far.1 - end.pt.1);
            let length = x.hypot(y);
            if !length.is_finite() || length <= tol {
                return false;
            }
            let ray = (x / length, y / length);
            if directions
                .iter()
                .any(|d| d.0 * ray.0 + d.1 * ray.1 > 0.9999)
            {
                return false;
            }
            directions.push(ray);
            true
        });
        if distinct_arms {
            let owner_ri = distinct_runs
                .iter()
                .copied()
                .find(|ri| !bpt_owner_used.contains(ri));
            let bpt_uid = if let Some(ri) = owner_ri {
                bpt_owner_used.insert(ri);
                branch_point_uid(&conn_uids[ri])?
            } else {
                let aux = alloc
                    .alloc_primary_uid(None, &format!("tee_owner:{:.3},{:.3}", anchor.0, anchor.1));
                branch_point_uid(&aux)?
            };

            dwg.items.push(ExportItem {
                uid: bpt_uid.clone(),
                class: "PIDPipingBranchPoint".to_string(),
                ..Default::default()
            });
            stats.piping_branch_points += 1;

            let cluster_id = tee_uids.len();
            tee_uids.push(bpt_uid);
            for &m in &members {
                let fe = free_ends[m];
                if fe.is_end2 {
                    end2_targets[fe.run_idx] = Some(SnappedTarget::TeeCluster(cluster_id));
                } else {
                    end1_targets[fe.run_idx] = Some(SnappedTarget::TeeCluster(cluster_id));
                }
            }
        }
    }

    // Materialize `PIDPipingPort` items on demand (1-indexed port numbers per symbol).
    let mut created_ports: BTreeMap<(usize, usize), String> = BTreeMap::new();
    let mut next_port_num: BTreeMap<usize, u32> = BTreeMap::new();

    let mut resolve_target_uid = |target: &SnappedTarget,
                                  diam: Option<&str>,
                                  mat_class: Option<&str>,
                                  dwg: &mut ExportDrawing,
                                  stats: &mut PipingSynthesisStats|
     -> Result<String, String> {
        match target {
            SnappedTarget::BranchSymbol(uid) => Ok(uid.clone()),
            SnappedTarget::TeeCluster(cid) => Ok(tee_uids[*cid].clone()),
            SnappedTarget::PortSymbol {
                symbol_idx,
                port_idx,
            } => {
                if endpoints[*symbol_idx].sppid_class == "PIDNozzle"
                    && (diam.is_some() || mat_class.is_some())
                {
                    let noz_uid = &endpoints[*symbol_idx].symbol_uid;
                    if let Some(noz_item) = dwg.items.iter_mut().find(|it| &it.uid == noz_uid) {
                        if let Some(nd) = diam.filter(|s| !s.is_empty()) {
                            noz_item
                                .attributes
                                .entry((
                                    "IPipeCrossSectionItem".to_string(),
                                    "NominalDiameter".to_string(),
                                ))
                                .or_insert_with(|| nd.to_string());
                        }
                        if let Some(mc) = mat_class.filter(|s| !s.is_empty()) {
                            noz_item
                                .attributes
                                .entry((
                                    "IPipingSpecifiedItem".to_string(),
                                    "PipingMaterialsClass".to_string(),
                                ))
                                .or_insert_with(|| mc.to_string());
                        }
                    }
                }
                if let Some(existing) = created_ports.get(&(*symbol_idx, *port_idx)) {
                    return Ok(existing.clone());
                }
                let ep = &endpoints[*symbol_idx];
                let pnum = if (bindings.is_some() && ep.ports.is_empty())
                    || (ep.ports.len() == 2
                        && matches!(
                            ep.sppid_class.as_str(),
                            "PIDPipingComponent" | "PIDInlineInstrument"
                        )) {
                    // A single linked face keeps its original ordinal as well.
                    (*port_idx + 1) as u32
                } else {
                    let slot = next_port_num.entry(*symbol_idx).or_insert(1);
                    let current = *slot;
                    *slot = slot.saturating_add(1);
                    current
                };
                let owner_uid = &endpoints[*symbol_idx].symbol_uid;
                let p_uid = port_uid(owner_uid, pnum)?;
                let mut p_attrs = BTreeMap::new();
                if let Some(nd) = diam {
                    p_attrs.insert(
                        (
                            "IPipeCrossSectionItem".to_string(),
                            "NominalDiameter".to_string(),
                        ),
                        nd.to_string(),
                    );
                }
                dwg.items.push(ExportItem {
                    uid: p_uid.clone(),
                    class: "PIDPipingPort".to_string(),
                    name: Some(pnum.to_string()),
                    attributes: p_attrs,
                    ..Default::default()
                });
                dwg.relations.push(ExportRelation {
                    def_uid: "PipingPortComposition".to_string(),
                    uid1: p_uid.clone(),
                    uid2: owner_uid.clone(),
                    order_value: None,
                });
                stats.piping_ports += 1;
                created_ports.insert((*symbol_idx, *port_idx), p_uid.clone());
                Ok(p_uid)
            }
        }
    };

    for ri in 0..runs.len() {
        let diam = conn_diameters[ri].as_deref();
        let mat_class = conn_mat_classes[ri].as_deref();
        if let Some(ref t1) = end1_targets[ri] {
            let u1 = resolve_target_uid(t1, diam, mat_class, dwg, &mut stats)?;
            let key = (
                "PipingEnd1Conn".to_string(),
                u1.clone(),
                conn_uids[ri].clone(),
            );
            if existing_rels.insert(key) {
                dwg.relations.push(ExportRelation {
                    def_uid: "PipingEnd1Conn".to_string(),
                    uid1: u1,
                    uid2: conn_uids[ri].clone(),
                    order_value: None,
                });
                stats.endpoint_connections += 1;
            }
        }
        if let Some(ref t2) = end2_targets[ri] {
            let u1 = resolve_target_uid(t2, diam, mat_class, dwg, &mut stats)?;
            let key = (
                "PipingEnd2Conn".to_string(),
                u1.clone(),
                conn_uids[ri].clone(),
            );
            if existing_rels.insert(key) {
                dwg.relations.push(ExportRelation {
                    def_uid: "PipingEnd2Conn".to_string(),
                    uid1: u1,
                    uid2: conn_uids[ri].clone(),
                    order_value: None,
                });
                stats.endpoint_connections += 1;
            }
        }
    }

    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::pid_publish::export_drawing_bundle;
    use crate::io::pid_publish_check::{
        check_publish_xml_bytes, default_publish_spec, CheckOptions, PublishXmlKind,
    };

    fn candidate(class: &str, uid: &str, x: f64, y: f64) -> SymbolEndpointRef {
        SymbolEndpointRef {
            symbol_uid: uid.into(),
            sppid_class: class.into(),
            bbox: (x - 0.5, y - 0.5, x + 0.5, y + 0.5),
            ports: vec![(x, y)],
        }
    }

    fn run(a: (f64, f64), b: (f64, f64)) -> PipeRunInput {
        PipeRunInput {
            start: a,
            end: b,
            line_label: None,
            graphic_oid: None,
        }
    }

    fn trial(symbols: &[SymbolEndpointRef], lines: &[PipeRunInput]) -> PipingSynthesisStats {
        let mut alloc = UidAllocator::new("P01", "TOPO");
        let mut drawing = ExportDrawing::new("P01", alloc.alloc_primary_uid(None, "doc"), "TOPO");
        for ep in symbols {
            drawing.items.push(ExportItem {
                class: ep.sppid_class.clone(),
                uid: ep.symbol_uid.clone(),
                ..Default::default()
            });
        }
        synthesize_piping_network(&mut drawing, &mut alloc, symbols, lines, 1.).unwrap()
    }

    #[test]
    fn recovery_nozzle_requires_unique_local_equipment() {
        let port = candidate("PIDNozzle", &"A".repeat(32), 0., 0.);
        let left = candidate("PIDProcessVessel", &"B".repeat(32), -1., 0.);
        let right = candidate("PIDMechanicalEquipment", &"C".repeat(32), 1., 0.);
        let far = candidate("PIDProcessVessel", &"D".repeat(32), 100., 0.);
        assert_eq!(
            trial(&[port.clone(), left.clone()], &[]).equipment_nozzle_links,
            1
        );
        assert_eq!(trial(&[port.clone(), far], &[]).equipment_nozzle_links, 0);
        assert_eq!(
            trial(&[port.clone(), right.clone(), left.clone()], &[]).equipment_nozzle_links,
            0
        );
        assert_eq!(trial(&[port, left, right], &[]).equipment_nozzle_links, 0);
    }

    #[test]
    fn recovery_no_invented_valve_peer_on_tie_reuse_or_self_loop() {
        let a = candidate("PIDPipingComponent", &"A".repeat(32), 0., 0.);
        let b = candidate("PIDPipingComponent", &"B".repeat(32), 0., 0.);
        let left = run((-5., 0.), (0., 0.));
        let right = run((0., 0.), (5., 0.));
        assert_eq!(
            trial(&[a.clone(), b.clone()], std::slice::from_ref(&left)).endpoint_connections,
            0
        );
        assert_eq!(
            trial(&[b, a.clone()], std::slice::from_ref(&left)).endpoint_connections,
            0
        );
        assert_eq!(
            trial(std::slice::from_ref(&a), &[left, right]).endpoint_connections,
            0
        );
        assert_eq!(
            trial(&[a], &[run((-0.2, 0.), (0.2, 0.))]).endpoint_connections,
            0
        );
    }

    #[test]
    fn branch_symbol_does_not_absorb_both_ends_of_one_short_pipe() {
        let branch = SymbolEndpointRef {
            symbol_uid: "B".into(),
            sppid_class: "PIDBranchPoint".into(),
            ports: vec![(0., 0.)],
            bbox: (0., 0., 0., 0.),
        };
        for (a, b, side) in [
            ((0., 0.), (1.51, 0.), "PipingEnd1Conn"),
            ((1.51, 0.), (0., 0.), "PipingEnd2Conn"),
        ] {
            let mut alloc = UidAllocator::new("P01", "SHORT");
            let mut drawing =
                ExportDrawing::new("P01", alloc.alloc_primary_uid(None, "doc"), "SHORT");
            let stats = synthesize_piping_network(
                &mut drawing,
                &mut alloc,
                std::slice::from_ref(&branch),
                &[run(a, b)],
                1.8,
            )
            .unwrap();
            let target: Vec<_> = drawing.relations.iter().filter(|r| r.uid1 == "B").collect();
            assert_eq!(stats.endpoint_connections, 1);
            assert_eq!(target.len(), 1);
            assert_eq!(target[0].def_uid, side);
        }
    }

    #[test]
    fn ambiguous_branch_ends_do_not_depend_on_order_or_block_other_arms() {
        let branch = candidate("PIDBranchPoint", "B", 0., 0.);
        let pipes = [
            run((-0.5, 0.), (0.5, 0.)),
            run((0., 0.), (0., 10.)),
            run((-7., 0.), (0., 0.)),
        ];
        assert_eq!(trial(&[branch], &pipes).endpoint_connections, 2);
    }

    #[test]
    fn stored_branch_outranks_parallel_geometric_claims() {
        let branch = candidate("PIDBranchPoint", "B", 0., 0.);
        let mut alloc = UidAllocator::new("P01", "OPC");
        let mut drawing = ExportDrawing::new("P01", alloc.alloc_primary_uid(None, "doc"), "OPC");
        let stored = EndBinding::Connected { symbol: 0, port: 0 };
        let stats = synthesize_bound_network(
            &mut drawing,
            &mut alloc,
            &[branch],
            &[run((0., 0.), (1., 0.)), run((0., 1.), (0., 0.))],
            1.8,
            Some(&[[EndBinding::Infer, stored], [stored, stored]]),
        )
        .unwrap();
        assert_eq!(stats.endpoint_connections, 1);
        assert!(drawing
            .relations
            .iter()
            .any(|r| r.def_uid == "PipingEnd2Conn" && r.uid1 == "B"));
    }

    #[test]
    fn ordered_faces_not_encounter_order_determine_port_names() {
        let mut valve = candidate("PIDPipingComponent", &"C".repeat(32), 0., 0.);
        valve.ports = vec![(-2., 0.), (2., 0.)];
        let mut alloc = UidAllocator::new("P01", "ORDER");
        let mut drawing = ExportDrawing::new("P01", alloc.alloc_primary_uid(None, "doc"), "ORDER");
        let pipe = run((20., 0.), (2., 0.));
        synthesize_piping_network(&mut drawing, &mut alloc, &[valve], &[pipe], 1.).unwrap();
        let port = drawing
            .items
            .iter()
            .find(|item| item.class == "PIDPipingPort")
            .unwrap();
        assert_eq!(port.name.as_deref(), Some("2"));
    }

    #[test]
    fn recovery_short_side_branch_does_not_consume_its_far_end() {
        let mut alloc = UidAllocator::new("P01", "SHORT");
        let mut drawing = ExportDrawing::new("P01", alloc.alloc_primary_uid(None, "doc"), "SHORT");
        let left = run((-9., 0.), (0., 0.));
        let right = run((0., 0.), (9., 0.));
        let short = run((0., 0.), (0., 2.63));
        let lines = [left, right, short];
        let stats = synthesize_bound_network(
            &mut drawing,
            &mut alloc,
            &[],
            &lines,
            1.8,
            Some(&[[EndBinding::Open; 2]; 3]),
        )
        .unwrap();
        assert_eq!(stats.piping_branch_points, 1);
        assert_eq!(stats.endpoint_connections, 3);
        let crossing = run((0., -8.), (0., 0.));
        let [l, r, v] = lines;
        assert_eq!(trial(&[], &[l, r, v, crossing]).piping_branch_points, 0);
    }

    #[test]
    fn recovery_junction_needs_three_distinct_arms() {
        let l = run((-9., 0.), (0., 0.));
        let r = run((0., 0.), (9., 0.));
        let v = run((0., 0.), (0., 8.));
        assert_eq!(
            trial(&[], &[l.clone(), r.clone(), v]).piping_branch_points,
            1
        );
        assert_eq!(
            trial(&[], &[l.clone(), r.clone(), r]).piping_branch_points,
            0
        );
        assert_eq!(
            trial(
                &[],
                &[l, run((0., 0.), (0.25, 0.)), run((0., 0.), (0., 10.))]
            )
            .piping_branch_points,
            0
        );
    }

    #[test]
    fn synthesizes_pipelines_connectors_ports_tees_nozzles_and_passes_strict_validator() {
        let mut alloc = UidAllocator::new("P01", "DWG-REL-TEST");
        let doc_uid = alloc.alloc_primary_uid(None, "drawing:DWG-REL-TEST");
        let mut dwg = ExportDrawing::new("P01", &doc_uid, "DWG-REL-TEST");

        let vessel_uid = alloc.alloc_primary_uid(None, "eq:V-02019");
        let nozzle_uid = alloc.alloc_primary_uid(None, "noz:N1");
        let valve_uid = alloc.alloc_primary_uid(None, "val:BV0201901");
        let opc_uid = alloc.alloc_primary_uid(None, "opc:1");

        dwg.items.push(ExportItem {
            uid: vessel_uid.clone(),
            class: "PIDProcessVessel".to_string(),
            name: Some("V-02019".to_string()),
            graphic_oids: vec![alloc.alloc_graphic_oid(None)],
            ..Default::default()
        });
        dwg.items.push(ExportItem {
            uid: nozzle_uid.clone(),
            class: "PIDNozzle".to_string(),
            graphic_oids: vec![alloc.alloc_graphic_oid(None)],
            ..Default::default()
        });
        dwg.items.push(ExportItem {
            uid: valve_uid.clone(),
            class: "PIDPipingComponent".to_string(),
            name: Some("BV0201901".to_string()),
            graphic_oids: vec![alloc.alloc_graphic_oid(None)],
            ..Default::default()
        });
        dwg.items.push(ExportItem {
            uid: opc_uid.clone(),
            class: "PIDBranchPoint".to_string(),
            graphic_oids: vec![alloc.alloc_graphic_oid(None)],
            ..Default::default()
        });

        let endpoints = vec![
            SymbolEndpointRef {
                symbol_uid: vessel_uid,
                sppid_class: "PIDProcessVessel".to_string(),
                bbox: (0.0, 90.0, 20.0, 110.0),
                ports: vec![(20.0, 100.0)],
            },
            SymbolEndpointRef {
                symbol_uid: nozzle_uid,
                sppid_class: "PIDNozzle".to_string(),
                bbox: (19.0, 99.0, 23.0, 101.0),
                ports: vec![(23.0, 100.0)],
            },
            SymbolEndpointRef {
                symbol_uid: valve_uid,
                sppid_class: "PIDPipingComponent".to_string(),
                bbox: (48.0, 98.0, 52.0, 102.0),
                ports: vec![(48.0, 100.0), (52.0, 100.0)],
            },
            SymbolEndpointRef {
                symbol_uid: opc_uid,
                sppid_class: "PIDBranchPoint".to_string(),
                bbox: (99.0, 98.0, 105.0, 102.0),
                ports: vec![(100.0, 100.0)],
            },
        ];

        let runs = vec![
            PipeRunInput {
                start: (23.0, 100.0),
                end: (48.0, 100.0),
                line_label: Some("25-CI-0201505-B9-EH40".to_string()),
                graphic_oid: Some(alloc.alloc_graphic_oid(None)),
            },
            PipeRunInput {
                start: (52.0, 100.0),
                end: (75.0, 100.0),
                line_label: Some("25-CI-0201505-B9-EH40".to_string()),
                graphic_oid: Some(alloc.alloc_graphic_oid(None)),
            },
            PipeRunInput {
                start: (75.0, 100.0),
                end: (100.0, 100.0),
                line_label: Some("25-CI-0201505-B9-EH40".to_string()),
                graphic_oid: Some(alloc.alloc_graphic_oid(None)),
            },
            PipeRunInput {
                start: (75.0, 100.0),
                end: (75.0, 140.0),
                line_label: Some("15-CI-0201506-B9-".to_string()),
                graphic_oid: Some(alloc.alloc_graphic_oid(None)),
            },
        ];

        let stats =
            synthesize_piping_network(&mut dwg, &mut alloc, &endpoints, &runs, 1.5).unwrap();
        assert_eq!(stats.pipelines, 2);
        assert_eq!(stats.piping_connectors, 4);
        assert_eq!(stats.process_points, 4);
        assert_eq!(stats.piping_ports, 3);
        assert_eq!(stats.piping_branch_points, 1);
        assert_eq!(stats.equipment_nozzle_links, 1);
        assert!(stats.endpoint_connections >= 6);

        let bundle = export_drawing_bundle(&dwg).unwrap();
        let spec = default_publish_spec();
        let opts = CheckOptions {
            expected_plant: Some("P01".to_string()),
            ..Default::default()
        };
        let vd = check_publish_xml_bytes(
            "synth_Data.xml",
            PublishXmlKind::Data,
            &bundle.data_xml,
            spec,
            &opts,
        );
        let vm = check_publish_xml_bytes(
            "synth_Meta.xml",
            PublishXmlKind::Meta,
            &bundle.meta_xml,
            spec,
            &opts,
        );
        assert!(vd.is_empty(), "Data violations: {vd:?}");
        assert!(vm.is_empty(), "Meta violations: {vm:?}");
    }

    #[test]
    fn links_nozzle_across_neck_stub_and_inherits_connected_pipe_spec() {
        let mut alloc = UidAllocator::new("P01", "DWG-NOZ-SPEC");
        let doc_uid = alloc.alloc_primary_uid(None, "drawing:DWG-NOZ-SPEC");
        let mut dwg = ExportDrawing::new("P01", &doc_uid, "DWG-NOZ-SPEC");

        let vessel_uid = alloc.alloc_primary_uid(None, "eq:V-02021");
        let nozzle_uid = alloc.alloc_primary_uid(None, "noz:N1");

        dwg.items.push(ExportItem {
            uid: vessel_uid.clone(),
            class: "PIDProcessVessel".to_string(),
            name: Some("V-02021".to_string()),
            graphic_oids: vec![alloc.alloc_graphic_oid(None)],
            ..Default::default()
        });
        dwg.items.push(ExportItem {
            uid: nozzle_uid.clone(),
            class: "PIDNozzle".to_string(),
            graphic_oids: vec![alloc.alloc_graphic_oid(None)],
            ..Default::default()
        });

        // Nozzle sits 18 mm outside the vessel shell (on a nozzle neck stub)
        let endpoints = vec![
            SymbolEndpointRef {
                symbol_uid: vessel_uid,
                sppid_class: "PIDProcessVessel".to_string(),
                bbox: (200.0, 300.0, 260.0, 440.0),
                ports: vec![(260.0, 410.0)],
            },
            SymbolEndpointRef {
                symbol_uid: nozzle_uid.clone(),
                sppid_class: "PIDNozzle".to_string(),
                bbox: (278.0, 408.0, 282.0, 412.0),
                ports: vec![(282.0, 410.0)],
            },
        ];
        let runs = vec![PipeRunInput {
            start: (282.0, 410.0),
            end: (340.0, 410.0),
            line_label: Some("50-PG-0202101-B9-".to_string()),
            graphic_oid: Some(alloc.alloc_graphic_oid(None)),
        }];

        let stats =
            synthesize_piping_network(&mut dwg, &mut alloc, &endpoints, &runs, 1.8).unwrap();
        assert_eq!(stats.equipment_nozzle_links, 1);

        let noz_item = dwg
            .items
            .iter()
            .find(|i| i.uid == nozzle_uid)
            .expect("nozzle item");
        assert_eq!(
            noz_item
                .attributes
                .get(&(
                    "IPipeCrossSectionItem".to_string(),
                    "NominalDiameter".to_string()
                ))
                .map(String::as_str),
            Some("50 mm")
        );
        assert_eq!(
            noz_item
                .attributes
                .get(&(
                    "IPipingSpecifiedItem".to_string(),
                    "PipingMaterialsClass".to_string()
                ))
                .map(String::as_str),
            Some("B9")
        );
    }
}
