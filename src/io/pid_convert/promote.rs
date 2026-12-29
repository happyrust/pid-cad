//! Zero-conflict `PID_AUTHOR` promotion, `TopologyTable` synchronization,
//! post-edit cleanup, and save-back-to-`.pid` engine (`L2-1 M1..M5` / `L2-5` /
//! `L2-6` / `L2-7` / `L6-2` / `#134`).

use std::collections::{BTreeMap, BTreeSet};
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

use document::xdata::XDataValue;
use document::{Document, EntityType, Handle};
use serde::{Deserialize, Serialize};

use super::class_map::default_legend_class_map;
#[cfg(not(target_arch = "wasm32"))]
use super::export::{
    apply_configured_external_props, compute_representation_uid_map, load_configured_seed,
    pick_seed_style_ids, resolve_effective_class_map, verify_dual_bundle, DualConvertBundle,
};
use super::export::{ConvertOptions, ConvertSheetReport, PipeNetworkCensus};
#[cfg(not(target_arch = "wasm32"))]
use super::loose::{carry_loose, oid_room, Frame, LooseCensus, LooseStrokes, SheetBorder, Stroke};
use super::recognize::{recognise_sppid_sheet, ConfidenceSummary, ConfidenceTier, TitleBlockInfo};
#[cfg(not(target_arch = "wasm32"))]
use super::sheet_layout::{
    LabelWriter, Lettering, PlacedLabel, SheetLayout, SourcePaper, SymbolPlacer,
};
use crate::io::pid_legend::guess_units_per_mm;
use crate::io::pid_publish::{
    default_class_map, export_drawing_bundle_with_map, parse_sppid_line_number, pipeline_uid,
    populate_item_tag_attributes, ExportDrawing, ExportItem, PipeRunInput, SymbolEndpointRef,
    UidAllocator, VariantResolutionSummary,
};
use crate::io::PID_SEMANTICS_XDATA_APP;
use crate::pid::persist::PidAuthor;
use crate::pid::topology::{
    handle_text, parse_handle, ConnectorKind, ConnectorRecord, FittingRecord, SegmentEnd,
    TopologyTable, ROLE_CONNECTOR_IN, ROLE_CONNECTOR_OUT, ROLE_FITTING, ROLE_PIPE_SEGMENT,
    TYPE_PIPE_SEGMENT, VALVE_PORT_NAMES,
};

/// Summary of promoting recognized or imported P&ID entities onto `PID_AUTHOR` (`M1` / `M2` / `L2-6`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromoteReport {
    pub newly_promoted: usize,
    pub updated_in_place: usize,
    pub manual_tags_preserved: usize,
    pub pipe_lines_promoted: usize,
    pub pipe_runs_promoted: usize,
    pub pipe_segments_promoted: usize,
    pub fittings_promoted: usize,
    pub connectors_promoted: usize,
    pub unmapped_classes: BTreeMap<String, usize>,
}

/// Summary of synchronizing `PID_AUTHOR` and `TopologyTable` after CAD edits (`L2-4` / `L2-5`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorSyncReport {
    pub pruned_records: usize,
    pub cleared_dangling_peers: usize,
    pub updated_moved_endpoints: usize,
    pub duplicated_tags: usize,
}

pub(super) fn is_pipe_owner(auth: &PidAuthor) -> bool {
    matches!(
        auth.topology.as_str(),
        crate::pid::topology::ROLE_PIPE_LINE | crate::pid::topology::ROLE_PIPE_RUN
    ) && parse_props_map(&auth.props)
        .get("_source")
        .and_then(|v| v.as_str())
        == Some("convert:pipe-owner")
}

/// Sheet-level three-tier confidence and review status of `PID_AUTHOR` entities (`L3-7` / `#136`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorReviewStats {
    pub high: usize,
    pub medium: usize,
    pub low: usize,
    pub confirmed: usize,
    pub manual_tags: usize,
    pub duplicated_tags: usize,
    pub total_authored_symbols: usize,
}

/// Summarize `PID_AUTHOR` review buckets across `doc` (`L3-7` / `#136`).
pub fn summarize_author_review(doc: &Document) -> AuthorReviewStats {
    let mut stats = AuthorReviewStats::default();
    for ent in doc.model_space_entities() {
        let h = ent.common().handle;
        let Some(auth) = PidAuthor::load(doc, h) else {
            continue;
        };
        if auth.topology == ROLE_PIPE_SEGMENT
            || auth.type_code == TYPE_PIPE_SEGMENT
            || is_pipe_owner(&auth)
        {
            continue;
        }
        stats.total_authored_symbols += 1;
        if auth.tag_source == "manual" {
            stats.manual_tags += 1;
        }
        if auth.tag_status == "duplicated" {
            stats.duplicated_tags += 1;
        }
        let pmap = parse_props_map(&auth.props);
        match pmap.get("_confidence_tier").and_then(|v| v.as_str()) {
            Some("confirmed") => stats.confirmed += 1,
            Some("medium") => stats.medium += 1,
            Some("low") => stats.low += 1,
            _ => stats.high += 1,
        }
    }
    stats
}

/// Filter `PID_AUTHOR` symbol handles on `doc` by review bucket (`HIGH`, `MEDIUM`, `LOW`, `CONFIRMED`, `DUPLICATES`, `ALL`).
pub fn filter_author_handles(doc: &Document, filter: &str) -> Vec<Handle> {
    let key = filter.trim().to_ascii_uppercase();
    let mut out = Vec::new();
    for ent in doc.model_space_entities() {
        let h = ent.common().handle;
        let Some(auth) = PidAuthor::load(doc, h) else {
            continue;
        };
        if auth.topology == ROLE_PIPE_SEGMENT
            || auth.type_code == TYPE_PIPE_SEGMENT
            || is_pipe_owner(&auth)
        {
            continue;
        }
        let pmap = parse_props_map(&auth.props);
        let tier = pmap
            .get("_confidence_tier")
            .and_then(|v| v.as_str())
            .unwrap_or("high");
        let matched = match key.as_str() {
            "ALL" => true,
            "HIGH" => tier.eq_ignore_ascii_case("high"),
            "MEDIUM" | "MED" => tier.eq_ignore_ascii_case("medium"),
            "LOW" => tier.eq_ignore_ascii_case("low"),
            "CONFIRMED" => tier.eq_ignore_ascii_case("confirmed"),
            "DUPLICATES" | "DUP" | "DUPLICATED" => auth.tag_status == "duplicated",
            _ => false,
        };
        if matched {
            out.push(h);
        }
    }
    out
}

/// Expand primary `PID_AUTHOR` handles to include any multi-entity `_member_handles` on `doc` (`#139`).
pub fn expand_author_member_handles(doc: &Document, handles: &[Handle]) -> Vec<Handle> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for &h in handles {
        if seen.insert(h) {
            out.push(h);
        }
        let Some(auth) = PidAuthor::load(doc, h) else {
            continue;
        };
        let pmap = parse_props_map(&auth.props);
        if let Some(raw_mem) = pmap.get("_member_handles").and_then(|v| v.as_str()) {
            for hex in raw_mem.split(',') {
                if let Ok(v) = u64::from_str_radix(hex.trim(), 16) {
                    let mh = Handle::new(v);
                    if doc.get_entity(mh).is_some() && seen.insert(mh) {
                        out.push(mh);
                    }
                }
            }
        }
    }
    out
}

/// Resolve selected entity handles (including individual strokes of an exploded symbol)
/// back to their owning primary `PID_AUTHOR` handles (`#139`).
pub fn resolve_owning_author_handles(doc: &Document, selected: &[Handle]) -> Vec<Handle> {
    let mut member_to_owner: BTreeMap<Handle, Handle> = BTreeMap::new();
    for ent in doc.model_space_entities() {
        let oh = ent.common().handle;
        let Some(auth) = PidAuthor::load(doc, oh) else {
            continue;
        };
        if auth.topology == ROLE_PIPE_SEGMENT
            || auth.type_code == TYPE_PIPE_SEGMENT
            || is_pipe_owner(&auth)
        {
            continue;
        }
        let pmap = parse_props_map(&auth.props);
        if let Some(raw_mem) = pmap.get("_member_handles").and_then(|v| v.as_str()) {
            for hex in raw_mem.split(',') {
                if let Ok(v) = u64::from_str_radix(hex.trim(), 16) {
                    member_to_owner.entry(Handle::new(v)).or_insert(oh);
                }
            }
        }
    }

    let mut seen = BTreeSet::new();
    let mut owners = Vec::new();
    for &h in selected {
        let target = if PidAuthor::load(doc, h).is_some() {
            Some(h)
        } else {
            member_to_owner.get(&h).copied()
        };
        if let Some(th) = target {
            if seen.insert(th) {
                owners.push(th);
            }
        }
    }
    owners
}

/// Disambiguate duplicate `PID_AUTHOR` symbol tags in deterministic handle order (`PIDREVIEW DEDUP` / `#139`).
pub fn deduplicate_author_tags(doc: &mut Document) -> usize {
    deduplicate_tag_owners(doc).len()
}

pub(crate) fn deduplicate_tag_owners(doc: &mut Document) -> Vec<Handle> {
    let handles: Vec<Handle> = doc
        .model_space_entities()
        .map(|e| e.common().handle)
        .collect();
    let mut seen_counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut used_tags: BTreeSet<(String, String)> = BTreeSet::new();
    for &h in &handles {
        if let Some(auth) = PidAuthor::load(doc, h) {
            if !auth.tag.is_empty()
                && !matches!(
                    auth.topology.as_str(),
                    ROLE_PIPE_SEGMENT | ROLE_CONNECTOR_IN | ROLE_CONNECTOR_OUT
                )
            {
                used_tags.insert((auth.type_code, auth.tag));
            }
        }
    }

    let mut renamed = Vec::new();
    for h in handles {
        let Some(mut auth) = PidAuthor::load(doc, h) else {
            continue;
        };
        if auth.tag.is_empty()
            || matches!(
                auth.topology.as_str(),
                ROLE_PIPE_SEGMENT | ROLE_CONNECTOR_IN | ROLE_CONNECTOR_OUT
            )
        {
            continue;
        }
        let key = (auth.type_code.clone(), auth.tag.clone());
        let occ = seen_counts.entry(key).or_default();
        *occ += 1;
        if *occ == 1 {
            continue;
        }
        let mut suffix = *occ;
        let new_tag = loop {
            let cand = format!("{}-{suffix}", auth.tag);
            if used_tags.insert((auth.type_code.clone(), cand.clone())) {
                break cand;
            }
            suffix += 1;
        };
        auth.tag = new_tag;
        auth.tag_source = "manual".to_string();
        auth.tag_status = "ok".to_string();
        auth.store(doc, h);
        renamed.push(h);
    }
    let _ = refresh_duplicate_tag_statuses(doc);
    renamed
}

/// Mark `handles` as human-reviewed (`tag_source = "manual"`, `_confidence_tier = "confirmed"`).
pub fn accept_author_handles(doc: &mut Document, handles: &[Handle]) -> usize {
    let owners = resolve_owning_author_handles(doc, handles);
    let mut count = 0usize;
    for h in owners {
        let Some(mut auth) = PidAuthor::load(doc, h) else {
            continue;
        };
        if auth.topology == ROLE_PIPE_SEGMENT
            || auth.type_code == TYPE_PIPE_SEGMENT
            || is_pipe_owner(&auth)
        {
            continue;
        }
        auth.tag_source = "manual".to_string();
        let mut pmap = parse_props_map(&auth.props);
        pmap.insert(
            "_confidence_tier".to_string(),
            serde_json::Value::String("confirmed".to_string()),
        );
        auth.props = serde_json::Value::Object(pmap).to_string();
        auth.store(doc, h);
        count += 1;
    }
    let _ = refresh_duplicate_tag_statuses(doc);
    count
}

// The absence of author records is ambiguous after the final candidate is
// rejected. Persist that decision with the drawing, including across Save As.
const REVIEWED_KEY: &str = "PID_REVIEWED";

pub(crate) fn mark_reviewed(doc: &mut Document) {
    let owner = doc.header.model_space_block_handle;
    doc.ensure_xrecord(owner, REVIEWED_KEY);
    if let Some(record) = doc.xrecord_mut(owner, REVIEWED_KEY) {
        record.entries = vec![document::objects::XRecordEntry::string(
            1,
            "reviewed=1".to_owned(),
        )];
    }
}

pub(crate) fn is_reviewed(doc: &Document) -> bool {
    doc.xrecord(doc.header.model_space_block_handle, REVIEWED_KEY)
        .is_some()
        || doc
            .model_space_entities()
            .any(|e| PidAuthor::load(doc, e.common().handle).is_some())
}

/// Remove `PID_AUTHOR` from `handles` and prune any topology bindings referencing them (`L3-7` REJECT).
pub fn reject_author_handles(doc: &mut Document, handles: &[Handle]) -> (usize, AuthorSyncReport) {
    let owners = resolve_owning_author_handles(doc, handles);
    let mut removed = 0usize;
    for h in owners {
        if PidAuthor::load(doc, h).is_some() {
            remove_author_record(doc, h);
            removed += 1;
        }
    }
    let sync = sync_author_after_edit(doc);
    (removed, sync)
}

#[cfg(test)]
#[path = "tag_sync_tests.rs"]
mod tag_sync_tests;

fn remember_source_tag(props: &mut serde_json::Map<String, serde_json::Value>, tag: &str) {
    props
        .entry("_source_tag")
        .or_insert_with(|| serde_json::json!(tag));
}

#[cfg(not(target_arch = "wasm32"))]
#[path = "promote_paths.rs"]
mod paths;

#[cfg(not(target_arch = "wasm32"))]
#[path = "promote_replay.rs"]
mod replay;

fn remove_author_record(doc: &mut Document, h: Handle) {
    crate::scene::view::dispatch::set_entity_xdata(
        doc,
        h,
        crate::pid::persist::PID_AUTHOR_APP,
        None,
    );
}

#[path = "tag_text.rs"]
mod tag_text;

/// Synchronize changed manual tags without writing conflict markers to CAD text.
pub fn sync_paired_canvas_tag_texts(doc: &mut Document) -> Vec<Handle> {
    tag_text::sync(doc, None)
}

pub(crate) fn sync_edited_canvas_tags(doc: &mut Document, edited: &[Handle]) -> Vec<Handle> {
    if edited.is_empty() {
        return Vec::new();
    }
    let scope = edited.iter().copied().collect();
    tag_text::sync(doc, Some(&scope))
}

fn tier_rank(t: ConfidenceTier) -> u8 {
    match t {
        ConfidenceTier::High => 2,
        ConfidenceTier::Medium => 1,
        ConfidenceTier::Low => 0,
    }
}

// A matched legacy legend has a shape class, while source_block can be
// just a description of the strokes. Require the actual mapping as well
// as the class so a DWG layer name alone cannot turn a fitting into a valve.
fn mapped_valve(class: &str, variant: Option<&str>, symbol_path: Option<&str>) -> bool {
    class.ends_with("-valve")
        && default_legend_class_map()
            .resolve_legacy_class(class)
            .is_some_and(|entry| {
                entry.class == "PIDPipingComponent"
                    && Some(entry.variant_id.as_str()) == variant
                    && entry.symbol_path.as_deref() == symbol_path
            })
}

/// Map an SPPID class (plus optional block hint) to a canonical `PID_AUTHOR` `type` code (`M1`).
pub fn sppid_class_to_author_type(sppid_class: &str, block_hint: &str) -> Option<&'static str> {
    let hint = block_hint.to_ascii_uppercase();
    match sppid_class {
        "PIDProcessVessel" => Some("VESSEL"),
        "PIDMechanicalEquipment" => {
            if hint.contains("PUMP") {
                Some("PUMP")
            } else {
                Some("EQUIPMENT")
            }
        }
        "PIDProcessEquipment" => {
            if hint.contains("TANK") {
                Some("TANK")
            } else {
                Some("EQUIPMENT")
            }
        }
        "PIDHeatTransferEquipment" => Some("HEAT_EXCHANGER"),
        "PIDPipingComponent" => {
            if hint.contains("VALVE") || hint.contains("COCK") || hint.contains("DAMPER") {
                Some("VALVE")
            } else {
                Some("FITTING")
            }
        }
        "PIDNozzle" => Some("NOZZLE"),
        "PIDInstrument" => Some("INSTRUMENT"),
        "PIDInlineInstrument" => Some("INLINE_INSTRUMENT"),
        "PIDControlSystemFunction" => Some("CONTROL_FUNCTION"),
        "PIDBranchPoint" | "PIDPipeline" => Some("PIPE_LINE"),
        "PIDPipingConnector" => Some("PIPE_SEGMENT"),
        "PIDSignalConnector" => Some("SIGNAL_LINE"),
        "PIDNote" => Some("NOTE"),
        _ => None,
    }
}

fn author_type_to_sppid_fallback(type_code: &str) -> Option<(&'static str, &'static str)> {
    match type_code.trim().to_ascii_uppercase().as_str() {
        "VESSEL" => Some(("PIDProcessVessel", "PIDProcessVessel#01")),
        "PUMP" => Some(("PIDMechanicalEquipment", "PIDMechanicalEquipment#01")),
        "TANK" | "EQUIPMENT" => Some(("PIDProcessEquipment", "PIDProcessEquipment#01")),
        "HEAT_EXCHANGER" => Some(("PIDHeatTransferEquipment", "PIDHeatTransferEquipment#01")),
        "VALVE" | "FITTING" => Some(("PIDPipingComponent", "PIDPipingComponent#01")),
        "NOZZLE" => Some(("PIDNozzle", "PIDNozzle#01")),
        "INSTRUMENT" => Some(("PIDInstrument", "PIDInstrument#01")),
        "INLINE_INSTRUMENT" => Some(("PIDInlineInstrument", "PIDInlineInstrument#01")),
        "CONTROL_FUNCTION" => Some(("PIDControlSystemFunction", "PIDControlSystemFunction#01")),
        "NOTE" => Some(("PIDNote", "PIDNote#01")),
        _ => None,
    }
}

fn parse_props_map(raw: &str) -> serde_json::Map<String, serde_json::Value> {
    if raw.trim().is_empty() {
        return serde_json::Map::new();
    }
    match serde_json::from_str::<serde_json::Value>(raw) {
        Ok(serde_json::Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    }
}

fn point_to_seg_dist(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let vx = b.0 - a.0;
    let vy = b.1 - a.1;
    let l2 = vx * vx + vy * vy;
    if l2 <= 1e-12 {
        return (p.0 - a.0).hypot(p.1 - a.1);
    }
    let t = (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / l2).clamp(0.0, 1.0);
    (p.0 - (a.0 + t * vx)).hypot(p.1 - (a.1 + t * vy))
}

fn refresh_duplicate_tag_statuses(doc: &mut Document) -> usize {
    let handles: Vec<Handle> = doc
        .model_space_entities()
        .map(|e| e.common().handle)
        .collect();
    let mut loaded: Vec<(Handle, PidAuthor)> = Vec::new();
    let mut tag_counts: BTreeMap<(String, String), usize> = BTreeMap::new();

    for h in handles {
        if let Some(auth) = PidAuthor::load(doc, h) {
            if !auth.tag.is_empty()
                && !matches!(
                    auth.topology.as_str(),
                    ROLE_PIPE_SEGMENT | ROLE_CONNECTOR_IN | ROLE_CONNECTOR_OUT
                )
            {
                *tag_counts
                    .entry((auth.type_code.clone(), auth.tag.clone()))
                    .or_default() += 1;
            }
            loaded.push((h, auth));
        }
    }

    let mut dup_entities = 0usize;
    for (h, mut auth) in loaded {
        if auth.tag.is_empty()
            || matches!(
                auth.topology.as_str(),
                ROLE_PIPE_SEGMENT | ROLE_CONNECTOR_IN | ROLE_CONNECTOR_OUT
            )
        {
            if auth.tag_status != "ok" {
                auth.tag_status = "ok".to_string();
                auth.store(doc, h);
            }
            continue;
        }
        let cnt = tag_counts
            .get(&(auth.type_code.clone(), auth.tag.clone()))
            .copied()
            .unwrap_or(0);
        let desired = if cnt > 1 {
            dup_entities += 1;
            "duplicated"
        } else {
            "ok"
        };
        if auth.tag_status != desired {
            auth.tag_status = desired.to_string();
            auth.store(doc, h);
        }
    }
    dup_entities
}

#[path = "promote_ownership.rs"]
pub(super) mod ownership;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "promote_short_tests.rs"]
mod short_tests;

/// Idempotently promote DWG/DXF recognition results on `doc` into `PID_AUTHOR` + `TopologyTable` (`M1..M3`).
pub fn promote_sheet_to_author(
    doc: &mut Document,
    opts: &ConvertOptions,
) -> Result<PromoteReport, String> {
    let map = default_legend_class_map();
    let mut rec = recognise_sppid_sheet(doc, map, opts.thresholds);
    let ordinary_count = rec.symbols.len();
    if let Some(tag) = opts.reviewed_new_receiver.as_deref() {
        #[cfg(target_arch = "wasm32")]
        return Err("审定设备仅支持桌面端。".into());
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !opts.wants_dual_pid()
                || opts
                    .sym_library_dir
                    .as_deref()
                    .is_none_or(|s| s.trim().is_empty())
                || opts.external_props_path.is_some()
            {
                return Err("审定设备须使用空白模板和项目符号库，不能叠加外部属性表。".into());
            }
            let catalog = resolve_effective_class_map(opts)?;
            super::recognize::reviewed_receiver::append(doc, &mut rec, tag, &catalog)?;
        }
    }
    let upm = rec.units_per_mm.max(1e-6);

    let mut report = PromoteReport::default();

    use ownership::PromotedSym;
    let mut promoted_syms: Vec<PromotedSym> = Vec::new();
    let mut symbol_member_handles: BTreeSet<Handle> = BTreeSet::new();

    for (index, sym) in rec.symbols.iter().enumerate() {
        if !sym.known || tier_rank(sym.tier) < tier_rank(opts.min_tier) {
            if !sym.known {
                *report
                    .unmapped_classes
                    .entry(sym.source_block.clone())
                    .or_default() += 1;
            }
            continue;
        }
        let hint = if sym.sppid_class == "PIDPipingComponent"
            && mapped_valve(
                &sym.layer,
                sym.variant_id.as_deref(),
                sym.symbol_path.as_deref(),
            ) {
            &sym.layer
        } else {
            &sym.source_block
        };
        let Some(type_code) = sppid_class_to_author_type(&sym.sppid_class, hint) else {
            *report
                .unmapped_classes
                .entry(sym.sppid_class.clone())
                .or_default() += 1;
            continue;
        };
        let Some(raw_h) = sym.entity_handle else {
            continue;
        };
        let handle = Handle::new(raw_h);
        if doc.get_entity(handle).is_none() {
            continue;
        }
        symbol_member_handles.insert(handle);
        for &mh in &sym.member_handles {
            symbol_member_handles.insert(Handle::new(mh));
        }

        let valve_kind = super::valve_properties::recognized_kind(&sym.layer, &sym.source_block);
        let model = super::recognize::legacy_headers::valve_model(sym);
        let faces = model.and_then(|_| {
            ownership::Faces::from_members(
                doc,
                sym.member_handles.iter().copied().map(Handle::new),
                sym.bbox,
            )
        });
        let existing = PidAuthor::load(doc, handle);
        if existing
            .as_ref()
            .is_some_and(|a| parse_props_map(&a.props).contains_key("_legend_mapping"))
        {
            // A manual binding still participates in topology reconstruction.
            if let Some(author) = existing.as_ref() {
                let props = parse_props_map(&author.props);
                let class = props
                    .get("_sppid_class")
                    .and_then(|c| c.as_str())
                    .unwrap_or(&sym.sppid_class);
                let faces = if ownership::is_control_valve(class, &props) {
                    ownership::Faces::control_valve(
                        doc,
                        sym.member_handles.iter().copied().map(Handle::new),
                        sym.bbox,
                    )
                } else {
                    faces
                };
                promoted_syms.push(PromotedSym {
                    handle,
                    nominal_diameter: props
                        .get("公称直径")
                        .or_else(|| props.get("_nominal_diameter"))
                        .and_then(|v| v.as_str())
                        .map(str::to_owned),
                    sppid_class: class.to_owned(),
                    source_block: sym.source_block.clone(),
                    tag: (!author.tag.is_empty()).then(|| author.tag.clone()),
                    to_from_text: sym.to_from_text.clone(),
                    faces,
                    ports: if let Some(faces) = faces {
                        faces.points.to_vec()
                    } else if matches!(class, "PIDPipingComponent" | "PIDInlineInstrument") {
                        match doc.get_entity(handle) {
                            Some(EntityType::Insert(insert)) => {
                                crate::pid::symbols::placed_ports(doc, insert)
                            }
                            _ => Vec::new(),
                        }
                    } else {
                        sym.ports.clone()
                    },
                });
            }
            continue;
        }
        let is_update = existing.is_some();
        let mut author = existing.unwrap_or_default();

        // The legacy family "gate" lacks the "-valve" suffix. Do not
        // reinterpret existing generic records or change their tag scope.
        let valve_type = super::valve_properties::author_kind(
            valve_kind,
            &sym.sppid_class,
            sym.variant_id.as_deref(),
            sym.symbol_path.as_deref(),
        );
        if !is_update || valve_type.is_none() || author.type_code.is_empty() {
            author.type_code = type_code.to_owned();
        }
        if author.tag_source == "manual" {
            report.manual_tags_preserved += 1;
        } else {
            author.tag = sym.tag.clone().unwrap_or_default();
            author.tag_source = "auto".to_string();
        }
        if author.tag_status.is_empty() {
            author.tag_status = "ok".to_string();
        }

        let mut pmap = parse_props_map(&author.props);
        if (sym.source_block == "shape labelled pipe gap"
            || (sym.source_block.starts_with("schedule ") && sym.source_block.ends_with(" label")))
            && sym.tag_handles.as_slice() == [raw_h]
        {
            pmap.insert("_source_label_owner".into(), serde_json::json!(true));
        }
        if sym.source_block.starts_with("schedule ")
            || sym.source_block == "shape labelled pipe gap"
            || matches!(
                sym.source_block.as_str(),
                "shape paired valve" | "shape recovered valve"
            )
        {
            pmap.insert(
                "_recognition_basis".into(),
                serde_json::json!(sym.source_block),
            );
        }
        if index >= ordinary_count {
            pmap.insert(
                "_reviewed_receiver".into(),
                serde_json::json!(opts.reviewed_new_receiver),
            );
            pmap.insert(
                "_reviewed_members".into(),
                serde_json::json!(sym.member_handles),
            );
        }
        let already_confirmed = pmap
            .get("_confidence_tier")
            .and_then(|v| v.as_str())
            .is_some_and(|t| t == "confirmed");
        pmap.insert(
            "_source".to_string(),
            serde_json::Value::String("convert:dxf".to_string()),
        );
        pmap.insert(
            "_confidence".to_string(),
            serde_json::Value::String(format!("{:.2}", sym.confidence)),
        );
        if !already_confirmed {
            pmap.insert("_confidence_tier".to_string(), serde_json::json!(sym.tier));
        }
        pmap.insert(
            "_sppid_class".to_string(),
            serde_json::Value::String(sym.sppid_class.clone()),
        );
        pmap.insert(
            "_at".to_string(),
            serde_json::Value::String(format!("{:.4},{:.4}", sym.at.0, sym.at.1)),
        );
        pmap.insert(
            "_bbox".to_string(),
            serde_json::Value::String(format!(
                "{:.4},{:.4},{:.4},{:.4}",
                sym.bbox.0, sym.bbox.1, sym.bbox.2, sym.bbox.3
            )),
        );
        if sym.member_handles.len() > 1 {
            let mem_hex = sym
                .member_handles
                .iter()
                .map(|mh| format!("{mh:X}"))
                .collect::<Vec<_>>()
                .join(",");
            pmap.insert(
                "_member_handles".to_string(),
                serde_json::Value::String(mem_hex),
            );
        }
        if !sym.tag_handles.is_empty() {
            remember_source_tag(&mut pmap, sym.tag.as_deref().unwrap_or_default());
            let joined = sym
                .tag_handles
                .iter()
                .map(|th| format!("{th:X}"))
                .collect::<Vec<_>>()
                .join(",");
            pmap.insert(
                "_tag_handles".to_string(),
                serde_json::Value::String(joined),
            );
        }
        if let Some(ref vid) = sym.variant_id {
            pmap.insert(
                "_variant_id".to_string(),
                serde_json::Value::String(vid.clone()),
            );
        }
        if let Some(ref sp) = sym.symbol_path {
            pmap.insert(
                "_symbol_path".to_string(),
                serde_json::Value::String(sp.clone()),
            );
        }
        if let Some(ref tf) = sym.to_from_text {
            pmap.insert(
                "_to_from_text".to_string(),
                serde_json::Value::String(tf.clone()),
            );
            pmap.entry("对端图号".to_string())
                .or_insert_with(|| serde_json::Value::String(tf.clone()));
        }
        if let Some(ref nd) = sym.nominal_diameter {
            pmap.insert(
                "_nominal_diameter".to_string(),
                serde_json::Value::String(nd.clone()),
            );
            pmap.entry("公称直径".to_string())
                .or_insert_with(|| serde_json::Value::String(nd.clone()));
        }
        let faces = if ownership::is_control_valve(&sym.sppid_class, &pmap) {
            ownership::Faces::control_valve(
                doc,
                sym.member_handles.iter().copied().map(Handle::new),
                sym.bbox,
            )
        } else {
            faces
        };
        if let Some(kind) = valve_type {
            pmap.insert("_valve_kind".into(), serde_json::json!(kind));
        } else {
            pmap.remove("_valve_kind");
        }
        super::valve_properties::remember_model(&mut pmap, model);
        if sym.sppid_class == "PIDPipingComponent" && sym.description.as_deref() == Some("利旧") {
            pmap.insert("_source_reused".into(), serde_json::json!(true));
        } else {
            pmap.remove("_source_reused");
        }
        if let Some(ref desc) = sym.description {
            pmap.entry("说明".to_string())
                .or_insert_with(|| serde_json::Value::String(desc.clone()));
        }
        author.props = serde_json::Value::Object(pmap).to_string();

        if matches!(
            sym.sppid_class.as_str(),
            "PIDPipingComponent" | "PIDInlineInstrument"
        ) {
            author.topology = ROLE_FITTING.to_string();
            author.ports = VALVE_PORT_NAMES.join(",");
        } else if sym.sppid_class == "PIDBranchPoint" {
            let is_in = sym
                .description
                .as_deref()
                .is_some_and(|d| d.to_ascii_uppercase().contains("FROM") || d.contains("来自"));
            author.topology = if is_in {
                ROLE_CONNECTOR_IN.to_string()
            } else {
                ROLE_CONNECTOR_OUT.to_string()
            };
            author.ports = "连接点1".to_string();
        } else if index >= ordinary_count {
            author.ports = (1..=sym.ports.len())
                .map(|i| format!("连接点{i}"))
                .collect::<Vec<_>>()
                .join(",");
        } else if author.ports.is_empty() && !sym.ports.is_empty() {
            author.ports = "连接点1,连接点2".to_string();
        }

        author.store(doc, handle);
        if is_update {
            report.updated_in_place += 1;
        } else {
            report.newly_promoted += 1;
        }

        promoted_syms.push(PromotedSym {
            handle,
            nominal_diameter: sym.nominal_diameter.clone(),
            sppid_class: sym.sppid_class.clone(),
            source_block: sym.source_block.clone(),
            tag: if author.tag.is_empty() {
                None
            } else {
                Some(author.tag.clone())
            },
            to_from_text: sym.to_from_text.clone(),
            faces,
            ports: if let Some(faces) = faces {
                faces.points.to_vec()
            } else if matches!(
                sym.sppid_class.as_str(),
                "PIDPipingComponent" | "PIDInlineInstrument"
            ) {
                match doc.get_entity(handle) {
                    Some(EntityType::Insert(insert)) => {
                        crate::pid::symbols::placed_ports(doc, insert)
                    }
                    _ => Vec::new(),
                }
            } else {
                sym.ports.clone()
            },
        });
    }

    // Build M3 `TopologyTable` from pipe line entities on `opts.pipe_layers`
    // (or from `rec.pipe_segments` for native AutoCAD `LwPolyline` / custom pipe layers),
    // strictly excluding member strokes of promoted symbols (`#139`).
    let pipe_layer_set: BTreeSet<String> = opts
        .pipe_layers
        .iter()
        .map(|s| s.trim().to_ascii_uppercase())
        .collect();
    let on_pipe_layer = |layer: &str| -> bool {
        let lu = layer.trim().to_ascii_uppercase();
        pipe_layer_set.contains(&lu) || (pipe_layer_set.contains("PIPE") && lu.starts_with("PIPE"))
    };
    let placed = symbol_member_handles.iter().map(|h| h.value()).collect();
    let marks = super::inline_marks::paired_face_marks(doc, &rec, &placed);
    let excluded = |h: Handle| symbol_member_handles.contains(&h) || marks.contains(&h.value());
    let fallback_pipe_h = doc.model_space_entities().find_map(|ent| {
        let eh = ent.common().handle;
        if excluded(eh) || crate::io::pid_legend::valve_tags::annotation_layer(&ent.common().layer)
        {
            return None;
        }
        matches!(ent, EntityType::Line(_) | EntityType::LwPolyline(_)).then_some(eh)
    });

    // The recogniser's segments on the pipe layers come first: they are what
    // the direct exporter chains, so LWPOLYLINE pipes and the runs the native
    // AutoCAD fusion synthesises are promoted together with LINE pipes. A scan
    // of LINE entities alone misses both on a sheet that mixes them.
    let mut raw_lines = Vec::new();
    for ps in &rec.pipe_segments {
        if !on_pipe_layer(&ps.layer)
            || (ps.start.0 - ps.end.0).hypot(ps.start.1 - ps.end.1) < 2.0 * upm
        {
            continue;
        }
        let own_h = ps.entity_handle.map(Handle::new);
        if own_h.is_some_and(excluded) {
            continue;
        }
        let cand_h = own_h
            .filter(|h| doc.get_entity(*h).is_some())
            .or(fallback_pipe_h);
        if let Some(eh) = cand_h {
            raw_lines.push((eh, ps.start, ps.end));
        }
    }

    if raw_lines.is_empty() {
        for ent in doc.model_space_entities() {
            let eh = ent.common().handle;
            if excluded(eh) || !on_pipe_layer(&ent.common().layer) {
                continue;
            }
            if let EntityType::Line(ln) = ent {
                let a = (ln.start.x, ln.start.y);
                let b = (ln.end.x, ln.end.y);
                if (a.0 - b.0).hypot(a.1 - b.1) >= 2.0 * upm {
                    raw_lines.push((eh, a, b));
                }
            }
        }
    }

    // In a custom-layer drawing the nominal pipe layer may contain
    // nothing but valve strokes. Exclude each owned entity before fallback.
    if raw_lines.is_empty() {
        for ps in &rec.pipe_segments {
            if crate::io::pid_legend::valve_tags::annotation_layer(&ps.layer)
                || (ps.start.0 - ps.end.0).hypot(ps.start.1 - ps.end.1) < 2.0 * upm
            {
                continue;
            }
            let owner = ps.entity_handle.map(Handle::new);
            if owner.is_some_and(excluded) {
                continue;
            }
            let cand_h = owner
                .filter(|h| doc.get_entity(*h).is_some())
                .or(fallback_pipe_h);
            if let Some(eh) = cand_h {
                raw_lines.push((eh, ps.start, ps.end));
            }
        }
    }

    let topo = ownership::resolve(
        doc,
        &promoted_syms,
        raw_lines,
        &rec,
        opts,
        &mut report,
        on_pipe_layer,
    )?;

    topo.store(doc);
    let _ = refresh_duplicate_tag_statuses(doc);
    Ok(report)
}

fn infer_sppid_from_semantics(kv: &BTreeMap<String, String>) -> (String, String) {
    if let Some(cls) = kv.get("class") {
        if cls.starts_with("PID") {
            let hint = kv.get("instance").map(String::as_str).unwrap_or("");
            let auth_ty = sppid_class_to_author_type(cls, hint).unwrap_or("EQUIPMENT");
            return (cls.clone(), auth_ty.to_string());
        }
    }
    let inst = kv
        .get("instance")
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_default();
    if inst.contains("VESSEL") || inst.contains("DRUM") || inst.contains("COLUMN") {
        ("PIDProcessVessel".to_string(), "VESSEL".to_string())
    } else if inst.contains("PUMP") || inst.contains("COMPRESSOR") {
        ("PIDMechanicalEquipment".to_string(), "PUMP".to_string())
    } else if inst.contains("VALVE") {
        ("PIDPipingComponent".to_string(), "VALVE".to_string())
    } else if inst.contains("INSTRUMENT") {
        ("PIDInstrument".to_string(), "INSTRUMENT".to_string())
    } else {
        ("PIDProcessEquipment".to_string(), "EQUIPMENT".to_string())
    }
}

/// Whether `doc` carries native `.pid`-imported `PID_SEMANTICS` records (as opposed to `legend:*` hits) (`L2-6` / `#142`).
pub fn has_native_pid_semantics(doc: &Document) -> bool {
    for ent in doc.model_space_entities() {
        let Some(rec) = ent
            .common()
            .extended_data
            .get_record(PID_SEMANTICS_XDATA_APP)
        else {
            continue;
        };
        let mut has_kv = false;
        let mut is_legend = false;
        for v in &rec.values {
            if let XDataValue::String(s) = v {
                if s.contains('=') {
                    has_kv = true;
                }
                if s.starts_with("resolved=legend:") {
                    is_legend = true;
                }
            }
        }
        if has_kv && !is_legend {
            return true;
        }
    }
    false
}

fn entity_geom_bounds(ent: &EntityType) -> Option<(f64, f64, f64, f64)> {
    match ent {
        EntityType::Insert(ins) => {
            let (x, y) = (ins.insert_point.x, ins.insert_point.y);
            Some((x - 3.0, y - 3.0, x + 3.0, y + 3.0))
        }
        EntityType::Line(ln) => Some((
            ln.start.x.min(ln.end.x),
            ln.start.y.min(ln.end.y),
            ln.start.x.max(ln.end.x),
            ln.start.y.max(ln.end.y),
        )),
        EntityType::Circle(c) => Some((
            c.center.x - c.radius,
            c.center.y - c.radius,
            c.center.x + c.radius,
            c.center.y + c.radius,
        )),
        EntityType::Arc(a) => Some((
            a.center.x - a.radius,
            a.center.y - a.radius,
            a.center.x + a.radius,
            a.center.y + a.radius,
        )),
        EntityType::LwPolyline(pl) if !pl.vertices.is_empty() => {
            let mut min_x = f64::INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for v in &pl.vertices {
                min_x = min_x.min(v.location.x);
                min_y = min_y.min(v.location.y);
                max_x = max_x.max(v.location.x);
                max_y = max_y.max(v.location.y);
            }
            Some((min_x, min_y, max_x, max_y))
        }
        EntityType::Point(p) => Some((p.location.x, p.location.y, p.location.x, p.location.y)),
        _ => None,
    }
}

fn polyline_or_line_segments(ent: &EntityType) -> Vec<((f64, f64), (f64, f64))> {
    match ent {
        EntityType::Line(ln) => vec![((ln.start.x, ln.start.y), (ln.end.x, ln.end.y))],
        EntityType::LwPolyline(pl) if pl.vertices.len() >= 2 => {
            let mut out = Vec::with_capacity(pl.vertices.len());
            for win in pl.vertices.windows(2) {
                out.push((
                    (win[0].location.x, win[0].location.y),
                    (win[1].location.x, win[1].location.y),
                ));
            }
            if pl.is_closed && pl.vertices.len() >= 3 {
                let last = pl.vertices.last().unwrap();
                let first = &pl.vertices[0];
                out.push((
                    (last.location.x, last.location.y),
                    (first.location.x, first.location.y),
                ));
            }
            out
        }
        _ => Vec::new(),
    }
}

fn resolve_catalog_symbol_variant(
    explicit_cls: Option<&str>,
    stem_hint: Option<&str>,
    sym_path_hint: Option<&str>,
) -> (String, String, Option<String>) {
    let legend_map = default_legend_class_map();
    let class_map = default_class_map();

    if let Some(stem) = stem_hint.map(str::trim).filter(|s| !s.is_empty()) {
        if let super::class_map::BlockResolution::Mapped(mb) = legend_map.resolve_block(stem, "") {
            if explicit_cls.is_none_or(|c| c == mb.class) {
                return (
                    mb.class,
                    mb.variant_id,
                    mb.symbol_path.or_else(|| sym_path_hint.map(str::to_string)),
                );
            }
        }
    }

    let cls = explicit_cls.unwrap_or("PIDProcessEquipment").to_string();
    if let Some(stem) = stem_hint.map(str::trim).filter(|s| !s.is_empty()) {
        let stem_up = stem.to_ascii_uppercase();
        if let Some(v) = class_map.variants.iter().find(|v| {
            v.class == cls
                && v.symbol_paths.iter().any(|sp| {
                    std::path::Path::new(&sp.replace('\\', "/"))
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|st| st.trim().eq_ignore_ascii_case(&stem_up))
                })
        }) {
            return (
                cls,
                v.variant_id.clone(),
                v.symbol_paths
                    .first()
                    .cloned()
                    .or_else(|| sym_path_hint.map(str::to_string)),
            );
        }
    }

    if let Some(v) = class_map.variants.iter().find(|v| v.class == cls) {
        let sp = sym_path_hint
            .map(str::to_string)
            .or_else(|| v.symbol_paths.first().cloned());
        return (cls, v.variant_id.clone(), sp);
    }

    (
        cls.clone(),
        format!("{cls}#01"),
        sym_path_hint.map(str::to_string),
    )
}

/// Promote imported `.pid` entities carrying `PID_SEMANTICS` into `PID_AUTHOR` (`L2-6` / `#142`).
///
/// Multi-stroke `.pid` symbol placements sharing the same `oid` are merged onto one
/// primary handle (recording `_member_handles`, `_tag_handles`, `_bbox`, and `_at`),
/// matched against `LegendClassMap` / `ClassMapSpec` via `PID-SYMBOL-LABEL` stems for
/// zero-fallback `variant_id` resolution, and `.pid` `Line`/`LwPolyline` pipes are
/// promoted into `PIPE_SEGMENT` + `TopologyTable`.
pub fn promote_semantics_to_author(
    doc: &mut Document,
    filter_handles: Option<&BTreeSet<Handle>>,
) -> PromoteReport {
    struct RawSemEnt {
        handle: Handle,
        kv: BTreeMap<String, String>,
        is_text: bool,
        is_sym_label: bool,
        text_val: Option<String>,
        bounds: Option<(f64, f64, f64, f64)>,
        anchor: Option<(f64, f64)>,
        segs: Vec<((f64, f64), (f64, f64))>,
        is_poly: bool,
    }

    let mut raw_ents: Vec<RawSemEnt> = Vec::new();
    for ent in doc.model_space_entities() {
        let h = ent.common().handle;
        if let Some(allowed) = filter_handles {
            if !allowed.contains(&h) {
                continue;
            }
        }
        let Some(rec) = ent
            .common()
            .extended_data
            .get_record(PID_SEMANTICS_XDATA_APP)
        else {
            continue;
        };
        let mut kv = BTreeMap::new();
        for v in &rec.values {
            if let XDataValue::String(s) = v {
                if let Some((k, val)) = s.split_once('=') {
                    kv.insert(k.to_string(), val.to_string());
                }
            }
        }
        if kv.is_empty() {
            continue;
        }
        if kv.get("resolved").is_some_and(|r| r.starts_with("legend:")) {
            continue;
        }
        let layer_up = ent.common().layer.trim().to_ascii_uppercase();
        let role = kv.get("role").map(String::as_str).unwrap_or("");
        let is_sym_label = role == "symbol-label" || layer_up == "PID-SYMBOL-LABEL";
        let (is_text, text_val) = match ent {
            EntityType::Text(t) => (true, Some(t.value.clone())),
            EntityType::MText(mt) => (true, Some(mt.value.clone())),
            _ => (false, None),
        };
        raw_ents.push(RawSemEnt {
            handle: h,
            kv,
            is_text,
            is_sym_label,
            text_val,
            bounds: entity_geom_bounds(ent),
            anchor: entity_world_anchor(ent),
            segs: polyline_or_line_segments(ent),
            is_poly: matches!(ent, EntityType::LwPolyline(_)),
        });
    }

    // Group entities:
    // 1. Entities carrying an `oid` group together under `"oid:<oid>"`;
    // 2. On XML-free bare `.pid` imports (no `oid`), consecutive geometry strokes carrying
    //    `extent=` followed by a trailing `role=symbol-label` sharing `(extent, sheet_layer)`
    //    merge into a single `"bare_sym:<label_handle>"` placement group (`#146`);
    // 3. Remaining `oid`-less entities stay as singleton `"single:<handle>"` groups.
    let mut group_order: Vec<String> = Vec::new();
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut pending_bare_strokes: Vec<usize> = Vec::new();

    let flush_pending = |pending: &mut Vec<usize>,
                         order: &mut Vec<String>,
                         map: &mut BTreeMap<String, Vec<usize>>,
                         ents: &[RawSemEnt]| {
        for idx in pending.drain(..) {
            let k = format!("single:{:X}", ents[idx].handle.value());
            if !map.contains_key(&k) {
                order.push(k.clone());
            }
            map.entry(k).or_default().push(idx);
        }
    };

    for (idx, item) in raw_ents.iter().enumerate() {
        if let Some(oid) = item
            .kv
            .get("oid")
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            flush_pending(
                &mut pending_bare_strokes,
                &mut group_order,
                &mut groups,
                &raw_ents,
            );
            let key = format!("oid:{}", oid.trim());
            if !groups.contains_key(&key) {
                group_order.push(key.clone());
            }
            groups.entry(key).or_default().push(idx);
            continue;
        }

        if item.is_sym_label {
            let ext = item.kv.get("extent").map(String::as_str).unwrap_or("");
            let sl = item.kv.get("sheet_layer").map(String::as_str).unwrap_or("");
            let mut split_at = pending_bare_strokes.len();
            while split_at > 0 {
                let cand = &raw_ents[pending_bare_strokes[split_at - 1]];
                let c_ext = cand.kv.get("extent").map(String::as_str).unwrap_or("");
                let c_sl = cand.kv.get("sheet_layer").map(String::as_str).unwrap_or("");
                if !ext.is_empty() && c_ext == ext && c_sl == sl {
                    split_at -= 1;
                } else {
                    break;
                }
            }
            let matched: Vec<usize> = pending_bare_strokes.drain(split_at..).collect();
            flush_pending(
                &mut pending_bare_strokes,
                &mut group_order,
                &mut groups,
                &raw_ents,
            );
            let key = format!("bare_sym:{:X}", item.handle.value());
            group_order.push(key.clone());
            let mut g = matched;
            g.push(idx);
            groups.insert(key, g);
        } else if !item.is_text && item.kv.contains_key("extent") {
            pending_bare_strokes.push(idx);
        } else {
            flush_pending(
                &mut pending_bare_strokes,
                &mut group_order,
                &mut groups,
                &raw_ents,
            );
            let key = format!("single:{:X}", item.handle.value());
            group_order.push(key.clone());
            groups.insert(key, vec![idx]);
        }
    }
    flush_pending(
        &mut pending_bare_strokes,
        &mut group_order,
        &mut groups,
        &raw_ents,
    );

    type Seg2d = ((f64, f64), (f64, f64));
    struct SemPipeItem {
        handle: Handle,
        segs: Vec<Seg2d>,
        is_poly: bool,
    }
    struct BareFreeText {
        // Native label records identify the placement (graphic), not its proximity or tag.
        owner_graphic: Option<String>,
        handle: Handle,
        text: String,
        at: (f64, f64),
        used: bool,
    }
    fn segs_total_len(segs: &[Seg2d]) -> f64 {
        segs.iter()
            .map(|&(p, q)| (p.0 - q.0).hypot(p.1 - q.1))
            .sum()
    }
    fn looks_like_item_tag(s: &str) -> bool {
        let t = s.trim();
        if t.len() < 3 || t.len() > 24 || t.contains(char::is_whitespace) {
            return false;
        }
        let has_alpha = t.chars().any(|c| c.is_ascii_alphabetic());
        let has_digit = t.chars().any(|c| c.is_ascii_digit());
        has_alpha
            && has_digit
            && parse_sppid_line_number(t).is_none_or(|p| p.seq_no.is_empty() && !t.contains('-'))
    }

    let upm_doc = guess_units_per_mm(doc).max(1e-6);
    let mut bare_line_labels: Vec<(String, (f64, f64))> = Vec::new();
    let mut bare_item_tags: Vec<BareFreeText> = Vec::new();

    for ent in &raw_ents {
        if ent.kv.contains_key("oid")
            || ent.kv.contains_key("class")
            || !ent.is_text
            || ent.is_sym_label
        {
            continue;
        }
        let sl_up = ent
            .kv
            .get("sheet_layer")
            .map(|s| s.to_ascii_uppercase())
            .unwrap_or_default();
        if matches!(sl_up.as_str(), "DRAWINGBORDER" | "HIDDENOBJECTS" | "NOTES") {
            continue;
        }
        let Some(ref raw_txt) = ent.text_val else {
            continue;
        };
        let trimmed = raw_txt.trim();
        let Some(at) = ent.anchor else {
            continue;
        };
        if trimmed.contains('-') && parse_sppid_line_number(trimmed).is_some() {
            bare_line_labels.push((trimmed.to_string(), at));
        } else if looks_like_item_tag(trimmed) {
            let owner_graphic = match (
                ent.kv.get("label_on").map(String::as_str),
                ent.kv.get("label_of").filter(|s| !s.is_empty()),
            ) {
                (None, None) => None, // genuinely free text on a bare sheet
                (None | Some("symbol"), Some(graphic)) => Some(graphic.clone()),
                _ => continue, // line/title labels and incomplete links are not item tags
            };
            bare_item_tags.push(BareFreeText {
                owner_graphic,
                handle: ent.handle,
                text: trimmed.to_string(),
                at,
                used: false,
            });
        }
    }

    let mut report = PromoteReport::default();
    let mut standalone_label_texts: BTreeMap<(String, String), Vec<Handle>> = BTreeMap::new();
    let mut promoted_sym_owners: Vec<(Handle, Vec<(f64, f64)>)> = Vec::new();
    let mut pipe_candidates: Vec<(String, SemPipeItem)> = Vec::new();
    let mut native_opc_targets = Vec::new();

    // First pass: collect standalone text-only `oid` groups so they can bind to matching symbol owners
    for key in &group_order {
        let indices = &groups[key];
        let rep_kv = &raw_ents[indices[0]].kv;
        let cls = rep_kv.get("class").map(String::as_str).unwrap_or("");
        if matches!(
            cls,
            "PIDPipingPort"
                | "PIDSignalPort"
                | "PIDProcessPoint"
                | "PIDPipingBranchPoint"
                | "PIDSignalBranchPoint"
                | "PIDDrawing"
                | "Plant"
                | "PIDAreaBreak"
                | "PIDHistory"
                | "PIDSignalConnector"
        ) {
            continue;
        }
        let has_geom = indices
            .iter()
            .any(|&i| !raw_ents[i].is_text && !raw_ents[i].is_sym_label);
        if !has_geom && cls != "PIDNote" && !cls.is_empty() {
            if let Some(lbl) = rep_kv.get("label").filter(|s| !s.trim().is_empty()) {
                for &i in indices {
                    if raw_ents[i].is_text && !raw_ents[i].is_sym_label {
                        standalone_label_texts
                            .entry((cls.to_string(), lbl.clone()))
                            .or_default()
                            .push(raw_ents[i].handle);
                    }
                }
            }
        }
    }

    for key in &group_order {
        let indices = &groups[key];
        let rep_kv = &raw_ents[indices[0]].kv;
        let cls = rep_kv.get("class").map(String::as_str).unwrap_or("");
        let role0 = rep_kv.get("role").map(String::as_str).unwrap_or("");
        let sheet_layer0 = rep_kv.get("sheet_layer").map(String::as_str).unwrap_or("");

        if matches!(
            cls,
            "PIDPipingPort"
                | "PIDSignalPort"
                | "PIDProcessPoint"
                | "PIDPipingBranchPoint"
                | "PIDSignalBranchPoint"
                | "PIDDrawing"
                | "Plant"
                | "PIDAreaBreak"
                | "PIDHistory"
                | "PIDSignalConnector"
        ) || matches!(
            role0,
            "frame"
                | "point-ok"
                | "point-warning"
                | "point-error"
                | "point-approved"
                | "connectivity"
        ) {
            continue;
        }

        // Process pipe group (`PIDPipingConnector` / `PIDPipeline`, or XML-free bare `.pid` geometry without `extent`)
        let is_bare_pipe = cls.is_empty()
            && !rep_kv.contains_key("oid")
            && !rep_kv.contains_key("extent")
            && role0 == "geometry"
            && indices.len() == 1
            && !raw_ents[indices[0]].segs.is_empty()
            && !matches!(
                sheet_layer0.to_ascii_uppercase().as_str(),
                "DRAWINGBORDER" | "HIDDENOBJECTS" | "NOTES" | "CONSISTENCYCHECKS"
            );

        if matches!(cls, "PIDPipingConnector" | "PIDPipeline") || is_bare_pipe {
            let best_pipe_idx = indices
                .iter()
                .copied()
                .filter(|&i| !raw_ents[i].segs.is_empty() && !raw_ents[i].is_sym_label)
                .max_by(|&a, &b| {
                    let pa = raw_ents[a].is_poly;
                    let pb = raw_ents[b].is_poly;
                    pa.cmp(&pb).then_with(|| {
                        segs_total_len(&raw_ents[a].segs)
                            .total_cmp(&segs_total_len(&raw_ents[b].segs))
                    })
                });
            if let Some(pi) = best_pipe_idx {
                if is_bare_pipe && segs_total_len(&raw_ents[pi].segs) < 2.5 * upm_doc {
                    continue;
                }
                let line_lbl = rep_kv
                    .get("label")
                    .filter(|s| !s.trim().is_empty())
                    .cloned()
                    .or_else(|| {
                        let mut best: Option<(f64, &str)> = None;
                        for (lbl, lat) in &bare_line_labels {
                            for &(sa, sb) in &raw_ents[pi].segs {
                                let d = point_to_seg_dist(*lat, sa, sb);
                                if d <= 35.0 * upm_doc && best.is_none_or(|(bd, _)| d < bd) {
                                    best = Some((d, lbl.as_str()));
                                }
                            }
                        }
                        best.map(|(_, s)| s.to_string())
                    })
                    .unwrap_or_else(|| "50-PG-0001-B9-".to_string());
                pipe_candidates.push((
                    line_lbl,
                    SemPipeItem {
                        handle: raw_ents[pi].handle,
                        segs: raw_ents[pi].segs.clone(),
                        is_poly: raw_ents[pi].is_poly,
                    },
                ));
            }
            continue;
        }

        let geom_indices: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&i| !raw_ents[i].is_text && !raw_ents[i].is_sym_label)
            .collect();

        let primary_idx = if let Some(&gi) = geom_indices.first() {
            gi
        } else if cls == "PIDNote" {
            match indices
                .iter()
                .copied()
                .find(|&i| raw_ents[i].is_text && !raw_ents[i].is_sym_label)
            {
                Some(ti) => ti,
                None => continue,
            }
        } else {
            continue;
        };

        let primary_h = raw_ents[primary_idx].handle;
        let sym_label_stem = indices.iter().find_map(|&i| {
            raw_ents[i]
                .is_sym_label
                .then(|| {
                    raw_ents[i]
                        .text_val
                        .as_deref()
                        .unwrap_or("")
                        .trim()
                        .to_string()
                })
                .filter(|s| !s.is_empty())
        });

        // On XML-free bare `.pid` sheets (`cls` empty), honor `LegendClassMap` ignore rules (`NORTH ARROW`, `DrawingBorder`, etc.)
        if cls.is_empty() {
            if matches!(
                sheet_layer0.to_ascii_uppercase().as_str(),
                "DRAWINGBORDER" | "HIDDENOBJECTS" | "NOTES" | "CONSISTENCYCHECKS"
            ) {
                continue;
            }
            if let Some(ref st) = sym_label_stem {
                if matches!(
                    default_legend_class_map().resolve_block(st, sheet_layer0),
                    super::class_map::BlockResolution::Ignored { .. }
                ) {
                    continue;
                }
            } else if !rep_kv.contains_key("instance") {
                // Unaffiliated non-symbol geometry without `symbol-label` or `instance`
                continue;
            }
        }

        let inst_raw = indices
            .iter()
            .find_map(|&i| raw_ents[i].kv.get("instance").cloned());
        let inst_sym_path = inst_raw
            .as_deref()
            .filter(|s| s.trim().to_ascii_lowercase().ends_with(".sym"));
        let inst_stem = inst_sym_path.and_then(|sp| {
            std::path::Path::new(&sp.replace('\\', "/"))
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string)
        });

        let inferred_cls_opt = if !cls.is_empty() && cls.starts_with("PID") {
            Some(cls.to_string())
        } else if sym_label_stem.is_none() && inst_stem.is_none() {
            Some(infer_sppid_from_semantics(rep_kv).0)
        } else {
            None
        };

        let stem_ref = sym_label_stem.as_deref().or(inst_stem.as_deref());
        let (sppid_cls, variant_id, resolved_sym_path) =
            resolve_catalog_symbol_variant(inferred_cls_opt.as_deref(), stem_ref, inst_sym_path);
        let auth_ty = sppid_class_to_author_type(&sppid_cls, stem_ref.unwrap_or(""))
            .unwrap_or("EQUIPMENT")
            .to_string();

        let mut label_opt = indices
            .iter()
            .find_map(|&i| raw_ents[i].kv.get("label").cloned())
            .filter(|s| !s.trim().is_empty());
        let oid_opt = indices
            .iter()
            .find_map(|&i| raw_ents[i].kv.get("oid").cloned())
            .filter(|s| !s.trim().is_empty());

        let mut union_bbox: Option<(f64, f64, f64, f64)> = None;
        for &gi in &geom_indices {
            if let Some(b) = raw_ents[gi].bounds {
                union_bbox = Some(match union_bbox {
                    Some(u) => (u.0.min(b.0), u.1.min(b.1), u.2.max(b.2), u.3.max(b.3)),
                    None => b,
                });
            }
        }
        let bbox = union_bbox.unwrap_or_else(|| {
            let a = raw_ents[primary_idx].anchor.unwrap_or((50.0, 50.0));
            (a.0 - 3.0, a.1 - 3.0, a.0 + 3.0, a.1 + 3.0)
        });
        let center_at = ((bbox.0 + bbox.2) * 0.5, (bbox.1 + bbox.3) * 0.5);

        let mut tag_handles: Vec<Handle> = indices
            .iter()
            .copied()
            .filter(|&i| {
                raw_ents[i].is_text && !raw_ents[i].is_sym_label && raw_ents[i].handle != primary_h
            })
            .map(|i| raw_ents[i].handle)
            .collect();

        if label_opt.is_none()
            && !matches!(sppid_cls.as_str(), "PIDNote" | "PIDNozzle")
            && !bare_item_tags.is_empty()
        {
            let max_pair_d = ((bbox.2 - bbox.0).hypot(bbox.3 - bbox.1) * 0.65 + 14.0 * upm_doc)
                .min(35.0 * upm_doc);
            let best_ti = bare_item_tags
                .iter()
                .enumerate()
                .filter(|(_, bt)| !bt.used)
                .filter(|(_, bt)| {
                    bt.owner_graphic.as_ref().is_none_or(|owner| {
                        geom_indices
                            .iter()
                            .any(|&i| raw_ents[i].kv.get("graphic") == Some(owner))
                    })
                })
                .filter_map(|(ti, bt)| {
                    let d = (bt.at.0 - center_at.0).hypot(bt.at.1 - center_at.1);
                    (d <= max_pair_d).then_some((bt.owner_graphic.is_none(), d, ti))
                })
                .min_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)))
                .map(|(_, _, ti)| ti);
            if let Some(ti) = best_ti {
                bare_item_tags[ti].used = true;
                label_opt = Some(bare_item_tags[ti].text.clone());
                tag_handles.push(bare_item_tags[ti].handle);
            }
        }

        if tag_handles.is_empty() {
            if let Some(ref lbl) = label_opt {
                if let Some(extra) =
                    standalone_label_texts.remove(&(sppid_cls.clone(), lbl.clone()))
                {
                    tag_handles.extend(extra);
                }
            }
        }

        let existing = PidAuthor::load(doc, primary_h);
        let is_update = existing.is_some();
        let mut author = existing.unwrap_or_default();
        author.type_code = auth_ty.clone();

        if author.tag_source == "manual" {
            report.manual_tags_preserved += 1;
        } else if let Some(ref lbl) = label_opt {
            author.tag = lbl.clone();
            author.tag_source = "auto".to_string();
        } else if author.tag_source.is_empty() {
            author.tag_source = "auto".to_string();
        }
        if author.tag_status.is_empty() {
            author.tag_status = "ok".to_string();
        }

        if matches!(
            sppid_cls.as_str(),
            "PIDPipingComponent" | "PIDInlineInstrument"
        ) {
            author.topology = ROLE_FITTING.to_string();
            author.ports = VALVE_PORT_NAMES.join(",");
        } else if sppid_cls == "PIDBranchPoint" {
            author.topology = ROLE_CONNECTOR_OUT.to_string();
            author.ports = "连接点1".to_string();
        } else if author.ports.is_empty() {
            author.ports = "连接点1,连接点2".to_string();
        }

        let mut pmap = parse_props_map(&author.props);
        pmap.insert(
            "_source".to_string(),
            serde_json::Value::String("import:pid".to_string()),
        );
        pmap.insert(
            "_confidence".to_string(),
            serde_json::Value::String("1.00".to_string()),
        );
        if !pmap
            .get("_confidence_tier")
            .and_then(|v| v.as_str())
            .is_some_and(|t| t == "confirmed")
        {
            pmap.insert(
                "_confidence_tier".to_string(),
                serde_json::Value::String("high".to_string()),
            );
        }
        pmap.insert(
            "_sppid_class".to_string(),
            serde_json::Value::String(sppid_cls.clone()),
        );
        pmap.insert(
            "_variant_id".to_string(),
            serde_json::Value::String(variant_id),
        );
        pmap.insert(
            "_at".to_string(),
            serde_json::Value::String(format!("{:.4},{:.4}", center_at.0, center_at.1)),
        );
        pmap.insert(
            "_bbox".to_string(),
            serde_json::Value::String(format!(
                "{:.4},{:.4},{:.4},{:.4}",
                bbox.0, bbox.1, bbox.2, bbox.3
            )),
        );
        if geom_indices.len() > 1 {
            let mem_hex = geom_indices
                .iter()
                .map(|&gi| format!("{:X}", raw_ents[gi].handle.value()))
                .collect::<Vec<_>>()
                .join(",");
            pmap.insert(
                "_member_handles".to_string(),
                serde_json::Value::String(mem_hex),
            );
        }
        if !tag_handles.is_empty() {
            remember_source_tag(&mut pmap, &author.tag);
            let th_hex = tag_handles
                .iter()
                .map(|th| format!("{:X}", th.value()))
                .collect::<Vec<_>>()
                .join(",");
            pmap.insert(
                "_tag_handles".to_string(),
                serde_json::Value::String(th_hex),
            );
        }
        if let Some(oid_str) = oid_opt {
            pmap.insert(
                "_graphic_oid".to_string(),
                serde_json::Value::String(oid_str),
            );
        }
        if let Some(sp) = resolved_sym_path {
            pmap.insert("_symbol_path".to_string(), serde_json::Value::String(sp));
        }
        if sppid_cls == "PIDBranchPoint" {
            // Only the typed, UID-bound source field identifies the target, not the item label.
            let targets: BTreeSet<&str> = indices.iter()
                .filter_map(|&i| raw_ents[i].kv.get("opc_target").map(String::as_str))
                .filter(|s| !s.is_empty()).collect();
            if targets.len() == 1 {
                let target = targets.into_iter().next().unwrap();
                pmap.insert("_to_from_text".into(), serde_json::Value::String(target.into()));
                pmap.entry("对端图号".to_string()).or_insert_with(|| target.into());
                native_opc_targets.push((primary_h, target.to_owned()));
            }
        }
        author.props = serde_json::Value::Object(pmap).to_string();
        author.store(doc, primary_h);

        if is_update {
            report.updated_in_place += 1;
        } else {
            report.newly_promoted += 1;
        }

        let ports = vec![
            (bbox.0, center_at.1),
            (bbox.2, center_at.1),
            (center_at.0, bbox.1),
            (center_at.0, bbox.3),
            center_at,
        ];
        promoted_sym_owners.push((primary_h, ports));
    }

    if !pipe_candidates.is_empty() || !native_opc_targets.is_empty() {
        let upm = guess_units_per_mm(doc).max(1e-6);
        let snap_tol = 4.0 * upm;
        let mut topo = TopologyTable::load(doc);
        for (handle, target) in native_opc_targets {
            // Preserve any existing authored pairing. A target drawing is not a known peer.
            if topo.connector_by_handle(handle).is_none() {
                let mut record = ConnectorRecord::new(handle_text(handle), ConnectorKind::PipeOut, String::new());
                record.peer_drawing = Some(target);
                topo.upsert_connector(record);
            }
        }
        let mut by_line: BTreeMap<String, Vec<SemPipeItem>> = BTreeMap::new();
        for (lbl, pitem) in pipe_candidates {
            by_line.entry(lbl).or_default().push(pitem);
        }

        let snap_pt = |pt: (f64, f64)| -> SegmentEnd {
            let mut best: Option<(f64, Handle, usize)> = None;
            for (sh, ports) in &promoted_sym_owners {
                for (pi, &sp) in ports.iter().enumerate() {
                    let d = (pt.0 - sp.0).hypot(pt.1 - sp.1);
                    if d <= snap_tol && best.is_none_or(|(bd, _, _)| d < bd) {
                        best = Some((d, *sh, pi));
                    }
                }
            }
            if let Some((_, sh, pi)) = best {
                let pname = if pi % 2 == 0 {
                    VALVE_PORT_NAMES[0]
                } else {
                    VALVE_PORT_NAMES[1]
                };
                SegmentEnd::joined([pt.0, pt.1], sh, pname)
            } else {
                SegmentEnd::open([pt.0, pt.1])
            }
        };

        for (line_tag, items) in &by_line {
            let Some(first_item) = items.first() else {
                continue;
            };
            let first_h = first_item.handle;
            let mut lprops = BTreeMap::new();
            if let Some(parsed) = parse_sppid_line_number(line_tag) {
                lprops.insert("size".to_string(), parsed.nominal_diameter_attr);
                lprops.insert("fluid".to_string(), parsed.fluid_code);
                lprops.insert("spec".to_string(), parsed.materials_class);
            }
            if topo.pipe_lines.iter().all(|l| l.tag != *line_tag) {
                topo.append_line(line_tag, first_h, lprops.clone());
                report.pipe_lines_promoted += 1;
            }
            let run_tag = format!("{line_tag}-01");
            if topo.pipe_runs.iter().all(|r| r.tag != run_tag) {
                topo.append_run(line_tag, &run_tag, first_h, lprops, Vec::new());
                report.pipe_runs_promoted += 1;
            }

            for pitem in items {
                let ph = pitem.handle;
                let segs = &pitem.segs;
                let is_poly = pitem.is_poly;
                let mut enc = Vec::new();
                for &(a, b) in segs {
                    if (a.0 - b.0).hypot(a.1 - b.1) < 0.2 * upm {
                        continue;
                    }
                    topo.append_segment(&run_tag, ph, snap_pt(a), snap_pt(b));
                    report.pipe_segments_promoted += 1;
                    enc.push(format!(
                        "{:.4},{:.4},{:.4},{:.4}|{}",
                        a.0, a.1, b.0, b.1, line_tag
                    ));
                }
                if !enc.is_empty() {
                    let mut sa = PidAuthor::load(doc, ph).unwrap_or_default();
                    sa.type_code = TYPE_PIPE_SEGMENT.to_string();
                    sa.topology = ROLE_PIPE_SEGMENT.to_string();
                    let mut smap = parse_props_map(&sa.props);
                    smap.insert(
                        "_line_label".to_string(),
                        serde_json::Value::String(line_tag.clone()),
                    );
                    if is_poly || enc.len() > 1 {
                        smap.insert(
                            "_segments".to_string(),
                            serde_json::Value::String(enc.join(";")),
                        );
                    }
                    sa.props = serde_json::Value::Object(smap).to_string();
                    sa.store(doc, ph);
                }
            }
        }
        topo.store(doc);
    }

    let _ = refresh_duplicate_tag_statuses(doc);
    report
}

fn entity_world_anchor(ent: &EntityType) -> Option<(f64, f64)> {
    match ent {
        EntityType::Insert(ins) => Some((ins.insert_point.x, ins.insert_point.y)),
        EntityType::Circle(c) => Some((c.center.x, c.center.y)),
        EntityType::Arc(a) => Some((a.center.x, a.center.y)),
        EntityType::Text(t) => Some((t.insertion_point.x, t.insertion_point.y)),
        EntityType::MText(mt) => Some((mt.insertion_point.x, mt.insertion_point.y)),
        EntityType::Point(p) => Some((p.location.x, p.location.y)),
        EntityType::Line(ln) => {
            Some(((ln.start.x + ln.end.x) * 0.5, (ln.start.y + ln.end.y) * 0.5))
        }
        EntityType::LwPolyline(pl) if !pl.vertices.is_empty() => {
            let n = pl.vertices.len() as f64;
            let sx: f64 = pl.vertices.iter().map(|v| v.location.x).sum();
            let sy: f64 = pl.vertices.iter().map(|v| v.location.y).sum();
            Some((sx / n, sy / n))
        }
        _ => None,
    }
}

/// PIDREVIEW DEDUP numbers an existing duplicate with "-2", "-3", …
/// A standalone rename cannot claim this form without the original peer.
#[cfg(not(target_arch = "wasm32"))]
fn numbered_duplicate(doc: &Document, author: &PidAuthor, old: &str) -> bool {
    let Some(suffix) = author
        .tag
        .strip_prefix(old)
        .and_then(|s| s.strip_prefix('-'))
    else {
        return false;
    };
    if !suffix
        .parse::<usize>()
        .is_ok_and(|n| n >= 2 && n.to_string() == suffix)
    {
        return false;
    }
    doc.model_space_entities().any(|e| {
        PidAuthor::load(doc, e.common().handle).is_some_and(|peer| {
            peer.type_code == author.type_code
                && peer.tag == old
                && parse_props_map(&peer.props)
                    .get("_source_tag")
                    .and_then(|v| v.as_str())
                    == Some(old)
        })
    })
}

/// Validate paired edits before selecting either replay or a fresh export.
/// Re-establish the author decision against the current drawing. A copied
/// marker or a changed outline must never confer a nozzle on another object.
#[cfg(not(target_arch = "wasm32"))]
fn check_author_edits(
    doc: &Document,
    opts: &ConvertOptions,
) -> Result<BTreeMap<Handle, super::recognize::ConvertedSymbol>, String> {
    let mut persisted = BTreeMap::new();
    let mut decisions = BTreeSet::new();
    for e in doc.model_space_entities() {
        let h = e.common().handle;
        let Some(a) = PidAuthor::load(doc, h) else {
            continue;
        };
        let props = parse_props_map(&a.props);
        let field = |key: &str| props.get(key).and_then(|v| v.as_str());
        // An invalid replacement is a save error even if the drawing has
        // other edits and cannot use the single-label replay path.
        if a.tag_source == "manual"
            && a.topology == ROLE_FITTING
            && field("_source") == Some("convert:dxf")
            && field("_sppid_class") == Some("PIDPipingComponent")
            && field("_tag_handles").and_then(parse_handle).is_some()
        {
            if let Some(old) = field("_source_tag")
                .filter(|old| *old != a.tag && !numbered_duplicate(doc, &a, old))
            {
                super::valve_notes::check_rename(old, &a.tag)
                    .map_err(|reason| format!("对象 {:X} · {reason}", h.value()))?;
            }
        }
        let Some(tag) = field("_reviewed_receiver") else {
            continue;
        };
        decisions.insert(tag.to_owned());
        persisted.insert(h, (a, props));
    }
    if decisions.is_empty() && opts.reviewed_new_receiver.is_none() {
        return Ok(BTreeMap::new());
    }
    let why = "审定设备、管口或源图已变化，请重新核对后升格。";
    let tag = decisions.first().ok_or(why)?;
    if decisions.len() != 1
        || opts
            .reviewed_new_receiver
            .as_ref()
            .is_some_and(|t| t != tag)
        || !opts.wants_dual_pid()
        || opts.external_props_path.is_some()
    {
        return Err(why.into());
    }
    let mut rec = recognise_sppid_sheet(doc, default_legend_class_map(), opts.thresholds);
    let count = rec.symbols.len();
    let catalog = resolve_effective_class_map(opts)?;
    super::recognize::reviewed_receiver::append(doc, &mut rec, tag, &catalog)?;
    let mut checked = BTreeMap::new();
    for sym in rec.symbols.into_iter().skip(count) {
        let h = Handle::new(sym.entity_handle.ok_or(why)?);
        let (a, props) = persisted.remove(&h).ok_or(why)?;
        let bbox = props
            .get("_bbox")
            .and_then(|s| s.as_str())
            .and_then(parse_quad_f64)
            .ok_or(why)?;
        if a.tag != sym.tag.as_deref().unwrap_or_default()
            || props.get("_reviewed_members") != Some(&serde_json::json!(sym.member_handles))
            || props.get("_sppid_class").and_then(|v| v.as_str()) != Some(sym.sppid_class.as_str())
            || props.get("_variant_id").and_then(|v| v.as_str()) != sym.variant_id.as_deref()
            || props.get("_symbol_path").and_then(|v| v.as_str()) != sym.symbol_path.as_deref()
            || (bbox.0 - sym.bbox.0).abs() > 0.0001
            || (bbox.1 - sym.bbox.1).abs() > 0.0001
            || (bbox.2 - sym.bbox.2).abs() > 0.0001
            || (bbox.3 - sym.bbox.3).abs() > 0.0001
        {
            return Err(why.into());
        }
        checked.insert(h, sym);
    }
    if !persisted.is_empty() {
        return Err(why.into());
    }
    Ok(checked)
}

#[cfg(not(target_arch = "wasm32"))]
fn parse_pair_f64(raw: &str) -> Option<(f64, f64)> {
    let mut it = raw.split(',');
    let x = it.next()?.trim().parse::<f64>().ok()?;
    let y = it.next()?.trim().parse::<f64>().ok()?;
    Some((x, y))
}

fn parse_quad_f64(raw: &str) -> Option<(f64, f64, f64, f64)> {
    let mut it = raw.split(',');
    let a = it.next()?.trim().parse::<f64>().ok()?;
    let b = it.next()?.trim().parse::<f64>().ok()?;
    let c = it.next()?.trim().parse::<f64>().ok()?;
    let d = it.next()?.trim().parse::<f64>().ok()?;
    Some((a, b, c, d))
}

/// Reconcile `TopologyTable` and `PID_AUTHOR` tag uniqueness after moving/deleting/editing entities (`L2-4 / L2-5`).
pub fn sync_author_after_edit(doc: &mut Document) -> AuthorSyncReport {
    let mut topo = TopologyTable::load(doc);
    let mut pruned_records = topo.prune(doc);

    let before_fit = topo.fittings.len();
    topo.fittings
        .retain(|f| parse_handle(&f.handle).is_some_and(|h| PidAuthor::load(doc, h).is_some()));
    pruned_records += before_fit.saturating_sub(topo.fittings.len());

    let before_conn = topo.connectors.len();
    topo.connectors
        .retain(|c| parse_handle(&c.handle).is_some_and(|h| PidAuthor::load(doc, h).is_some()));
    pruned_records += before_conn.saturating_sub(topo.connectors.len());

    let living: BTreeSet<_> = topo
        .pipe_segments
        .iter()
        .map(|s| s.handle.as_str())
        .collect();
    for fitting in &mut topo.fittings {
        for bound in fitting.ports.values_mut() {
            if bound.as_deref().is_some_and(|s| !living.contains(s)) {
                *bound = None;
            }
        }
    }

    let mut cleared_dangling_peers = 0usize;
    let mut updated_moved_endpoints = ownership::sync_moved_fittings(doc, &mut topo);

    for seg in &mut topo.pipe_segments {
        for end_slot in [&mut seg.start, &mut seg.end] {
            let Some(peer_str) = end_slot.peer.clone() else {
                continue;
            };
            let Some((h_hex, _port_name)) = peer_str.split_once(':') else {
                end_slot.peer = None;
                cleared_dangling_peers += 1;
                continue;
            };
            let Some(peer_h) = parse_handle(h_hex) else {
                end_slot.peer = None;
                cleared_dangling_peers += 1;
                continue;
            };
            if PidAuthor::load(doc, peer_h).is_none() {
                end_slot.peer = None;
                cleared_dangling_peers += 1;
                continue;
            }
            let Some(peer_ent) = doc.get_entity(peer_h) else {
                end_slot.peer = None;
                cleared_dangling_peers += 1;
                continue;
            };
            // Named fitting ports are updated as a reciprocal pair. Never move
            // an individual pipe end to the centre of a wide symbol.
            if PidAuthor::load(doc, peer_h).is_some_and(|a| a.topology == ROLE_FITTING) {
                continue;
            }
            if let Some(anchor) = entity_world_anchor(peer_ent) {
                let d = (end_slot.point[0] - anchor.0).hypot(end_slot.point[1] - anchor.1);
                if d > 25.0 {
                    end_slot.point = [anchor.0, anchor.1];
                    updated_moved_endpoints += 1;
                }
            }
        }
    }

    topo.store(doc);
    let duplicated_tags = refresh_duplicate_tag_statuses(doc);

    AuthorSyncReport {
        pruned_records,
        cleared_dangling_peers,
        updated_moved_endpoints,
        duplicated_tags,
    }
}

type EditorSpan = ((f64, f64), (f64, f64));

/// E01 records a page marker's local host on the marker. The publisher reads
/// the relationship from the segment end. Reconcile those two views only in
/// the export snapshot, without treating a remote sheet label as a connection.
fn editor_export_topology(
    doc: &Document,
    topo: &mut TopologyTable,
    split_hosts: &BTreeMap<String, Vec<EditorSpan>>,
) {
    let mut claims = BTreeMap::new();
    for marker in &topo.connectors {
        let Some(kind) = marker.kind_of() else {
            continue;
        };
        if kind.host_role() != crate::pid::topology::ROLE_PIPE_LINE
            || marker.line_tag.trim().is_empty()
        {
            continue;
        }
        let Some(handle) = parse_handle(&marker.handle) else {
            continue;
        };
        let Some(EntityType::Circle(circle)) = doc.get_entity(handle) else {
            continue;
        };
        let Some(author) = PidAuthor::load(doc, handle) else {
            continue;
        };
        if author.topology != kind.role() || author.type_code != kind.type_code() {
            continue;
        }
        let Some(owner) = parse_handle(&author.owner) else {
            continue;
        };
        let Some(EntityType::Line(line)) = doc.get_entity(owner) else {
            continue;
        };
        let mut hosts = topo
            .pipe_segments
            .iter()
            .enumerate()
            .filter(|(_, seg)| seg.handle == author.owner);
        let Some((index, seg)) = hosts.next() else {
            continue;
        };
        if hosts.next().is_some() {
            continue;
        }
        let Some(host) = PidAuthor::load(doc, owner) else {
            continue;
        };
        if host.topology != ROLE_PIPE_SEGMENT
            || !topo.pipe_runs.iter().any(|run| {
                run.handle == host.owner
                    && run.tag == seg.run_tag
                    && run.line_tag == marker.line_tag
                    && run.segments.contains(&seg.handle)
            })
        {
            continue;
        }
        let matches = |p: [f64; 2], x: f64, y: f64| (p[0] - x).hypot(p[1] - y) < 1e-6;
        if !matches(seg.start.point, line.start.x, line.start.y)
            || !matches(seg.end.point, line.end.x, line.end.y)
        {
            continue;
        }
        let start = matches(seg.start.point, circle.center.x, circle.center.y);
        let end = matches(seg.end.point, circle.center.x, circle.center.y);
        if start == end {
            continue;
        }
        claims
            .entry((index, start))
            .and_modify(|v| *v = None)
            .or_insert(Some(handle));
    }
    for ((index, start), claim) in claims {
        let Some(marker) = claim else { continue };
        let seg = &mut topo.pipe_segments[index];
        let end = if start { &mut seg.start } else { &mut seg.end };
        if end.peer.is_none() {
            *end = SegmentEnd::joined(end.point, marker, "OPC");
        }
    }

    if split_hosts.is_empty() {
        return;
    }
    // Keep each original binding on just its outermost piece. Interior cut
    // points are open to the publisher's branch synthesis. Never repair a
    // stale source segment by inventing bindings from proximity.
    let mut segments = Vec::with_capacity(topo.pipe_segments.len() + split_hosts.len());
    for host in topo.pipe_segments.drain(..) {
        let Some(spans) = split_hosts.get(&host.handle) else {
            segments.push(host);
            continue;
        };
        let start = host.start.point;
        let end = host.end.point;
        if spans[0].0 != (start[0], start[1]) || spans[spans.len() - 1].1 != (end[0], end[1]) {
            segments.push(host);
            continue;
        }
        for (i, &(a, b)) in spans.iter().enumerate() {
            let mut part = host.clone();
            if i != 0 {
                part.start = SegmentEnd::open([a.0, a.1]);
            }
            if i + 1 != spans.len() {
                part.end = SegmentEnd::open([b.0, b.1]);
            }
            segments.push(part);
        }
    }
    topo.pipe_segments = segments;
}

/// Split only the exported representation at a declared branch start. A crossing
/// with no branch endpoint, or an endpoint on another line, stays disconnected.
fn editor_spans(
    table: &TopologyTable,
    handle: document::Handle,
    a: (f64, f64),
    b: (f64, f64),
) -> Vec<EditorSpan> {
    let Some(host) = table.segment_by_handle(handle) else {
        return vec![(a, b)];
    };
    let Some(run) = table.pipe_runs.iter().find(|r| r.tag == host.run_tag) else {
        return vec![(a, b)];
    };
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length2 = dx * dx + dy * dy;
    if length2 <= 1e-12 {
        return vec![];
    }
    let mut cuts = vec![(0.0, a), (1.0, b)];
    for sibling in table
        .pipe_runs
        .iter()
        .filter(|r| r.line_tag == run.line_tag && r.tag != run.tag)
    {
        let Some(segment) = sibling.segments.first().and_then(|h| {
            table
                .pipe_segments
                .iter()
                .find(|s| &s.handle == h && s.run_tag == sibling.tag)
        }) else {
            continue;
        };
        if segment.start.peer.is_some() {
            continue;
        }
        let [x, y] = segment.start.point;
        let pos = ((x - a.0) * dx + (y - a.1) * dy) / length2;
        if pos > 1e-9 && pos < 1. - 1e-9 && (x - a.0 - pos * dx).hypot(y - a.1 - pos * dy) < 1e-7 {
            cuts.push((pos, (x, y)));
        }
    }
    cuts.sort_by(|x, y| x.0.total_cmp(&y.0));
    cuts.dedup_by(|x, y| (x.0 - y.0).abs() < 1e-9);
    cuts.windows(2).map(|v| (v[0].1, v[1].1)).collect()
}

/// Extract unified `ExportDrawing` + `DualConvertBundle` directly from `PID_AUTHOR` + `TopologyTable`
/// and write synchronized `_Data.xml` + `_Meta.xml` + `.pid` (`M5` / `L2-7` / `L6-2`).
#[cfg(not(target_arch = "wasm32"))]
pub fn save_author_document_to_dual(
    doc: &Document,
    doc_name: &str,
    opts: &ConvertOptions,
) -> Result<DualConvertBundle, String> {
    use crate::io::pid_write::{
        AddedAttributeSpec, AddedSymbolSpec, PidWriteIncrements, SeedOidPool,
    };
    use pid_parse::{PidWriter, WritePlan};

    // Direct callers can edit PID_AUTHOR without using the property panel.
    // Resolve safe pending labels on a private export snapshot only.
    let mut snapshot;
    let doc = match crate::pid::propagate::gate_save(doc) {
        Ok(()) => doc,
        Err(crate::pid::propagate::PidError::Tag(
            crate::pid::tag_engine::TagError::UnresolvedText { .. },
        )) => {
            snapshot = doc.clone();
            sync_paired_canvas_tag_texts(&mut snapshot);
            crate::pid::propagate::gate_save(&snapshot).map_err(|e| e.to_string())?;
            &snapshot
        }
        Err(e) => return Err(e.to_string()),
    };
    let upm = guess_units_per_mm(doc).max(1e-6);
    let reviewed = check_author_edits(doc, opts)?;
    if let Some((rec, options)) = replay::replay(doc, opts, &reviewed) {
        return super::export::convert_recognized(doc, doc_name, &options, Some(rec));
    }
    let mut seed_opt = if opts.wants_dual_pid() {
        Some(load_configured_seed(doc, opts)?)
    } else {
        None
    };
    // 图框和标题栏用谁的、页面多大：原图自己画了图框的，模板自带的图框这就从种子包里拿掉
    let paper = SourcePaper::of(doc);
    let border = seed_opt
        .as_mut()
        .map(|(seed_pkg, _)| SheetBorder::settle(doc, &paper, seed_pkg));

    let mut alloc = UidAllocator::new(&opts.plant, doc_name);
    if let Some((ref seed_pkg, _)) = seed_opt {
        // 新图形的编号排在图纸的编号段里已用编号的后面，和 SPPID 自己存的图一样
        let pool = SeedOidPool::from_seed(seed_pkg);
        alloc.reserve_graphic_oids(pool.next_graphic_oid(), pool.used_oids());
    }

    let doc_uid = alloc.alloc_primary_uid(None, &format!("author_doc:{doc_name}"));
    let mut dwg = ExportDrawing::new(&opts.plant, &doc_uid, doc_name);
    let mut exported_by_class: BTreeMap<String, usize> = BTreeMap::new();
    let mut endpoints: Vec<SymbolEndpointRef> = Vec::new();

    struct AuthorSymDraw {
        graphic_oid: u32,
        at: (f64, f64),
        graphic: (f64, f64, f64, f64),
        entity: Handle,
        sym_path: String,
        label: Option<String>,
        /// 原图里属于它的实体：升格时记下的位号文字和画它的那些实体（圆圈仪表圈里的字）。
        lettered: Vec<u64>,
    }
    let mut sym_draws: Vec<AuthorSymDraw> = Vec::new();
    let mut recovered_items = Vec::new();
    let mut valve_inputs = super::valve_properties::Inputs::default();
    let mut topo = TopologyTable::load(doc);
    // 写进 .pid 的位号文字，核对图面时要知道它们各自照的是原图哪处字
    let mut placed_labels: Vec<PlacedLabel> = Vec::new();
    let mut drawn_sources = Vec::new();
    let mut loose = LooseCensus::default();
    let mut run_inputs: Vec<PipeRunInput> = Vec::new();
    // Before joining, each span still owns exactly one source entity.
    let mut seg_entities: Vec<Vec<Option<u64>>> = Vec::new();

    let handles_and_geom: Vec<_> = doc
        .model_space_entities()
        .map(|ent| {
            let h = ent.common().handle;
            let anchor = entity_world_anchor(ent);
            let segs = polyline_or_line_segments(ent);
            let blk = match ent {
                EntityType::Insert(ins) => ins.block_name.clone(),
                EntityType::Line(_) => "LINE".to_string(),
                EntityType::Circle(_) => "CIRCLE".to_string(),
                EntityType::LwPolyline(_) => "LWPOLYLINE".to_string(),
                EntityType::Text(_) => "TEXT".to_string(),
                _ => String::new(),
            };
            (h, blk, anchor, segs)
        })
        .collect();

    let editor = crate::pid::graph_data::load(doc, "PID_E01_SHEET").is_some();
    let editor_table = editor.then_some(&topo);
    let mut split_hosts = BTreeMap::new();
    for (h, blk_name, pt_opt, poly_segs) in handles_and_geom {
        let Some(auth) = PidAuthor::load(doc, h) else {
            continue;
        };
        let pmap = parse_props_map(&auth.props);
        if pmap.contains_key("_mapping_blocked") {
            return Err(format!("图例映射缺少交付变体，请核对对象 {:X}", h.value()));
        }

        if auth.topology == ROLE_PIPE_SEGMENT || auth.type_code == TYPE_PIPE_SEGMENT {
            if let Some(raw_segs) = pmap.get("_segments").and_then(|v| v.as_str()) {
                for entry in raw_segs.split(';').filter(|s| !s.trim().is_empty()) {
                    let (coords_str, lbl_opt) = match entry.split_once('|') {
                        Some((c, l)) => (c, (!l.trim().is_empty()).then(|| l.trim().to_string())),
                        None => (entry, None),
                    };
                    if let Some((ax, ay, bx, by)) = parse_quad_f64(coords_str) {
                        let goid = alloc.alloc_graphic_oid(None);
                        run_inputs.push(PipeRunInput {
                            start: (ax, ay),
                            end: (bx, by),
                            line_label: lbl_opt,
                            graphic_oid: Some(goid),
                        });
                        seg_entities.push(vec![Some(h.value())]);
                    }
                }
            } else if !poly_segs.is_empty() {
                let lbl = pmap
                    .get("_line_label")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .or_else(|| {
                        let table = editor_table?;
                        let seg = table.segment_by_handle(h)?;
                        table
                            .pipe_runs
                            .iter()
                            .find(|r| r.tag == seg.run_tag)
                            .map(|r| r.line_tag.clone())
                    });
                let spans = poly_segs.into_iter().flat_map(|(a, b)| match editor_table {
                    Some(table) => {
                        let spans = editor_spans(table, h, a, b);
                        if spans.len() > 1 {
                            split_hosts.insert(handle_text(h), spans.clone());
                        }
                        spans
                    }
                    None => vec![(a, b)],
                });
                for (a, b) in spans {
                    let goid = alloc.alloc_graphic_oid(None);
                    run_inputs.push(PipeRunInput {
                        start: a,
                        end: b,
                        line_label: lbl.clone(),
                        graphic_oid: Some(goid),
                    });
                    seg_entities.push(vec![Some(h.value())]);
                }
            }
            continue;
        }

        let stored_at = pmap
            .get("_at")
            .and_then(|v| v.as_str())
            .and_then(parse_pair_f64);
        let Some(at) = stored_at.or(pt_opt) else {
            continue;
        };
        let connector = editor_table
            .and_then(|table| table.connector_by_handle(h))
            .filter(|c| {
                c.kind_of().is_some_and(|kind| {
                    kind.role() == auth.topology && kind.type_code() == auth.type_code
                })
            });
        if crate::pid::valve::by_kind(&auth.type_code).is_some()
            || pmap.contains_key("_valve_kind")
            || pmap
                .get("_symbol_path")
                .and_then(|v| v.as_str())
                .and_then(crate::pid::valve::by_path)
                .is_some()
        {
            super::valve_properties::require_selectors(&pmap)
                .map_err(|reason| format!("对象 {:X} · {reason}", h.value()))?;
        }
        let explicit_cls = pmap
            .get("_sppid_class")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let (sppid_cls, default_vid) = match explicit_cls {
            _ if connector.is_some() => {
                ("PIDBranchPoint".to_owned(), "PIDBranchPoint#01".to_owned())
            }
            Some(c) => {
                let vid = format!("{c}#01");
                (c, vid)
            }
            None => match author_type_to_sppid_fallback(&auth.type_code) {
                Some((c, v)) => (c.to_string(), v.to_string()),
                None => continue,
            },
        };
        let variant_id = pmap
            .get("_variant_id")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or(default_vid);
        let sym_path = pmap
            .get("_symbol_path")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .or_else(|| {
                default_class_map()
                    .variants
                    .iter()
                    .find(|v| v.class == sppid_cls && v.variant_id == variant_id)
                    .and_then(|v| {
                        if let Some(c) = connector {
                            let signal =
                                c.kind_of()?.host_role() == crate::pid::topology::ROLE_SIGNAL_LINE;
                            v.symbol_paths
                                .iter()
                                .find(|p| {
                                    p.starts_with(if signal {
                                        "Instrumentation\\"
                                    } else {
                                        "Piping\\"
                                    })
                                })
                                .cloned()
                        } else {
                            v.symbol_paths.first().cloned()
                        }
                    })
            })
            .unwrap_or_else(|| format!("Symbols\\{blk_name}.sym"));

        let uid = alloc.alloc_primary_uid(None, &format!("author_sym:{:X}", h.value()));
        let goid = alloc.alloc_graphic_oid(None);

        let mut attrs: BTreeMap<(String, String), String> = BTreeMap::new();
        let mut tf_txt = pmap
            .get("对端图号")
            .or_else(|| pmap.get("_to_from_text"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        if sppid_cls == "PIDBranchPoint" {
            if let Some(c) = topo.connector_by_handle(h) {
                tf_txt = c.peer_drawing.clone();
            }
            if let Some(ref tf) = tf_txt {
                attrs.insert(
                    ("IOffpageConnector".to_string(), "ToFromText".to_string()),
                    tf.clone(),
                );
            }
        }
        if sppid_cls == "PIDPipingComponent"
            && pmap.get("_source_reused").and_then(|v| v.as_bool()) == Some(true)
        {
            super::valve_notes::apply_reuse(&mut attrs);
        }
        if let Some(model) = pmap.get("_valve_model").and_then(|v| v.as_str()) {
            attrs.insert(
                ("IPipingComponent".into(), "PipModelCode".into()),
                model.to_owned(),
            );
        }
        if let Some(nd) = pmap
            .get("公称直径")
            .or_else(|| pmap.get("_nominal_diameter"))
            .and_then(|v| v.as_str())
        {
            attrs.insert(
                (
                    "IPipeCrossSectionItem".to_string(),
                    "NominalDiameter".to_string(),
                ),
                nd.to_string(),
            );
        }

        let name_opt = if auth.tag.trim().is_empty() {
            None
        } else {
            Some(auth.tag.clone())
        };
        let mut item = ExportItem {
            uid: uid.clone(),
            class: sppid_cls.clone(),
            name: name_opt.clone(),
            description: pmap.get("说明").and_then(|v| v.as_str()).map(str::to_owned),
            variant_id: Some(variant_id),
            symbol_path: Some(sym_path.clone()),
            graphic_oids: vec![goid],
            attributes: attrs,
        };
        populate_item_tag_attributes(&mut item);
        valve_inputs.authored(&item, &auth.type_code, &pmap);

        *exported_by_class.entry(sppid_cls.clone()).or_default() += 1;
        let bbox = pmap
            .get("_bbox")
            .and_then(|v| v.as_str())
            .and_then(parse_quad_f64)
            .unwrap_or_else(|| {
                let r = 4.0 * upm;
                (at.0 - r, at.1 - r, at.0 + r, at.1 + r)
            });
        let ports = if pmap
            .get("_recognition_basis")
            .and_then(|s| s.as_str())
            .is_some_and(|v| v.starts_with("schedule ") || v == "shape labelled pipe gap")
        {
            Vec::new()
        } else if let Some(sym) = reviewed.get(&h) {
            sym.ports.clone()
        } else {
            vec![
                (bbox.0, at.1),
                (bbox.2, at.1),
                (at.0, bbox.1),
                (at.0, bbox.3),
                at,
            ]
        };
        endpoints.push(SymbolEndpointRef {
            symbol_uid: uid,
            sppid_class: sppid_cls,
            bbox,
            ports,
        });
        let handles_in = |key: &str| -> Vec<u64> {
            pmap.get(key)
                .and_then(|v| v.as_str())
                .map(|raw| {
                    raw.split(',')
                        .filter_map(|hex| u64::from_str_radix(hex.trim(), 16).ok())
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut lettered = handles_in("_tag_handles");
        if let Some(source) = pmap.get("_recognition_basis").and_then(|v| v.as_str()) {
            recovered_items.push(super::export::RecoveredItem {
                tag: auth.tag.clone(),
                class: item.class.clone(),
                source: source.to_owned(),
                owner: handle_text(h),
                labels: lettered.iter().map(|v| format!("{v:X}")).collect(),
                at,
                confidence: pmap
                    .get("_confidence")
                    .and_then(|v| v.as_str())
                    .and_then(|v| v.parse().ok())
                    .unwrap_or_default(),
            });
        }
        lettered.extend(handles_in("_member_handles"));
        sym_draws.push(AuthorSymDraw {
            graphic_oid: goid,
            at,
            graphic: bbox,
            entity: h,
            sym_path,
            label: name_opt.or(tf_txt),
            lettered,
        });
        dwg.items.push(item);
    }

    // Preserve the same junction tolerance as direct export. A widened radius
    // can collect both ends of a short branch into one apparent crossing.
    let snap_tol = opts.snap_tol_mm * upm;
    if editor {
        editor_export_topology(doc, &mut topo, &split_hosts);
    }
    let mut bindings = ownership::export_bindings(
        doc,
        &topo,
        &mut run_inputs,
        &seg_entities,
        sym_draws.iter().map(|draw| draw.entity),
        &mut endpoints,
        snap_tol,
    );
    let run_lines: Vec<Stroke> = if editor {
        ownership::rejoin_straight_runs(&mut run_inputs, &mut seg_entities, &mut bindings);
        run_inputs.iter().map(|r| vec![r.start, r.end]).collect()
    } else {
        paths::join(
            doc,
            &topo,
            &mut run_inputs,
            &mut seg_entities,
            &mut bindings,
        )
    };
    let mut piping_stats = crate::io::pid_publish::relations::synthesize_bound_network(
        &mut dwg,
        &mut alloc,
        &endpoints,
        &run_inputs,
        snap_tol,
        Some(&bindings),
    )?;
    // Ensure lines in TopologyTable are also represented as PIDPipeline items
    let mut existing_pipes: BTreeSet<String> = dwg
        .items
        .iter()
        .filter(|i| i.class == "PIDPipeline")
        .filter_map(|i| i.name.clone())
        .collect();
    for pl in &topo.pipe_lines {
        // The editor's assigned line number can be shorter than an imported SPPID label.
        // Only accept the persisted, authored line with its own existing run.
        let name = parse_sppid_line_number(&pl.tag)
            .map(|n| n.pipeline_name())
            .or_else(|| {
                if !editor {
                    return None;
                }
                let h = crate::pid::topology::parse_handle(&pl.handle)?;
                let meta = PidAuthor::load(doc, h)?;
                (meta.topology == crate::pid::topology::ROLE_PIPE_LINE
                    && !pl.tag.trim().is_empty()
                    && meta.tag == pl.tag
                    && topo
                        .pipe_runs
                        .iter()
                        .any(|run| run.line_tag == pl.tag && pl.runs.contains(&run.tag)))
                .then(|| pl.tag.clone())
            });
        if let Some(pname) = name {
            if existing_pipes.insert(pname.clone()) {
                let puid = pipeline_uid(&dwg.plant, &pname);
                dwg.items.push(ExportItem {
                    uid: puid,
                    class: "PIDPipeline".to_string(),
                    name: Some(pname),
                    ..Default::default()
                });
                piping_stats.pipelines += 1;
            }
        }
    }

    let external_props_applied = apply_configured_external_props(&mut dwg, opts)?;
    if external_props_applied.is_some() {
        valve_inputs.validate_overlay(&dwg.items)?;
    }

    let mut authored_title =
        if !editor && !topo.pipe_segments.is_empty() && !has_native_pid_semantics(doc) {
            recognise_sppid_sheet(doc, default_legend_class_map(), opts.thresholds).title_block
        } else {
            TitleBlockInfo::default()
        };
    // A short editor line number is an explicit owner, not a parsed SPPID label.
    // Attach only connectors created from this sheet's authored segments.
    if editor {
        let line_uids: BTreeMap<_, _> = dwg
            .items
            .iter()
            .filter(|item| item.class == "PIDPipeline")
            .filter_map(|item| Some((item.name.clone()?, item.uid.clone())))
            .collect();
        let mut linked: BTreeSet<_> = dwg
            .relations
            .iter()
            .filter(|r| r.def_uid == "PipingConnectors")
            .map(|r| r.uid1.clone())
            .collect();
        let by_graphic: BTreeMap<_, _> = dwg
            .items
            .iter()
            .filter(|item| item.class == "PIDPipingConnector")
            .flat_map(|item| {
                item.graphic_oids
                    .iter()
                    .map(move |oid| (*oid, item.uid.clone()))
            })
            .collect();
        for span in &run_inputs {
            let Some(connector) = span.graphic_oid.and_then(|oid| by_graphic.get(&oid)) else {
                continue;
            };
            let Some(line) = span
                .line_label
                .as_ref()
                .and_then(|name| line_uids.get(name))
            else {
                continue;
            };
            if linked.insert(connector.clone()) {
                dwg.relations.push(crate::io::pid_publish::ExportRelation {
                    def_uid: "PipingConnectors".into(),
                    uid1: connector.clone(),
                    uid2: line.clone(),
                    order_value: None,
                });
            }
        }
    }
    // Count final endpoint relations once, including the authored short-line bindings.
    let (dead_end_attribution, opc_labels) =
        super::export::published_endpoint_census(&dwg, &endpoints, &run_inputs, snap_tol)?;
    let offpage_connectors = dwg
        .items
        .iter()
        .filter(|item| item.class == "PIDBranchPoint")
        .map(|item| super::export::OffpageConnectorEntry {
            uid: item.uid.clone(),
            target_dwg_number: item
                .attributes
                .get(&("IOffpageConnector".into(), "ToFromText".into()))
                .cloned(),
            description: item.description.clone(),
            line_label: opc_labels.get(&item.uid).cloned(),
        })
        .collect();

    for (key, value) in super::recognize::title_block_fields(doc) {
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match key {
            "drawing_number" => authored_title.drawing_number = Some(value.to_owned()),
            "drawing_title" => authored_title.drawing_title = Some(value.to_owned()),
            "revision" => authored_title.revision = Some(value.to_owned()),
            _ => {}
        }
    }
    let sym_total: usize = exported_by_class.values().sum();
    let eff_map = resolve_effective_class_map(opts)?;
    let mut report = ConvertSheetReport {
        valve_reviews: valve_inputs.reviews(&dwg.items, &eff_map),
        recovered_items,
        working_copy: None,
        receiver_review: reviewed
            .values()
            .find(|v| v.sppid_class == "PIDProcessVessel")
            .and_then(|sym| {
                super::recognize::reviewed_receiver::review::inspect(doc, &sym.member_handles)
            }),
        drawing_name: doc_name.to_string(),
        doc_uid: doc_uid.clone(),
        plant: opts.plant.clone(),
        title_block: authored_title,
        confidence_summary: ConfidenceSummary {
            high: sym_total,
            medium: 0,
            low: 0,
            ignored_blocks: 0,
            unmapped_blocks: 0,
        },
        exported_by_class,
        variant_resolution: VariantResolutionSummary::default(),
        piping_synthesis: piping_stats,
        pipe_network_census: PipeNetworkCensus {
            labeled_runs: if editor {
                topo.pipe_runs
                    .iter()
                    .filter(|r| !r.line_tag.trim().is_empty())
                    .count()
            } else {
                0
            },
            unlabeled_runs: if editor {
                topo.pipe_runs
                    .iter()
                    .filter(|r| r.line_tag.trim().is_empty())
                    .count()
            } else {
                0
            },
            dead_end_attribution,
            ..Default::default()
        },
        offpage_connectors,
        total_items_written: dwg.items.len(),
        total_relations_written: dwg.relations.len(),
        skipped_items: Vec::new(),
        external_props_applied,
        pid_verification: None,
    };

    let (mut publish, var_res) = export_drawing_bundle_with_map(&dwg, &eff_map)?;
    report.variant_resolution = var_res;

    let pid_bytes = if let (Some((seed_pkg, inferred_tpl)), Some(border)) =
        (seed_opt.as_mut(), border.as_ref())
    {
        let page_mm = border.page_mm;
        let (line_style_id, text_style_id) = pick_seed_style_ids(seed_pkg);
        let rep_uid_map = compute_representation_uid_map(&dwg);
        let item_by_goid: BTreeMap<u32, &ExportItem> = dwg
            .items
            .iter()
            .flat_map(|it| it.graphic_oids.iter().copied().map(move |oid| (oid, it)))
            .collect();

        let layout = SheetLayout::new(&paper, page_mm);
        let sym_dir = opts
            .sym_library_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let mut placer = SymbolPlacer::new(sym_dir.as_deref());
        // 位号照原图的字写
        let lettering = Lettering::of(doc);
        let mut labels = LabelWriter::new(&lettering, &layout, page_mm, text_style_id);

        let mut inc = PidWriteIncrements {
            doc_uid: Some(doc_uid.clone()),
            plant_name: Some(opts.plant.clone()),
            template_name: inferred_tpl.clone(),
            paper_mm: border.paper_mm(),
            ..Default::default()
        };

        let mut barrel = None;
        let mut placed_faces = Vec::new();
        for sd in &sym_draws {
            let mut pose = placer.pose(doc, &layout, &sd.sym_path, sd.graphic, Some(sd.entity));
            if let Some(sym) = reviewed.get(&sd.entity) {
                use super::recognize::reviewed_receiver::placement;
                let library = sym_dir.as_deref().ok_or("审定设备缺少符号库。")?;
                if sym.sppid_class == "PIDProcessVessel" {
                    barrel = Some(placement::fit(doc, sym, library, &layout, &mut pose)?);
                } else {
                    let port = *sym.ports.first().ok_or("缺少法兰外端。")?;
                    placement::fit_nozzle(library, sym.bbox, port, &layout, &mut pose)?;
                    let (a, b, c, d) = sym.bbox;
                    let (left, low) = layout.map((a, b));
                    let (right, high) = layout.map((c, d));
                    placed_faces.push((
                        (left, low, right, high),
                        layout.map(port).1,
                        pose.insertion_mm,
                    ));
                }
            }
            inc.symbols.push(AddedSymbolSpec {
                preferred_oid: Some(sd.graphic_oid),
                symbol_rel_path: sd.sym_path.clone(),
                insertion_mm: pose.insertion_mm,
                rotation_rad: pose.rotation_rad,
                mirrored: pose.mirrored,
                scale: pose.scale,
                style_ref: line_style_id,
            });
            labels.owned_symbol_label(sd.graphic_oid, &sd.lettered, sd.label.as_deref(), sd.at);
            if let Some(item) = item_by_goid.get(&sd.graphic_oid) {
                let rep_uid = rep_uid_map
                    .get(&(item.uid.clone(), sd.graphic_oid))
                    .cloned()
                    .ok_or_else(|| format!("missing rep UID for {}", item.uid))?;
                inc.attributes.push(AddedAttributeSpec {
                    described_graphic_oid: sd.graphic_oid,
                    model_uid: item.uid.clone(),
                    representation_uid: rep_uid,
                    sppid_class: item.class.clone(),
                    drawing_no: doc_name.to_string(),
                    item_tag: item.name.clone(),
                });
            }
        }

        let used: BTreeSet<u64> = sym_draws
            .iter()
            .flat_map(|sd| expand_author_member_handles(doc, &[sd.entity]))
            .map(|handle| handle.value())
            .collect();
        let loose_strokes = LooseStrokes::new(doc, &paper, &border.frame, &used, &run_lines)
            .made_from(&seg_entities)
            .scaled(layout.mm_per_unit());
        let mut drawn_runs = Vec::new();
        for ((run, points), looks) in run_inputs
            .iter()
            .zip(&run_lines)
            .zip(loose_strokes.run_looks())
        {
            let goid = run.graphic_oid.ok_or("管段缺少图形编号。")?;
            let drawn =
                super::export::draw_run(&mut inc, &layout, line_style_id, goid, points, &looks);
            drawn_runs.push((goid, drawn));
            if let Some(item) = item_by_goid.get(&goid) {
                let rep_uid = rep_uid_map
                    .get(&(item.uid.clone(), goid))
                    .cloned()
                    .ok_or_else(|| format!("missing rep UID for {}", item.uid))?;
                inc.attributes.push(AddedAttributeSpec {
                    described_graphic_oid: goid,
                    model_uid: item.uid.clone(),
                    representation_uid: rep_uid,
                    sppid_class: item.class.clone(),
                    drawing_no: doc_name.to_string(),
                    item_tag: item.name.clone(),
                });
            }
        }

        drawn_sources = drawn_runs;
        let pool = SeedOidPool::from_seed(seed_pkg);
        let first_new = pool.next_graphic_oid();
        let named = 2 * inc.symbols.len()
            + inc.lines.len()
            + inc.polylines.len()
            + labels.written()
            + if pool.attributes_have_own_segment() {
                0
            } else {
                inc.attributes.len()
            };
        pool.check_capacity(
            inc.symbols.len() + inc.lines.len() + inc.polylines.len() + labels.written(),
            inc.attributes.len(),
        )?;
        let first_loose = inc.lines.len();
        loose = carry_loose(
            &loose_strokes,
            &Frame::of_template(seed_pkg, page_mm),
            &layout,
            &mut labels,
            &mut inc,
            line_style_id,
            oid_room(first_new, named),
        );
        super::export::check_loose_capacity(loose.no_room)?;
        if let Some(barrel) = barrel {
            barrel.align(&mut inc.lines[first_loose..], &placed_faces);
        }
        placed_labels = labels.finish();
        inc.texts
            .extend(placed_labels.iter().map(|label| label.spec.clone()));

        crate::io::pid_write::index::apply_with_labels(
            seed_pkg,
            &inc,
            sym_dir.as_deref(),
            &placed_labels.iter().map(|l| l.owner).collect::<Vec<_>>(),
        )?;
        let raw_pid = PidWriter::write_to_bytes(seed_pkg, &WritePlan::default())
            .map_err(|e| format!("write .pid bytes for {doc_name}: {e}"))?;

        let ver = verify_dual_bundle(&doc_uid, &publish.data_xml, &raw_pid, None, doc_name)?;
        report.pid_verification = Some(ver);
        Some(raw_pid)
    } else {
        None
    };

    publish.coverage_json = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("serialize coverage report: {e}"))?;

    // 写进 .pid 的图形各自在原图里的出处，核对图面用
    let mut sources = Vec::new();
    if pid_bytes.is_some() {
        use super::layout_audit::SourceGraphic;
        for draw in &sym_draws {
            sources.push(SourceGraphic::Symbol {
                oid: draw.graphic_oid,
                bbox: draw.graphic,
                at: draw.at,
                entity: Some(draw.entity.value()),
                members: expand_author_member_handles(doc, &[draw.entity])
                    .iter()
                    .map(Handle::value)
                    .collect(),
            });
        }
        sources.extend(placed_labels.iter().map(SourceGraphic::from));
        for (oid, points) in drawn_sources {
            sources.push(SourceGraphic::Run { oid, points });
        }
    }

    Ok(DualConvertBundle {
        publish,
        pid_bytes,
        report,
        sources,
        loose,
    })
}

#[cfg(test)]
#[path = "promote_tag_owner_tests.rs"]
mod tag_owner_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "promote_ownership_tests.rs"]
mod promoted_ownership;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::pid_publish_check::{
        check_publish_xml_bytes, default_publish_spec, CheckOptions, PublishXmlKind,
    };
    use crate::pid::persist::{PID_AUTHOR_APP, PROPS_REF_KEY, XDATA_SOFT_LIMIT};
    use crate::scene::view::dispatch::set_entity_xdata;
    use document::entities::{Block, BlockEnd, Insert, Line, Point, Text};
    use document::tables::BlockRecord;
    use document::types::Vector3;

    pub(super) fn define_block(doc: &mut Document, name: &str, w: f64, h: f64) {
        if doc.block_records.get(name).is_some() {
            return;
        }
        let next = doc.next_handle();
        let br_h = Handle::new(next);
        let b_h = Handle::new(next + 1);
        let e_h = Handle::new(next + 2);
        let mut rec = BlockRecord::new(name);
        rec.handle = br_h;
        rec.block_entity_handle = b_h;
        rec.block_end_handle = e_h;
        doc.block_records.add(rec).unwrap();
        let mut blk = Block::new(name, Vector3::ZERO);
        blk.common.handle = b_h;
        blk.common.owner_handle = br_h;
        doc.add_entity(EntityType::Block(blk)).unwrap();
        let mut end = BlockEnd::new();
        end.common.handle = e_h;
        end.common.owner_handle = br_h;
        doc.add_entity(EntityType::BlockEnd(end)).unwrap();

        let mut ln = Line::from_points(
            Vector3::new(-w * 0.5, -h * 0.5, 0.0),
            Vector3::new(w * 0.5, h * 0.5, 0.0),
        );
        ln.common.owner_handle = br_h;
        doc.add_entity(EntityType::Line(ln)).unwrap();
        for px in [-w * 0.5, w * 0.5] {
            let mut pt = Point::new();
            pt.location = Vector3::new(px, 0.0, 0.0);
            pt.common.owner_handle = br_h;
            doc.add_entity(EntityType::Point(pt)).unwrap();
        }
    }

    fn build_author_test_sheet() -> (Document, Handle, Handle, Handle) {
        let mut doc = Document::new();
        define_block(&mut doc, "METERING PUMP", 12.0, 10.0);
        define_block(&mut doc, "BALL VALVE TYPE 2", 6.0, 4.0);
        define_block(&mut doc, "_OFF-UNIT SQ", 10.0, 6.0);

        let mut pump = Insert::new("METERING PUMP", Vector3::new(40.0, 100.0, 0.0));
        pump.common.layer = "10".to_string();
        let pump_h = doc.add_entity(EntityType::Insert(pump)).unwrap();
        let mut pt = Text::with_value("P-0201A", Vector3::new(38.0, 110.0, 0.0)).with_height(2.5);
        pt.common.layer = "10".to_string();
        doc.add_entity(EntityType::Text(pt)).unwrap();

        let mut valve = Insert::new("BALL VALVE TYPE 2", Vector3::new(100.0, 100.0, 0.0));
        valve.common.layer = "11".to_string();
        let valve_h = doc.add_entity(EntityType::Insert(valve)).unwrap();
        let mut vt =
            Text::with_value("BV0201501A", Vector3::new(96.0, 106.0, 0.0)).with_height(2.5);
        vt.common.layer = "11".to_string();
        doc.add_entity(EntityType::Text(vt)).unwrap();

        let mut opc = Insert::new("_OFF-UNIT SQ", Vector3::new(170.0, 100.0, 0.0));
        opc.common.layer = "11".to_string();
        let opc_h = doc.add_entity(EntityType::Insert(opc)).unwrap();
        let mut ot =
            Text::with_value("DWG-0201-09", Vector3::new(165.0, 106.0, 0.0)).with_height(2.5);
        ot.common.layer = "11".to_string();
        doc.add_entity(EntityType::Text(ot)).unwrap();

        for (a, b) in [
            ((46.0, 100.0), (97.0, 100.0)),
            ((103.0, 100.0), (165.0, 100.0)),
        ] {
            let mut ln =
                Line::from_points(Vector3::new(a.0, a.1, 0.0), Vector3::new(b.0, b.1, 0.0));
            ln.common.layer = "11".to_string();
            doc.add_entity(EntityType::Line(ln)).unwrap();
        }
        let mut lt =
            Text::with_value("50-PG-02011-B9-", Vector3::new(60.0, 103.0, 0.0)).with_height(2.5);
        lt.common.layer = "11".to_string();
        doc.add_entity(EntityType::Text(lt)).unwrap();

        (doc, pump_h, valve_h, opc_h)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn synthetic_blank_seed_pid() -> Vec<u8> {
        use pid_parse::{PidDocument, PidPackage, PidWriter, RawStream, WritePlan};

        fn wrap_psm(type_code: u16, payload: &[u8]) -> Vec<u8> {
            let mut v = Vec::with_capacity(6 + payload.len());
            v.extend_from_slice(&0x0001u16.to_le_bytes());
            v.extend_from_slice(&type_code.to_le_bytes());
            v.extend_from_slice(&(payload.len() as u16).to_le_bytes());
            v.extend_from_slice(payload);
            v
        }
        fn make_layer(oid: u32, name: &str) -> Vec<u8> {
            let u16s: Vec<u16> = name.encode_utf16().collect();
            let mut p = Vec::new();
            p.extend_from_slice(&oid.to_le_bytes());
            p.extend_from_slice(&[0u8; 8]);
            p.extend_from_slice(&0u16.to_le_bytes());
            p.extend_from_slice(&6u32.to_le_bytes());
            p.extend_from_slice(&(u16s.len() as u16).to_le_bytes());
            for u in u16s {
                p.extend_from_slice(&u.to_le_bytes());
            }
            p.extend_from_slice(&0u16.to_le_bytes());
            wrap_psm(0x0081, &p)
        }
        let mut empty_chain = 0x6C90_F544u32.to_le_bytes().to_vec();
        empty_chain.extend_from_slice(&0u32.to_le_bytes());

        let mut cluster0 = 0x6C90_F544u32.to_le_bytes().to_vec();
        cluster0.extend_from_slice(&2u32.to_le_bytes());
        cluster0.extend_from_slice(&make_layer(8, "Default"));
        cluster0.extend_from_slice(&make_layer(12, "Labels"));

        let mut streams = BTreeMap::new();
        for (p, data) in [
            ("/Sheet6", empty_chain.clone()),
            ("/PSMcluster0", cluster0),
            ("/Unclustered Dynamic Attributes", empty_chain.clone()),
            ("/StyleCluster", empty_chain),
        ] {
            streams.insert(
                p.to_string(),
                RawStream {
                    path: p.to_string(),
                    data,
                    modified: false,
                },
            );
        }
        streams.insert(
            "/TaggedTxtData/Revision".to_string(),
            RawStream {
                path: "/TaggedTxtData/Revision".to_string(),
                data: Vec::new(),
                modified: false,
            },
        );
        let mut roots = 0x746F_6F72u32.to_le_bytes().to_vec();
        roots.extend_from_slice(&[0u8; 8]);
        streams.insert(
            "/PSMroots".to_string(),
            RawStream {
                path: "/PSMroots".to_string(),
                data: roots,
                modified: false,
            },
        );
        let mut tseg = 0x6765_7374u32.to_le_bytes().to_vec();
        tseg.extend_from_slice(&0u16.to_le_bytes());
        tseg.extend_from_slice(&4u16.to_le_bytes());
        tseg.extend_from_slice(&32u16.to_le_bytes());
        tseg.extend_from_slice(&0u16.to_le_bytes());
        streams.insert(
            "/PSMspacemap/0x00000000".to_string(),
            RawStream {
                path: "/PSMspacemap/0x00000000".to_string(),
                data: tseg,
                modified: false,
            },
        );
        let pkg = PidPackage::new(None, streams, PidDocument::default());
        PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap()
    }

    #[test]
    fn m1_m2_promotion_is_idempotent_protects_manual_tags_spills_large_props_and_isolates_purge() {
        let (mut doc, pump_h, valve_h, _opc_h) = build_author_test_sheet();
        set_entity_xdata(
            &mut doc,
            pump_h,
            PID_SEMANTICS_XDATA_APP,
            Some(vec![
                XDataValue::String("class=计量泵".to_string()),
                XDataValue::String("resolved=legend:block".to_string()),
            ]),
        );

        let r1 = promote_sheet_to_author(&mut doc, &ConvertOptions::default()).expect("promote 1");
        assert!(r1.newly_promoted >= 3);
        assert_eq!(r1.updated_in_place, 0);

        let mut v_auth = PidAuthor::load(&doc, valve_h).expect("valve author");
        assert_eq!(v_auth.tag, "BV0201501A");
        v_auth.tag = "BV-MANUAL-999".to_string();
        v_auth.tag_source = "manual".to_string();
        let mut p_json: serde_json::Value = serde_json::from_str(&v_auth.props).unwrap();
        p_json["custom_note"] = serde_json::Value::String("X".repeat(XDATA_SOFT_LIMIT + 300));
        v_auth.props = serde_json::to_string(&p_json).unwrap();
        v_auth.store(&mut doc, valve_h);

        let raw_rec = doc
            .get_entity(valve_h)
            .unwrap()
            .common()
            .extended_data
            .get_record(PID_AUTHOR_APP)
            .unwrap();
        assert!(raw_rec.values.iter().any(|v| matches!(
            v,
            XDataValue::String(s) if s.starts_with(&format!("{PROPS_REF_KEY}="))
        )));

        let r2 = promote_sheet_to_author(&mut doc, &ConvertOptions::default()).expect("promote 2");
        assert_eq!(r2.newly_promoted, 0);
        assert!(r2.updated_in_place >= 3);
        assert_eq!(r2.manual_tags_preserved, 1);

        let v_after = PidAuthor::load(&doc, valve_h).expect("valve after re-promote");
        assert_eq!(v_after.tag, "BV-MANUAL-999");
        assert_eq!(v_after.tag_source, "manual");
        let after_json: serde_json::Value = serde_json::from_str(&v_after.props).unwrap();
        assert_eq!(
            after_json["custom_note"].as_str().map(str::len),
            Some(XDATA_SOFT_LIMIT + 300)
        );

        crate::io::pid_legend::purge(&mut doc);
        assert!(doc
            .get_entity(pump_h)
            .unwrap()
            .common()
            .extended_data
            .get_record(PID_SEMANTICS_XDATA_APP)
            .is_none());
        assert_eq!(PidAuthor::load(&doc, pump_h).unwrap().tag, "P-0201A");
    }

    #[test]
    fn m3_l2_5_topology_sync_clears_dangling_peers_on_delete_updates_move_and_flags_duplicate_tags()
    {
        let (mut doc, pump_h, valve_h, _opc_h) = build_author_test_sheet();
        let rep = promote_sheet_to_author(&mut doc, &ConvertOptions::default()).expect("promote");
        assert!(rep.pipe_lines_promoted >= 1);
        assert!(rep.pipe_segments_promoted >= 2);

        let topo_before = TopologyTable::load(&doc);
        assert!(!topo_before.pipe_segments.is_empty());
        let valve_hex = format!("{:X}", valve_h.value());
        assert!(topo_before.pipe_segments.iter().any(|s| {
            s.start
                .peer
                .as_deref()
                .is_some_and(|p| p.starts_with(&valve_hex))
                || s.end
                    .peer
                    .as_deref()
                    .is_some_and(|p| p.starts_with(&valve_hex))
        }));

        let mut dup_pump = Insert::new("METERING PUMP", Vector3::new(40.0, 160.0, 0.0));
        dup_pump.common.layer = "10".to_string();
        let dup_h = doc.add_entity(EntityType::Insert(dup_pump)).unwrap();
        let mut dup_auth = PidAuthor::new("PUMP", "P-0201A");
        dup_auth.tag_source = "manual".to_string();
        dup_auth.store(&mut doc, dup_h);

        if let Some(EntityType::Insert(ins)) = doc.get_entity_mut(pump_h) {
            ins.insert_point = Vector3::new(85.0, 100.0, 0.0);
        }
        let _ = doc.remove_entity(valve_h);

        let sync = sync_author_after_edit(&mut doc);
        assert!(sync.pruned_records >= 1);
        assert!(sync.cleared_dangling_peers >= 1);
        assert!(sync.updated_moved_endpoints >= 1);
        assert!(sync.duplicated_tags >= 2);
        assert_eq!(
            PidAuthor::load(&doc, pump_h).unwrap().tag_status,
            "duplicated"
        );

        let topo_after = TopologyTable::load(&doc);
        assert!(topo_after.fittings.iter().all(|f| f.handle != valve_hex));
        assert!(topo_after.pipe_segments.iter().all(|s| {
            !s.start
                .peer
                .as_deref()
                .is_some_and(|p| p.starts_with(&valve_hex))
                && !s
                    .end
                    .peer
                    .as_deref()
                    .is_some_and(|p| p.starts_with(&valve_hex))
        }));
    }

    #[test]
    fn l2_6_promotes_imported_pid_semantics_without_xml_selectively_and_in_batch() {
        let mut doc = Document::new();
        define_block(&mut doc, "SYM_CACHE_1", 6.0, 4.0);
        let mut i1 = Insert::new("SYM_CACHE_1", Vector3::new(20.0, 20.0, 0.0));
        i1.common.layer = "Equipment".to_string();
        let h1 = doc.add_entity(EntityType::Insert(i1)).unwrap();

        let mut i2 = Insert::new("SYM_CACHE_1", Vector3::new(60.0, 20.0, 0.0));
        i2.common.layer = "Default".to_string();
        let h2 = doc.add_entity(EntityType::Insert(i2)).unwrap();

        set_entity_xdata(
            &mut doc,
            h1,
            PID_SEMANTICS_XDATA_APP,
            Some(vec![
                XDataValue::String("role=symbol".to_string()),
                XDataValue::String("instance=Equipment\\Vessels\\Vertical Drum.sym".to_string()),
            ]),
        );
        set_entity_xdata(
            &mut doc,
            h2,
            PID_SEMANTICS_XDATA_APP,
            Some(vec![
                XDataValue::String("role=symbol".to_string()),
                XDataValue::String("class=PIDPipingComponent".to_string()),
                XDataValue::String("label=BV-1001".to_string()),
                XDataValue::String("oid=12345".to_string()),
            ]),
        );

        let mut only_h1 = BTreeSet::new();
        only_h1.insert(h1);
        let sel = promote_semantics_to_author(&mut doc, Some(&only_h1));
        assert_eq!(sel.newly_promoted, 1);
        assert!(PidAuthor::load(&doc, h1).is_some());
        assert!(PidAuthor::load(&doc, h2).is_none());

        let all = promote_semantics_to_author(&mut doc, None);
        assert_eq!(all.newly_promoted, 1);
        assert_eq!(all.updated_in_place, 1);
        assert_eq!(PidAuthor::load(&doc, h2).unwrap().tag, "BV-1001");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn authored_open_segment_does_not_claim_two_port_connections() {
        let mut doc = Document::new();
        let line = Line::from_points(Vector3::ZERO, Vector3::new(100.0, 0.0, 0.0));
        let h = doc.add_entity(EntityType::Line(line)).unwrap();
        let mut auth = PidAuthor::new(TYPE_PIPE_SEGMENT, "");
        auth.topology = ROLE_PIPE_SEGMENT.to_string();
        auth.store(&mut doc, h);
        let dual = save_author_document_to_dual(&doc, "OPEN-ENDS", &ConvertOptions::default())
            .expect("export an isolated pipe segment");
        let ends = &dual.report.pipe_network_census.dead_end_attribution;
        assert_eq!(dual.report.piping_synthesis.piping_connectors, 1);
        assert_eq!(dual.report.piping_synthesis.endpoint_connections, 0);
        assert_eq!(ends.total_endpoints(), 2);
        assert_eq!(ends.open_free_end, 2);
        assert_eq!(ends.snapped_to_port, 0);
        assert!(!String::from_utf8_lossy(&dual.publish.data_xml).contains("PipingEnd"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn m5_l2_7_l6_2_edits_tag_adds_and_deletes_symbol_then_saves_back_to_pid_and_passes_ab_roundtrip(
    ) {
        let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
        let (mut doc, pump_h, valve_h, opc_h) = build_author_test_sheet();
        promote_sheet_to_author(&mut doc, &ConvertOptions::default()).expect("promote");

        let mut p_auth = PidAuthor::load(&doc, pump_h).unwrap();
        p_auth.tag = "P-0201Z-EDITED".to_string();
        p_auth.tag_source = "manual".to_string();
        p_auth.store(&mut doc, pump_h);

        let mut new_v = Insert::new("BALL VALVE TYPE 2", Vector3::new(130.0, 100.0, 0.0));
        new_v.common.layer = "11".to_string();
        let new_vh = doc.add_entity(EntityType::Insert(new_v)).unwrap();
        let mut nv_auth = PidAuthor::new("VALVE", "BV-NEW-777");
        nv_auth.tag_source = "manual".to_string();
        nv_auth.props = serde_json::json!({
            "_sppid_class": "PIDPipingComponent",
            "_variant_id": "PIDPipingComponent#01",
            "_symbol_path": "Piping\\Valves\\2 Way Common\\Ball Valve Type 2.sym"
        })
        .to_string();
        nv_auth.store(&mut doc, new_vh);

        let _ = doc.remove_entity(opc_h);
        let _ = valve_h;
        sync_author_after_edit(&mut doc);

        let opts = ConvertOptions {
            seed_pid_bytes: Some(synthetic_blank_seed_pid()),
            verify_plot_pdf: true,
            ..Default::default()
        };
        let dual = save_author_document_to_dual(&doc, "AUTHOR-SAVE-01", &opts)
            .expect("save author doc to dual");
        // Export must not change the open drawing.
        assert_eq!(
            crate::pid::propagate::gate_save(&doc).unwrap_err().code(),
            "TAG_TEXT_UNRESOLVED"
        );
        assert_eq!(sync_paired_canvas_tag_texts(&mut doc).len(), 1);
        assert!(sync_paired_canvas_tag_texts(&mut doc).is_empty());
        crate::pid::propagate::gate_save(&doc).unwrap();

        let data_str = String::from_utf8_lossy(&dual.publish.data_xml);
        assert!(data_str.contains("P-0201Z-EDITED"));
        assert!(data_str.contains("BV-NEW-777"));
        assert!(!data_str.contains("DWG-0201-09"));

        let spec = default_publish_spec();
        let chk_opts = CheckOptions {
            expected_plant: Some("P01".to_string()),
            ..Default::default()
        };
        assert!(check_publish_xml_bytes(
            "AUTHOR-SAVE-01_Data.xml",
            PublishXmlKind::Data,
            &dual.publish.data_xml,
            spec,
            &chk_opts,
        )
        .is_empty());

        let pid_bytes = dual.pid_bytes.as_ref().expect(".pid bytes");
        let tmp = std::env::temp_dir().join(format!("ocs_author_save_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let ver = verify_dual_bundle(
            &dual.report.doc_uid,
            &dual.publish.data_xml,
            pid_bytes,
            Some(&tmp),
            "AUTHOR-SAVE-01",
        )
        .expect("verify saved .pid");
        assert!(ver.is_cross_file_and_a_valid(), "{ver:?}");
        assert!(ver.is_b_plot_valid(), "{ver:?}");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "runs real DXF + real blank .pid seed promote -> edit -> save-back -> a/b roundtrip"]
    fn real_sheet_promote_edit_and_save_back_to_pid_roundtrip() {
        let Ok(dxf_path) = std::env::var("OCS_PID_REAL_DXF") else {
            println!("OCS_PID_REAL_DXF unset, skipping.");
            return;
        };
        let Ok(seed_zip) = std::env::var("OCS_PID_SEED_ZIP") else {
            println!("OCS_PID_SEED_ZIP unset, skipping.");
            return;
        };
        let sym_dir = std::env::var("OCS_PID_SYM_DIR").ok();
        let out_dir = std::env::var("OCS_PID_REAL134_OUT")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir().join("ocs_real134"));
        let _ = std::fs::create_dir_all(&out_dir);

        let mut doc = crate::io::load_file(std::path::Path::new(&dxf_path)).expect("load real DXF");
        let prom1 = promote_sheet_to_author(&mut doc, &ConvertOptions::default()).expect("promote");
        let prom2 =
            promote_sheet_to_author(&mut doc, &ConvertOptions::default()).expect("re-promote");
        assert_eq!(prom2.newly_promoted, 0);
        assert_eq!(prom2.updated_in_place, prom1.newly_promoted);

        // Edit first promoted valve/instrument tag and add one new valve symbol
        let first_sym_h = doc
            .model_space_entities()
            .find_map(|e| {
                let h = e.common().handle;
                let a = PidAuthor::load(&doc, h)?;
                (a.type_code == "VALVE" && !a.tag.is_empty()).then_some(h)
            })
            .expect("find promoted valve");
        let mut edited = PidAuthor::load(&doc, first_sym_h).unwrap();
        edited.tag = "BV-EDITED-134".to_string();
        edited.tag_source = "manual".to_string();
        edited.store(&mut doc, first_sym_h);

        let mut added = Insert::new("BALL VALVE TYPE 2", Vector3::new(150.0, 150.0, 0.0));
        added.common.layer = "11".to_string();
        let added_h = doc.add_entity(EntityType::Insert(added)).unwrap();
        let mut added_auth = PidAuthor::new("VALVE", "BV-ADDED-134");
        added_auth.tag_source = "manual".to_string();
        added_auth.props = serde_json::json!({
            "_sppid_class": "PIDPipingComponent",
            "_variant_id": "PIDPipingComponent#01",
            "_symbol_path": "Piping\\Valves\\2 Way Common\\Ball Valve Type 2.sym"
        })
        .to_string();
        added_auth.store(&mut doc, added_h);

        let sync = sync_author_after_edit(&mut doc);
        let opts = ConvertOptions {
            seed_pid_path: Some(seed_zip),
            sym_library_dir: sym_dir,
            verify_plot_pdf: true,
            ..Default::default()
        };
        let dual = save_author_document_to_dual(&doc, "REAL-AUTHOR-134", &opts)
            .expect("save real author sheet");
        let pid_bytes = dual.pid_bytes.as_ref().expect("real .pid bytes");
        let ver = verify_dual_bundle(
            &dual.report.doc_uid,
            &dual.publish.data_xml,
            pid_bytes,
            Some(&out_dir),
            "REAL-AUTHOR-134",
        )
        .expect("verify real .pid");
        assert!(ver.is_cross_file_and_a_valid(), "{ver:?}");
        assert!(ver.is_b_plot_valid(), "{ver:?}");

        let summary = serde_json::json!({
            "promote_pass1": prom1,
            "promote_pass2_idempotent": prom2,
            "sync_report": sync,
            "items_written": dual.report.total_items_written,
            "relations_written": dual.report.total_relations_written,
            "dual_verify": ver,
        });
        std::fs::write(
            out_dir.join("real134_summary.json"),
            format!("{}\n", serde_json::to_string_pretty(&summary).unwrap()),
        )
        .unwrap();
    }

    #[test]
    fn promotion_keeps_polyline_pipes_drawn_beside_line_pipes() {
        use document::entities::{LwPolyline, LwVertex};

        let (mut doc, _pump_h, _valve_h, _opc_h) = build_author_test_sheet();
        // One branch drawn as an LWPOLYLINE on the pipe layer the two LINE
        // pipes of the sheet already use.
        let mut branch = LwPolyline::new();
        branch.common.layer = "11".to_string();
        for (x, y) in [(120.0, 100.0), (120.0, 140.0), (150.0, 140.0)] {
            branch.vertices.push(LwVertex::from_coords(x, y));
        }
        let branch_h = doc.add_entity(EntityType::LwPolyline(branch)).unwrap();

        let rep = promote_sheet_to_author(&mut doc, &ConvertOptions::default()).expect("promote");
        assert!(
            rep.pipe_segments_promoted >= 4,
            "both LINE pipes and both legs of the polyline branch must be promoted, got {rep:?}"
        );
        let branch_auth = PidAuthor::load(&doc, branch_h)
            .expect("the polyline branch must carry a PID_AUTHOR pipe record");
        assert_eq!(branch_auth.topology, ROLE_PIPE_SEGMENT);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn promotes_and_saves_native_autocad_circles_strokes_and_polylines_to_valid_dual_bundle() {
        let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
        use document::entities::{Circle, LwPolyline, LwVertex};

        let mut doc = Document::new();
        // Sheet frame so `guess_units_per_mm` detects 1.0 unit/mm (420 x 297 A3)
        let mut frame = LwPolyline::new();
        frame.is_closed = true;
        frame.common.layer = "PUB_TITLE".to_string();
        for (x, y) in [(0.0, 0.0), (420.0, 0.0), (420.0, 297.0), (0.0, 297.0)] {
            frame.vertices.push(LwVertex::from_coords(x, y));
        }
        doc.add_entity(EntityType::LwPolyline(frame)).unwrap();

        // 1. Loose Circle storage tank `TK-1001` (`r = 12.0`)
        let mut tank_c = Circle::from_coords(40.0, 100.0, 0.0, 12.0);
        tank_c.common.layer = "0".to_string();
        let tank_h = doc.add_entity(EntityType::Circle(tank_c)).unwrap();
        let mut tank_t =
            Text::with_value("TK-1001", Vector3::new(34.0, 99.0, 0.0)).with_height(2.5);
        tank_t.common.layer = "TEXT".to_string();
        doc.add_entity(EntityType::Text(tank_t)).unwrap();

        // 2. Exploded 4-stroke bowtie ball valve on `DEVICE` (two identical placements so shape dictionary / tag_classes triggers)
        for &(cx, tag_str) in &[(90.0, "BV3101"), (150.0, "BV3102")] {
            for (a, b) in [
                ((cx - 3.0, 98.0), (cx - 3.0, 102.0)),
                ((cx - 3.0, 102.0), (cx + 3.0, 98.0)),
                ((cx + 3.0, 98.0), (cx + 3.0, 102.0)),
                ((cx + 3.0, 102.0), (cx - 3.0, 98.0)),
            ] {
                let mut st =
                    Line::from_points(Vector3::new(a.0, a.1, 0.0), Vector3::new(b.0, b.1, 0.0));
                st.common.layer = "DEVICE".to_string();
                doc.add_entity(EntityType::Line(st)).unwrap();
            }
            let mut vt =
                Text::with_value(tag_str, Vector3::new(cx - 3.0, 104.0, 0.0)).with_height(2.2);
            vt.common.layer = "TEXT".to_string();
            doc.add_entity(EntityType::Text(vt)).unwrap();
        }

        // 3. Loose Circle instrument bubble `PI-3102` (`r = 3.0`) with two inner Text lines
        let mut bub_c = Circle::from_coords(120.0, 118.0, 0.0, 3.0);
        bub_c.common.layer = "YIBIAO".to_string();
        let bub_h = doc.add_entity(EntityType::Circle(bub_c)).unwrap();
        let mut bub_t1 = Text::with_value("PI", Vector3::new(119.0, 118.8, 0.0)).with_height(1.8);
        bub_t1.common.layer = "TEXT".to_string();
        let bub_t1_h = doc.add_entity(EntityType::Text(bub_t1)).unwrap();
        let mut bub_t2 = Text::with_value("3102", Vector3::new(118.4, 116.4, 0.0)).with_height(1.8);
        bub_t2.common.layer = "TEXT".to_string();
        let bub_t2_h = doc.add_entity(EntityType::Text(bub_t2)).unwrap();

        // 4. Multi-vertex `LwPolyline` process pipe on `"0"` (`shapes.pipe_layers`) with 2-part line label `80-FS`
        let mut pipe_pl = LwPolyline::new();
        pipe_pl.common.layer = "0".to_string();
        for (x, y) in [(52.0, 100.0), (70.0, 100.0), (87.0, 100.0)] {
            pipe_pl.vertices.push(LwVertex::from_coords(x, y));
        }
        doc.add_entity(EntityType::LwPolyline(pipe_pl)).unwrap();

        let mut pipe_pl2 = LwPolyline::new();
        pipe_pl2.common.layer = "0".to_string();
        for (x, y) in [(93.0, 100.0), (147.0, 100.0)] {
            pipe_pl2.vertices.push(LwVertex::from_coords(x, y));
        }
        doc.add_entity(EntityType::LwPolyline(pipe_pl2)).unwrap();

        let mut pl_lbl = Text::with_value("80-FS", Vector3::new(62.0, 102.5, 0.0)).with_height(2.2);
        pl_lbl.common.layer = "TEXT".to_string();
        doc.add_entity(EntityType::Text(pl_lbl)).unwrap();

        let prom =
            promote_sheet_to_author(&mut doc, &ConvertOptions::default()).expect("promote sheet");
        assert!(
            prom.newly_promoted >= 4,
            "expected tank + bubble + 2 exploded valves promoted, got {prom:?}"
        );
        assert!(
            prom.pipe_segments_promoted >= 2,
            "expected LwPolyline pipe segments promoted, got {prom:?}"
        );
        assert!(PidAuthor::load(&doc, tank_h).is_some());
        assert!(PidAuthor::load(&doc, bub_h).is_some());

        // Edit inner-text circle bubble tag on `PID_AUTHOR` and verify two-line inner `Text` sync
        let mut bub_auth = PidAuthor::load(&doc, bub_h).unwrap();
        bub_auth.tag = "PI-3999".to_string();
        bub_auth.tag_source = "manual".to_string();
        bub_auth.store(&mut doc, bub_h);
        let synced = sync_paired_canvas_tag_texts(&mut doc);
        assert!(
            synced.contains(&bub_t1_h) || synced.contains(&bub_t2_h),
            "expected inner circle texts synced, got {synced:?}"
        );
        if let Some(EntityType::Text(t2)) = doc.get_entity(bub_t2_h) {
            assert_eq!(t2.value, "3999");
        }

        // Save back via `save_author_document_to_dual` (`PIDSAVEPID` engine) into synthetic seed `.pid`
        let tmp = std::env::temp_dir().join(format!("ocs_prom139_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let seed_path = tmp.join("seed139.pid");
        std::fs::write(&seed_path, synthetic_blank_seed_pid()).unwrap();

        let opts = ConvertOptions {
            plant: "P01".to_string(),
            seed_pid_path: Some(seed_path.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let dual =
            save_author_document_to_dual(&doc, "LEGACY-PROM-139", &opts).expect("save dual 139");
        let _ = std::fs::remove_dir_all(&tmp);

        assert_eq!(
            dual.report.exported_by_class.get("PIDProcessVessel"),
            Some(&1),
            "Circle tank must not be dropped on PIDSAVEPID: {:?}",
            dual.report.exported_by_class
        );
        assert_eq!(
            dual.report.exported_by_class.get("PIDInstrument"),
            Some(&1),
            "Circle bubble must not be dropped on PIDSAVEPID: {:?}",
            dual.report.exported_by_class
        );
        assert_eq!(
            dual.report.exported_by_class.get("PIDPipingComponent"),
            Some(&2),
            "Exploded stroke valves must not be dropped on PIDSAVEPID: {:?}",
            dual.report.exported_by_class
        );
        assert!(
            dual.report.piping_synthesis.pipelines >= 1,
            "2-part line 80-FS on LwPolyline must synthesize PIDPipeline"
        );
        assert_eq!(dual.report.variant_resolution.class_default_fallback, 0);

        let spec = default_publish_spec();
        let chk = CheckOptions {
            expected_plant: Some("P01".to_string()),
            ..CheckOptions::default()
        };
        assert!(check_publish_xml_bytes(
            "LEGACY-PROM-139_Data.xml",
            PublishXmlKind::Data,
            &dual.publish.data_xml,
            spec,
            &chk
        )
        .is_empty());
        let ver = dual
            .report
            .pid_verification
            .as_ref()
            .expect("pid_verification");
        assert!(ver.is_cross_file_and_a_valid(), "{ver:?}");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn l2_6_real_pid_stroke_group_merges_by_oid_resolves_exact_variant_and_preserves_polyline_pipes(
    ) {
        let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
        use document::entities::{Circle, LwPolyline, LwVertex};

        let mut doc = Document::new();

        // 1. Multi-stroke imported `.pid` ball valve (`oid=501`): 4 body lines + `PID-SYMBOL-LABEL` + visible tag text
        let valve_sem = vec![
            XDataValue::String("role=symbol".to_string()),
            XDataValue::String("class=PIDPipingComponent".to_string()),
            XDataValue::String("label=BV-5001".to_string()),
            XDataValue::String("oid=501".to_string()),
            XDataValue::String("instance=Width:6.00;Height:4.00".to_string()),
            XDataValue::String("resolved=direct".to_string()),
        ];
        for (a, b) in [
            ((77.0, 98.0), (77.0, 102.0)),
            ((77.0, 102.0), (83.0, 98.0)),
            ((83.0, 98.0), (83.0, 102.0)),
            ((83.0, 102.0), (77.0, 98.0)),
        ] {
            let mut ln =
                Line::from_points(Vector3::new(a.0, a.1, 0.0), Vector3::new(b.0, b.1, 0.0));
            ln.common.layer = "Default".to_string();
            let h = doc.add_entity(EntityType::Line(ln)).unwrap();
            set_entity_xdata(
                &mut doc,
                h,
                PID_SEMANTICS_XDATA_APP,
                Some(valve_sem.clone()),
            );
        }
        let mut sym_lbl =
            Text::with_value("Ball Valve Type 2", Vector3::new(80.0, 96.0, 0.0)).with_height(1.8);
        sym_lbl.common.layer = "PID-SYMBOL-LABEL".to_string();
        let sym_lbl_h = doc.add_entity(EntityType::Text(sym_lbl)).unwrap();
        set_entity_xdata(
            &mut doc,
            sym_lbl_h,
            PID_SEMANTICS_XDATA_APP,
            Some(vec![
                XDataValue::String("role=symbol-label".to_string()),
                XDataValue::String("class=PIDPipingComponent".to_string()),
                XDataValue::String("label=BV-5001".to_string()),
                XDataValue::String("oid=501".to_string()),
                XDataValue::String("resolved=direct".to_string()),
            ]),
        );

        let mut vis_tag =
            Text::with_value("BV-5001", Vector3::new(78.0, 104.0, 0.0)).with_height(2.5);
        vis_tag.common.layer = "Labels".to_string();
        let vis_tag_h = doc.add_entity(EntityType::Text(vis_tag)).unwrap();
        set_entity_xdata(
            &mut doc,
            vis_tag_h,
            PID_SEMANTICS_XDATA_APP,
            Some(vec![
                XDataValue::String("role=text".to_string()),
                XDataValue::String("class=PIDPipingComponent".to_string()),
                XDataValue::String("label=BV-5001".to_string()),
                XDataValue::String("oid=501".to_string()),
                XDataValue::String("resolved=dependency:500".to_string()),
            ]),
        );

        // 2. Multi-entity imported `.pid` pressure gauge (`oid=502`): Circle + pointer Line + `PID-SYMBOL-LABEL`
        let mut pg_c = Circle::new();
        pg_c.center = Vector3::new(140.0, 100.0, 0.0);
        pg_c.radius = 4.0;
        pg_c.common.layer = "Default".to_string();
        let pg_c_h = doc.add_entity(EntityType::Circle(pg_c)).unwrap();
        let pg_sem = vec![
            XDataValue::String("role=symbol".to_string()),
            XDataValue::String("class=PIDInstrument".to_string()),
            XDataValue::String("label=PG-5002".to_string()),
            XDataValue::String("oid=502".to_string()),
            XDataValue::String("instance=Diameter:8.00".to_string()),
            XDataValue::String("resolved=direct".to_string()),
        ];
        set_entity_xdata(
            &mut doc,
            pg_c_h,
            PID_SEMANTICS_XDATA_APP,
            Some(pg_sem.clone()),
        );
        let mut pg_ptr = Line::from_points(
            Vector3::new(138.0, 98.0, 0.0),
            Vector3::new(142.0, 102.0, 0.0),
        );
        pg_ptr.common.layer = "Default".to_string();
        let pg_ptr_h = doc.add_entity(EntityType::Line(pg_ptr)).unwrap();
        set_entity_xdata(&mut doc, pg_ptr_h, PID_SEMANTICS_XDATA_APP, Some(pg_sem));

        let mut pg_lbl =
            Text::with_value("PG-Pressure Gauge", Vector3::new(140.0, 94.0, 0.0)).with_height(1.8);
        pg_lbl.common.layer = "PID-SYMBOL-LABEL".to_string();
        let pg_lbl_h = doc.add_entity(EntityType::Text(pg_lbl)).unwrap();
        set_entity_xdata(
            &mut doc,
            pg_lbl_h,
            PID_SEMANTICS_XDATA_APP,
            Some(vec![
                XDataValue::String("role=symbol-label".to_string()),
                XDataValue::String("class=PIDInstrument".to_string()),
                XDataValue::String("label=PG-5002".to_string()),
                XDataValue::String("oid=502".to_string()),
                XDataValue::String("resolved=direct".to_string()),
            ]),
        );

        // 3. Derived non-symbol point (`PIDPipingPort`) must NOT be promoted as an authored symbol
        let mut port_pt = Point::new();
        port_pt.location = Vector3::new(77.0, 100.0, 0.0);
        port_pt.common.layer = "PID-POINT".to_string();
        let port_h = doc.add_entity(EntityType::Point(port_pt)).unwrap();
        set_entity_xdata(
            &mut doc,
            port_h,
            PID_SEMANTICS_XDATA_APP,
            Some(vec![
                XDataValue::String("role=point-ok".to_string()),
                XDataValue::String("class=PIDPipingPort".to_string()),
                XDataValue::String("oid=601".to_string()),
            ]),
        );

        // 4. Multi-vertex `LwPolyline` process pipe (`oid=701`) + complex-dash tick `Line` sharing `oid=701`
        let mut pipe_pl = LwPolyline::new();
        pipe_pl.common.layer = "Process".to_string();
        for (x, y) in [(30.0, 100.0), (77.0, 100.0), (136.0, 100.0)] {
            pipe_pl.vertices.push(LwVertex::from_coords(x, y));
        }
        let pipe_pl_h = doc.add_entity(EntityType::LwPolyline(pipe_pl)).unwrap();
        let pipe_sem = vec![
            XDataValue::String("role=geometry".to_string()),
            XDataValue::String("class=PIDPipingConnector".to_string()),
            XDataValue::String("label=80-PG-5001-B9-".to_string()),
            XDataValue::String("oid=701".to_string()),
        ];
        set_entity_xdata(
            &mut doc,
            pipe_pl_h,
            PID_SEMANTICS_XDATA_APP,
            Some(pipe_sem.clone()),
        );
        let mut tick = Line::from_points(
            Vector3::new(50.0, 99.5, 0.0),
            Vector3::new(50.0, 100.5, 0.0),
        );
        tick.common.layer = "Process".to_string();
        let tick_h = doc.add_entity(EntityType::Line(tick)).unwrap();
        set_entity_xdata(&mut doc, tick_h, PID_SEMANTICS_XDATA_APP, Some(pipe_sem));

        let rep = promote_semantics_to_author(&mut doc, None);
        let rev = summarize_author_review(&doc);
        assert_eq!(
            rev.total_authored_symbols, 2,
            "multi-stroke .pid symbols sharing oid must merge into 2 authored symbols, got {rev:?} ({rep:?})"
        );
        assert_eq!(
            rev.duplicated_tags, 0,
            "merged strokes must not trigger fake duplicate tags"
        );
        assert!(
            rep.pipe_segments_promoted >= 1,
            "imported .pid LwPolyline pipe must promote into TopologyTable"
        );

        // Edit valve tag -> visible label text updates, while PID-SYMBOL-LABEL template name stays untouched
        let valve_owner = filter_author_handles(&doc, "ALL")
            .into_iter()
            .find(|&h| PidAuthor::load(&doc, h).is_some_and(|a| a.tag == "BV-5001"))
            .expect("merged BV-5001 owner");
        let mut v_auth = PidAuthor::load(&doc, valve_owner).unwrap();
        v_auth.tag = "BV-5001-EDITED".to_string();
        v_auth.tag_source = "manual".to_string();
        v_auth.store(&mut doc, valve_owner);
        let _ = sync_paired_canvas_tag_texts(&mut doc);

        match doc.get_entity(vis_tag_h) {
            Some(EntityType::Text(t)) => assert_eq!(t.value, "BV-5001-EDITED"),
            other => panic!("expected visible Text, got {other:?}"),
        }
        match doc.get_entity(sym_lbl_h) {
            Some(EntityType::Text(t)) => assert_eq!(t.value, "Ball Valve Type 2"),
            other => panic!("expected symbol-label Text, got {other:?}"),
        }

        let opts = ConvertOptions {
            plant: "P01".to_string(),
            seed_pid_bytes: Some(synthetic_blank_seed_pid()),
            ..Default::default()
        };
        let dual =
            save_author_document_to_dual(&doc, "PID-IMPORT-142", &opts).expect("save dual 142");
        assert_eq!(dual.report.variant_resolution.class_default_fallback, 0);
        assert_eq!(dual.report.variant_resolution.exact_variant_id, 2);
        assert!(dual.report.piping_synthesis.pipelines >= 1);
        let xml_txt = String::from_utf8_lossy(&dual.publish.data_xml);
        assert!(xml_txt.contains("BV-5001-EDITED"));
        assert!(xml_txt.contains("PG-5002"));
        assert!(dual
            .report
            .pid_verification
            .as_ref()
            .is_some_and(super::super::export::DualVerifyReport::is_cross_file_and_a_valid));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn l2_6_xml_free_bare_pid_merges_placement_runs_pairs_nearby_tags_and_rebuilds_dual() {
        let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
        use document::entities::{LwPolyline, LwVertex};

        let mut doc = Document::new();

        // 1. Bare `.pid` valve placement (no `oid=`, no `class=`, no `label=`): 4 strokes + trailing `PID-SYMBOL-LABEL`
        let valve_stroke_sem = vec![
            XDataValue::String("sheet_layer=Default".to_string()),
            XDataValue::String("role=symbol".to_string()),
            XDataValue::String("extent=6.00x4.00".to_string()),
        ];
        for (a, b) in [
            ((77.0, 98.0), (77.0, 102.0)),
            ((77.0, 102.0), (83.0, 98.0)),
            ((83.0, 98.0), (83.0, 102.0)),
            ((83.0, 102.0), (77.0, 98.0)),
        ] {
            let mut ln =
                Line::from_points(Vector3::new(a.0, a.1, 0.0), Vector3::new(b.0, b.1, 0.0));
            ln.common.layer = "Default".to_string();
            let h = doc.add_entity(EntityType::Line(ln)).unwrap();
            set_entity_xdata(
                &mut doc,
                h,
                PID_SEMANTICS_XDATA_APP,
                Some(valve_stroke_sem.clone()),
            );
        }
        let mut valve_slbl =
            Text::with_value("Ball Valve Type 2", Vector3::new(80.0, 96.0, 0.0)).with_height(1.8);
        valve_slbl.common.layer = "PID-SYMBOL-LABEL".to_string();
        let valve_slbl_h = doc.add_entity(EntityType::Text(valve_slbl)).unwrap();
        set_entity_xdata(
            &mut doc,
            valve_slbl_h,
            PID_SEMANTICS_XDATA_APP,
            Some(vec![
                XDataValue::String("sheet_layer=Default".to_string()),
                XDataValue::String("role=symbol-label".to_string()),
                XDataValue::String("extent=6.00x4.00".to_string()),
            ]),
        );

        // 2. Ignored non-business placement (`North Arrow` -> ignored by `LegendClassMap`)
        for (a, b) in [
            ((10.0, 250.0), (10.0, 260.0)),
            ((8.0, 255.0), (12.0, 255.0)),
        ] {
            let mut ln =
                Line::from_points(Vector3::new(a.0, a.1, 0.0), Vector3::new(b.0, b.1, 0.0));
            ln.common.layer = "Default".to_string();
            let h = doc.add_entity(EntityType::Line(ln)).unwrap();
            set_entity_xdata(
                &mut doc,
                h,
                PID_SEMANTICS_XDATA_APP,
                Some(vec![
                    XDataValue::String("sheet_layer=Default".to_string()),
                    XDataValue::String("role=symbol".to_string()),
                    XDataValue::String("extent=4.00x10.00".to_string()),
                ]),
            );
        }
        let mut ign_slbl =
            Text::with_value("NORTH ARROW", Vector3::new(10.0, 248.0, 0.0)).with_height(1.8);
        ign_slbl.common.layer = "PID-SYMBOL-LABEL".to_string();
        let ign_slbl_h = doc.add_entity(EntityType::Text(ign_slbl)).unwrap();
        set_entity_xdata(
            &mut doc,
            ign_slbl_h,
            PID_SEMANTICS_XDATA_APP,
            Some(vec![
                XDataValue::String("sheet_layer=Default".to_string()),
                XDataValue::String("role=symbol-label".to_string()),
                XDataValue::String("extent=4.00x10.00".to_string()),
            ]),
        );

        // 3. Bare `.pid` vessel placement (`Vertical Drum`)
        let mut drum_pl = LwPolyline::new();
        drum_pl.is_closed = true;
        drum_pl.common.layer = "Equipment".to_string();
        for (x, y) in [(134.0, 88.0), (146.0, 88.0), (146.0, 112.0), (134.0, 112.0)] {
            drum_pl.vertices.push(LwVertex::from_coords(x, y));
        }
        let drum_h = doc.add_entity(EntityType::LwPolyline(drum_pl)).unwrap();
        set_entity_xdata(
            &mut doc,
            drum_h,
            PID_SEMANTICS_XDATA_APP,
            Some(vec![
                XDataValue::String("sheet_layer=Equipment".to_string()),
                XDataValue::String("role=symbol".to_string()),
                XDataValue::String("extent=12.00x24.00".to_string()),
            ]),
        );
        let mut drum_slbl =
            Text::with_value("Vertical Drum", Vector3::new(140.0, 85.0, 0.0)).with_height(1.8);
        drum_slbl.common.layer = "PID-SYMBOL-LABEL".to_string();
        let drum_slbl_h = doc.add_entity(EntityType::Text(drum_slbl)).unwrap();
        set_entity_xdata(
            &mut doc,
            drum_slbl_h,
            PID_SEMANTICS_XDATA_APP,
            Some(vec![
                XDataValue::String("sheet_layer=Equipment".to_string()),
                XDataValue::String("role=symbol-label".to_string()),
                XDataValue::String("extent=12.00x24.00".to_string()),
            ]),
        );

        // 4. Bare `.pid` process pipe `LwPolyline` (no `extent=`, no `oid=`, no `class=`)
        let mut pipe_pl = LwPolyline::new();
        pipe_pl.common.layer = "Process".to_string();
        for (x, y) in [(40.0, 100.0), (77.0, 100.0), (134.0, 100.0)] {
            pipe_pl.vertices.push(LwVertex::from_coords(x, y));
        }
        let pipe_h = doc.add_entity(EntityType::LwPolyline(pipe_pl)).unwrap();
        set_entity_xdata(
            &mut doc,
            pipe_h,
            PID_SEMANTICS_XDATA_APP,
            Some(vec![
                XDataValue::String("sheet_layer=Process".to_string()),
                XDataValue::String("role=geometry".to_string()),
            ]),
        );

        // 5. Bare visible canvas `Text` labels (no `oid=`, no `label=`)
        for (txt, x, y) in [
            ("BV-7001", 78.0, 104.0),
            ("V-7002", 137.0, 115.0),
            ("80-PG-7001-B9-", 102.0, 103.0),
        ] {
            let mut t = Text::with_value(txt, Vector3::new(x, y, 0.0)).with_height(2.5);
            t.common.layer = "Labels".to_string();
            let th = doc.add_entity(EntityType::Text(t)).unwrap();
            set_entity_xdata(
                &mut doc,
                th,
                PID_SEMANTICS_XDATA_APP,
                Some(vec![
                    XDataValue::String("sheet_layer=Labels".to_string()),
                    XDataValue::String("role=text".to_string()),
                ]),
            );
        }

        let rep = promote_semantics_to_author(&mut doc, None);
        let rev = summarize_author_review(&doc);
        assert_eq!(
            rev.total_authored_symbols, 2,
            "bare .pid must merge valve strokes, ignore North Arrow, and keep vessel -> 2 symbols, got {rev:?} ({rep:?})"
        );
        assert!(
            rep.pipe_segments_promoted >= 1,
            "bare .pid pipe geometry must pair line label and promote into TopologyTable"
        );

        let opts = ConvertOptions {
            plant: "P01".to_string(),
            seed_pid_bytes: Some(synthetic_blank_seed_pid()),
            ..Default::default()
        };
        let dual =
            save_author_document_to_dual(&doc, "BARE-PID-146", &opts).expect("save bare 146");
        assert_eq!(dual.report.variant_resolution.class_default_fallback, 0);
        assert_eq!(dual.report.variant_resolution.exact_variant_id, 2);
        assert!(dual.report.piping_synthesis.pipelines >= 1);

        let xml_txt = String::from_utf8_lossy(&dual.publish.data_xml);
        assert!(
            xml_txt.contains("BV-7001"),
            "expected paired valve tag BV-7001 in XML"
        );
        assert!(
            xml_txt.contains("V-7002"),
            "expected paired vessel tag V-7002 in XML"
        );
        assert!(xml_txt.contains("80 mm-PG-7001-B9"));
        assert!(dual
            .report
            .pid_verification
            .as_ref()
            .is_some_and(super::super::export::DualVerifyReport::is_cross_file_and_a_valid));
    }
}
