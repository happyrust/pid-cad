//! Single-sheet and batch `DWG/DXF -> SmartPlant publish XML + .pid + Coverage report`
//! conversion pipeline (`L4-6` / `L4-7` / `L5-6` / `L5-8` / `L6-1` / `#127` / `#130`).

use std::collections::{BTreeMap, BTreeSet};
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

#[path = "publish_pressure.rs"]
mod publish_pressure;

use document::Document;
use serde::{Deserialize, Serialize};

use super::class_map::default_legend_class_map;
#[cfg(not(target_arch = "wasm32"))]
use super::loose::{carry_loose, oid_room, Frame, LooseCensus, LooseStrokes, SheetBorder, Stroke};
use super::recognize::{
    recognise_sppid_sheet, ConfidenceSummary, ConfidenceThresholds, ConfidenceTier, PipeLabelHit,
    PipeSegmentHit, SheetRecognition, TitleBlockInfo,
};
#[cfg(not(target_arch = "wasm32"))]
use super::sheet_layout::{
    LabelWriter, Lettering, PlacedLabel, SheetLayout, SourcePaper, SymbolPlacer,
};
use crate::io::pid_publish::{
    default_class_map, export_drawing_bundle_with_map, is_valid_hex32, load_class_map_from_json,
    parse_sppid_line_number, pipeline_uid, populate_item_tag_attributes, synthesize_piping_network,
    ClassMapSpec, ExportBundle, ExportDrawing, ExportItem, PipeRunInput, PipingSynthesisStats,
    SymbolEndpointRef, UidAllocator, UnmappedItem, VariantResolutionSummary,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::io::pid_write::LineLook;

/// Options controlling DWG/DXF-to-publish (and optional `.pid` dual-output) conversion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConvertOptions {
    pub plant: String,
    pub min_tier: ConfidenceTier,
    pub thresholds: ConfidenceThresholds,
    pub snap_tol_mm: f64,
    pub pipe_layers: Vec<String>,
    #[serde(default)]
    pub seed_pid_path: Option<String>,
    #[serde(skip)]
    pub seed_pid_bytes: Option<Vec<u8>>,
    #[serde(default)]
    pub sym_library_dir: Option<String>,
    #[serde(default)]
    pub class_map_path: Option<String>,
    #[serde(default)]
    pub external_props_path: Option<String>,
    /// Explicit engineering decision for one source drawing. Never persisted as a default.
    #[serde(skip)]
    pub reviewed_new_receiver: Option<String>,
    #[serde(default)]
    pub verify_plot_pdf: bool,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            plant: "P01".to_string(),
            min_tier: ConfidenceTier::Medium,
            thresholds: ConfidenceThresholds::default(),
            snap_tol_mm: 1.8,
            pipe_layers: vec!["11".to_string(), "PIPE".to_string(), "0".to_string()],
            seed_pid_path: None,
            seed_pid_bytes: None,
            sym_library_dir: None,
            class_map_path: None,
            external_props_path: None,
            reviewed_new_receiver: None,
            verify_plot_pdf: false,
        }
    }
}

pub(super) fn apply_configured_external_props(
    dwg: &mut ExportDrawing,
    opts: &ConvertOptions,
) -> Result<Option<super::external_props::ExternalPropsReport>, String> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(p) = opts
        .external_props_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let tbl = super::external_props::load_external_property_table(Path::new(p))?;
        let rep = super::external_props::apply_external_properties_to_drawing(dwg, &tbl);
        return Ok(Some(rep));
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = dwg;
        let _ = opts;
    }
    Ok(None)
}

pub(super) fn resolve_effective_class_map(
    opts: &ConvertOptions,
) -> Result<std::borrow::Cow<'static, ClassMapSpec>, String> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(p) = opts
        .class_map_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let raw = std::fs::read_to_string(p)
            .map_err(|e| format!("read custom class-map '{}': {e}", p))?;
        let parsed = load_class_map_from_json(&raw)?;
        return Ok(std::borrow::Cow::Owned(parsed));
    }
    #[cfg(target_arch = "wasm32")]
    let _ = opts;
    Ok(std::borrow::Cow::Borrowed(default_class_map()))
}

impl ConvertOptions {
    pub fn wants_dual_pid(&self) -> bool {
        self.seed_pid_bytes.is_some()
            || self
                .seed_pid_path
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
    }
}

/// Cross-file (`_Data.xml <-> .pid`), `a`-level (re-read + Q9 index check), and
/// `b`-level (CAD load + `pid-plot` PDF render) verification report (`#130`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DualVerifyReport {
    pub xml_rep_count: usize,
    pub matched_graphic_oids: usize,
    pub matched_model_uids: usize,
    pub matched_representation_uids: usize,
    pub missing_graphic_oids_in_pid: Vec<u32>,
    pub missing_model_uids_in_pid: Vec<String>,
    pub mismatched_links: Vec<String>,
    pub spid_matches_doc_uid: bool,
    pub a_level_index_consistent: bool,
    pub a_level_normalized_entities: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub b_level_cad_entities: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub b_level_pdf_bytes: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub b_level_pdf_primitives: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub b_level_pdf_on_page: Option<u64>,
    pub sppid_native_c1_status: String,
}

impl DualVerifyReport {
    pub fn is_cross_file_and_a_valid(&self) -> bool {
        self.xml_rep_count > 0
            && self.matched_graphic_oids == self.xml_rep_count
            && self.matched_model_uids == self.xml_rep_count
            && self.matched_representation_uids == self.xml_rep_count
            && self.missing_graphic_oids_in_pid.is_empty()
            && self.missing_model_uids_in_pid.is_empty()
            && self.mismatched_links.is_empty()
            && self.spid_matches_doc_uid
            && self.a_level_index_consistent
            && self.a_level_normalized_entities > 0
    }

    pub fn is_b_plot_valid(&self) -> bool {
        self.b_level_cad_entities.is_some_and(|n| n > 0)
            && self.b_level_pdf_bytes.is_some_and(|n| n > 0)
            && self.b_level_pdf_primitives.is_some_and(|n| n > 0)
            && self.b_level_pdf_on_page.is_some_and(|n| n > 0)
    }
}

/// Conserved endpoint attribution across all exported pipe runs (`L3-3` / `#133`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeadEndAttribution {
    pub snapped_to_port: usize,
    pub snapped_to_offpage: usize,
    pub snapped_to_tee: usize,
    pub touching_equipment_shell: usize,
    pub open_free_end: usize,
}

impl DeadEndAttribution {
    pub fn total_endpoints(&self) -> usize {
        self.snapped_to_port
            + self.snapped_to_offpage
            + self.snapped_to_tee
            + self.touching_equipment_shell
            + self.open_free_end
    }
}

/// Per-sheet pipe network chaining, family breakdown, and dead-end census (`L3-3` / `#133`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PipeNetworkCensus {
    pub runs_by_layer: BTreeMap<String, usize>,
    pub labeled_runs: usize,
    pub unlabeled_runs: usize,
    pub collinear_bridges: usize,
    pub filtered_micro_stubs: usize,
    pub dead_end_attribution: DeadEndAttribution,
}

/// One off-page connector summary on a converted sheet (`L3-4` / `#133`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffpageConnectorEntry {
    pub uid: String,
    pub target_dwg_number: Option<String>,
    pub description: Option<String>,
    pub line_label: Option<String>,
}

/// A matched reciprocal cross-sheet off-page connector pair (`L3-4` / `#133`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossSheetOpcPair {
    pub sheet_a_index: usize,
    pub sheet_a_dwg: String,
    pub uid_a: String,
    pub sheet_b_index: usize,
    pub sheet_b_dwg: String,
    pub uid_b: String,
    pub line_label: Option<String>,
}

/// Batch-level cross-sheet off-page connector pairing report (`L3-4` / `#133`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossSheetOpcReport {
    pub total_offpage_connectors: usize,
    pub with_target_dwg: usize,
    pub reciprocal_paired_connectors: usize,
    pub one_way_in_batch: usize,
    pub external_target_dwg: usize,
    pub without_target_dwg: usize,
    /// Both drawing numbers point back, including missing or conflicting lines.
    #[serde(default)]
    pub mutual_reference_endpoints: usize,
    /// No source currently verifies the flow direction independently.
    #[serde(default)]
    pub confirmed_connections: usize,
    pub pairs: Vec<CrossSheetOpcPair>,
}

/// Return unique same-line references separately from verified flow connections.
pub fn pair_cross_sheet_connectors(sheets: &[ConvertSheetReport]) -> CrossSheetOpcReport {
    use super::opc::{expand_target_dwg_codes, match_references, norm_dwg_code, Reference};
    let sheet_dwg_code: Vec<_> = sheets
        .iter()
        .map(|sh| {
            sh.title_block
                .drawing_number
                .as_deref()
                .map(norm_dwg_code)
                .unwrap_or_default()
        })
        .collect();

    #[derive(Clone)]
    struct FlatOpc {
        sheet_idx: usize,
        uid: String,
        targets: Vec<String>,
        line_label: Option<String>,
    }

    let mut flat: Vec<FlatOpc> = Vec::new();
    let mut without_target_dwg = 0usize;
    for (si, sh) in sheets.iter().enumerate() {
        for opc in &sh.offpage_connectors {
            let targets = opc
                .target_dwg_number
                .as_deref()
                .map(expand_target_dwg_codes)
                .unwrap_or_default();
            if targets.is_empty() {
                without_target_dwg += 1;
            }
            flat.push(FlatOpc {
                sheet_idx: si,
                uid: opc.uid.clone(),
                targets,
                line_label: opc.line_label.clone(),
            });
        }
    }

    let total_offpage_connectors = flat.len();
    let with_target_dwg = total_offpage_connectors.saturating_sub(without_target_dwg);

    let refs: Vec<_> = flat
        .iter()
        .map(|opc| Reference {
            sheet: opc.sheet_idx,
            targets: &opc.targets,
            line: opc.line_label.as_deref(),
        })
        .collect();
    let matched = match_references(&sheet_dwg_code, &refs);
    let target_sheets = matched.targets;
    let mut paired_mask = vec![false; flat.len()];
    let mut pairs = Vec::new();
    for (i, &peer) in matched.peers.iter().enumerate() {
        let Some(j) = peer else { continue };
        if i >= j {
            continue;
        }
        paired_mask[i] = true;
        paired_mask[j] = true;
        pairs.push(CrossSheetOpcPair {
            sheet_a_index: flat[i].sheet_idx,
            sheet_a_dwg: sheet_dwg_code[flat[i].sheet_idx].clone(),
            uid_a: flat[i].uid.clone(),
            sheet_b_index: flat[j].sheet_idx,
            sheet_b_dwg: sheet_dwg_code[flat[j].sheet_idx].clone(),
            uid_b: flat[j].uid.clone(),
            line_label: flat[i]
                .line_label
                .clone()
                .or_else(|| flat[j].line_label.clone()),
        });
    }

    let mut one_way_in_batch = 0usize;
    let mut external_target_dwg = 0usize;
    for (idx, opc) in flat.iter().enumerate() {
        if paired_mask[idx] || opc.targets.is_empty() {
            continue;
        }
        if !target_sheets[idx].is_empty() {
            one_way_in_batch += 1;
        } else {
            external_target_dwg += 1;
        }
    }

    CrossSheetOpcReport {
        total_offpage_connectors,
        with_target_dwg,
        reciprocal_paired_connectors: pairs.len() * 2,
        mutual_reference_endpoints: matched.mutual.iter().filter(|&&v| v).count(),
        confirmed_connections: 0,
        one_way_in_batch,
        external_target_dwg,
        without_target_dwg,
        pairs,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourceConflict {
    pub type_code: String,
    pub tag: String,
    pub source_handles: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkingReview {
    pub old_tag: String,
    pub new_tag: String,
    pub label_handle: String,
    pub source_conflicts: Vec<SourceConflict>,
    pub engineering_approved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoveredItem {
    pub tag: String,
    pub class: String,
    pub source: String,
    pub owner: String,
    pub labels: Vec<String>,
    pub at: (f64, f64),
    pub confidence: f64,
}

impl RecoveredItem {
    fn for_symbol(s: &super::recognize::ConvertedSymbol) -> Option<Self> {
        if !(s.source_block.starts_with("schedule ")
            || matches!(
                s.source_block.as_str(),
                "shape labelled pipe gap" | "shape recovered valve" | "shape paired valve"
            ))
        {
            return None;
        }
        Some(Self {
            tag: s.tag.clone()?,
            class: s.sppid_class.clone(),
            source: s.source_block.clone(),
            owner: format!("{:X}", s.entity_handle?),
            labels: s.tag_handles.iter().map(|h| format!("{h:X}")).collect(),
            at: s.at,
            confidence: s.confidence,
        })
    }
}

/// Structured per-sheet conversion & coverage report written to `<stem>_Coverage.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConvertSheetReport {
    /// Individually traceable additions from incomplete symbols or equipment tables.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recovered_items: Vec<RecoveredItem>,
    /// Diagnostic candidates for the three reviewed families, before XML defaults.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub valve_reviews: Vec<super::valve_properties::ValveReview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_copy: Option<WorkingReview>,
    pub drawing_name: String,
    /// Source geometry for the explicitly reviewed receiver, never published as model ports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receiver_review: Option<super::recognize::reviewed_receiver::review::ReceiverReview>,
    pub doc_uid: String,
    pub plant: String,
    #[serde(default)]
    pub title_block: TitleBlockInfo,
    pub confidence_summary: ConfidenceSummary,
    pub exported_by_class: BTreeMap<String, usize>,
    #[serde(default)]
    pub variant_resolution: VariantResolutionSummary,
    pub piping_synthesis: PipingSynthesisStats,
    #[serde(default)]
    pub pipe_network_census: PipeNetworkCensus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offpage_connectors: Vec<OffpageConnectorEntry>,
    pub total_items_written: usize,
    pub total_relations_written: usize,
    pub skipped_items: Vec<UnmappedItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_props_applied: Option<super::external_props::ExternalPropsReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid_verification: Option<DualVerifyReport>,
}

/// Outcomes are recorded at the check, independently of publication.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckOutcome {
    #[default]
    NotRun,
    Passed,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetChecks {
    pub strict_vendor: CheckOutcome,
    pub plot: CheckOutcome,
}

/// Summary of converting a single file or a directory of DWG/DXF sheets.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BatchConvertSummary {
    pub files_converted: usize,
    pub files_failed: usize,
    #[serde(default)]
    pub pid_files_written: usize,
    #[serde(default)]
    pub pdf_files_plotted: usize,
    pub total_items_written: usize,
    pub total_relations_written: usize,
    #[serde(default)]
    pub variant_resolution: VariantResolutionSummary,
    #[serde(default)]
    pub cross_sheet_opc_pairing: CrossSheetOpcReport,
    /// Published file names and hashes, never a scan of the destination directory.
    #[serde(default)]
    pub files_sha256: BTreeMap<String, String>,
    #[serde(default)]
    pub strict_pairs_checked: usize,
    #[serde(default)]
    pub plots_checked: usize,
    #[serde(default)]
    pub checks_by_sheet: BTreeMap<String, SheetChecks>,
    pub sheets: Vec<ConvertSheetReport>,
    pub errors: Vec<String>,
}

/// Dual-output bundle (`_Data.xml`, `_Meta.xml`, optional `.pid` bytes, and `_Coverage.json`).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub struct DualConvertBundle {
    pub publish: ExportBundle,
    pub pid_bytes: Option<Vec<u8>>,
    pub report: ConvertSheetReport,
    /// 写进 `.pid` 的每个图形在原图里的出处，核对图面用，不落盘。
    pub sources: Vec<super::layout_audit::SourceGraphic>,
    /// 没识别的图形带进 `.pid` 多少、哪些没带，不落盘。
    pub loose: LooseCensus,
}

/// Count the links that will actually be published. Geometry can explain an
/// unlinked end near an equipment shell, but can never turn it into a port.
pub(super) fn published_endpoint_census(
    dwg: &ExportDrawing,
    endpoints: &[SymbolEndpointRef],
    runs: &[PipeRunInput],
    snap_tol: f64,
) -> Result<(DeadEndAttribution, BTreeMap<String, String>), String> {
    let classes: BTreeMap<_, _> = dwg
        .items
        .iter()
        .map(|item| (item.uid.as_str(), item.class.as_str()))
        .collect();
    let mut connectors = BTreeMap::new();
    for item in dwg.items.iter().filter(|i| i.class == "PIDPipingConnector") {
        let [oid] = item.graphic_oids.as_slice() else {
            return Err("管段缺少唯一的图形表示。".into());
        };
        if connectors.insert(*oid, item.uid.as_str()).is_some() {
            return Err("同一图形表示对应多个管段。".into());
        }
    }
    let mut linked = BTreeMap::new();
    for rel in &dwg.relations {
        let side = match rel.def_uid.as_str() {
            "PipingEnd1Conn" => 0,
            "PipingEnd2Conn" => 1,
            _ => continue,
        };
        if linked
            .insert((rel.uid2.as_str(), side), rel.uid1.as_str())
            .is_some()
        {
            return Err("同一管段端点有多条连接关系。".into());
        }
    }

    let mut ends = DeadEndAttribution::default();
    let mut labels = BTreeMap::new();
    for run in runs {
        let uid = run
            .graphic_oid
            .and_then(|oid| connectors.remove(&oid))
            .ok_or("导出管段与图形表示不一致。")?;
        for (side, pt) in [run.start, run.end].into_iter().enumerate() {
            if let Some(target) = linked.remove(&(uid, side)) {
                match classes.get(target).copied() {
                    Some("PIDPipingPort") => ends.snapped_to_port += 1,
                    Some("PIDPipingBranchPoint") => ends.snapped_to_tee += 1,
                    Some("PIDBranchPoint") => {
                        ends.snapped_to_offpage += 1;
                        if let Some(label) = &run.line_label {
                            labels
                                .entry(target.to_owned())
                                .or_insert_with(|| label.clone());
                        }
                    }
                    _ => return Err("管段端点指向未知或不兼容的对象。".into()),
                }
            } else if endpoints.iter().any(|ep| {
                matches!(
                    ep.sppid_class.as_str(),
                    "PIDProcessVessel"
                        | "PIDMechanicalEquipment"
                        | "PIDProcessEquipment"
                        | "PIDHeatTransferEquipment"
                ) && point_in_bbox(pt, ep.bbox, 3.0 * snap_tol)
            }) {
                ends.touching_equipment_shell += 1;
            } else {
                ends.open_free_end += 1;
            }
        }
    }
    if !connectors.is_empty() || !linked.is_empty() {
        return Err("存在未归属管段或端点关系。".into());
    }
    Ok((ends, labels))
}

fn tier_rank(t: ConfidenceTier) -> u8 {
    match t {
        ConfidenceTier::High => 2,
        ConfidenceTier::Medium => 1,
        ConfidenceTier::Low => 0,
    }
}

fn is_pipe_layer(layer: &str, patterns: &[String]) -> bool {
    let lu = layer.trim().to_ascii_uppercase();
    patterns.iter().any(|p| {
        let pu = p.trim().to_ascii_uppercase();
        lu == pu || (pu == "PIPE" && lu.starts_with("PIPE"))
    })
}

fn point_to_segment_dist(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let vx = b.0 - a.0;
    let vy = b.1 - a.1;
    let len2 = vx * vx + vy * vy;
    if len2 <= 1e-12 {
        return (p.0 - a.0).hypot(p.1 - a.1);
    }
    let t = (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / len2).clamp(0.0, 1.0);
    let proj = (a.0 + t * vx, a.1 + t * vy);
    (p.0 - proj.0).hypot(p.1 - proj.1)
}

struct ChainedRun {
    points: Vec<(f64, f64)>,
    layer: String,
    /// 它的每一段是原图哪个实体画的，一段一个。跨过断口补的那一段不是哪个实体画的，是空。
    entities: Vec<Option<u64>>,
}

fn point_in_bbox(p: (f64, f64), bb: (f64, f64, f64, f64), margin: f64) -> bool {
    p.0 >= bb.0 - margin && p.0 <= bb.2 + margin && p.1 >= bb.1 - margin && p.1 <= bb.3 + margin
}

fn polyline_length(pts: &[(f64, f64)]) -> f64 {
    pts.windows(2)
        .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
        .sum()
}

/// Chain 2-degree connected pipe segments into logical pipe runs, bridging
/// collinear line-jump gaps, cutting at symbol ports and 3+-way junctions, and
/// filtering isolated micro-stubs (`L3-3` / `#133`).
fn chain_pipe_segments(
    segments: &[PipeSegmentHit],
    pipe_layers: &[String],
    port_points: &[(f64, f64)],
    symbol_bboxes: &[(f64, f64, f64, f64)],
    upm: f64,
    port_tol_mm: f64,
) -> (Vec<ChainedRun>, usize, usize) {
    let filtered: Vec<&PipeSegmentHit> = segments
        .iter()
        .filter(|s| is_pipe_layer(&s.layer, pipe_layers))
        .collect();
    if filtered.is_empty() {
        return (Vec::new(), 0, 0);
    }

    let node_tol = 0.4 * upm;
    let port_tol = port_tol_mm * upm;
    let mut node_coords: Vec<(f64, f64)> = Vec::new();
    let intern_node = |pt: (f64, f64), nodes: &mut Vec<(f64, f64)>| -> usize {
        for (idx, &existing) in nodes.iter().enumerate() {
            if (pt.0 - existing.0).hypot(pt.1 - existing.1) <= node_tol {
                return idx;
            }
        }
        let idx = nodes.len();
        nodes.push(pt);
        idx
    };

    let mut edges: Vec<(usize, usize, String)> = Vec::new();
    // 每条边是原图哪个实体的；跨过断口补的边不是哪个实体的
    let mut edge_entity: Vec<Option<u64>> = Vec::new();
    let mut adj: Vec<Vec<(usize, usize)>> = Vec::new();
    let mut drawn_edges = BTreeSet::new();
    for seg in filtered {
        let u = intern_node(seg.start, &mut node_coords);
        let v = intern_node(seg.end, &mut node_coords);
        while adj.len() <= u.max(v) {
            adj.push(Vec::new());
        }
        // Node snapping can also catch parallel strokes. Compare source coordinates.
        let key = |p: (f64, f64)| {
            (
                (p.0 * 1e6 / upm).round() as i64,
                (p.1 * 1e6 / upm).round() as i64,
            )
        };
        let (a, b) = (key(seg.start), key(seg.end));
        if u == v || !drawn_edges.insert((a.min(b), a.max(b), seg.layer.trim())) {
            continue;
        }
        let ei = edges.len();
        edges.push((u, v, seg.layer.trim().to_string()));
        edge_entity.push(seg.entity_handle);
        adj[u].push((v, ei));
        adj[v].push((u, ei));
    }

    let near_any_port = |pt: (f64, f64)| -> bool {
        port_points
            .iter()
            .any(|&pp| (pt.0 - pp.0).hypot(pt.1 - pp.1) <= port_tol)
    };

    // Collinear micro-gap bridging across line jumps / inline label breaks (`0.4..=6.5 mm`).
    let deg1_nodes: Vec<usize> = (0..node_coords.len())
        .filter(|&vi| adj.get(vi).map_or(0, Vec::len) == 1 && !near_any_port(node_coords[vi]))
        .collect();
    let mut bridge_cands: Vec<(i64, usize, usize, String)> = Vec::new();
    let min_seg_for_bridge = 2.0 * upm;
    let max_gap = 6.5 * upm;
    let max_lat = 0.45 * upm;

    for idx_a in 0..deg1_nodes.len() {
        let u = deg1_nodes[idx_a];
        let (u_nb, u_ei) = adj[u][0];
        let pu = node_coords[u];
        let p_unb = node_coords[u_nb];
        let len_u = (pu.0 - p_unb.0).hypot(pu.1 - p_unb.1);
        if len_u < min_seg_for_bridge {
            continue;
        }
        // Outward ray direction from `u` away from `u_nb`
        let du = ((pu.0 - p_unb.0) / len_u, (pu.1 - p_unb.1) / len_u);
        let lay_u = &edges[u_ei].2;

        for &v in &deg1_nodes[(idx_a + 1)..] {
            let (v_nb, v_ei) = adj[v][0];
            if u_nb == v || v_nb == u || &edges[v_ei].2 != lay_u {
                continue;
            }
            let pv = node_coords[v];
            let gap_vec = (pv.0 - pu.0, pv.1 - pu.1);
            let gap_len = gap_vec.0.hypot(gap_vec.1);
            if !(node_tol..=max_gap).contains(&gap_len) {
                continue;
            }
            let p_vnb = node_coords[v_nb];
            let len_v = (pv.0 - p_vnb.0).hypot(pv.1 - p_vnb.1);
            if len_v < min_seg_for_bridge {
                continue;
            }
            // Outward ray from `v` away from `v_nb` must oppose `du` (`du · dv <= -0.990`)
            let dv = ((pv.0 - p_vnb.0) / len_v, (pv.1 - p_vnb.1) / len_v);
            let anti_dot = -(du.0 * dv.0 + du.1 * dv.1);
            let forward_proj = (gap_vec.0 * du.0 + gap_vec.1 * du.1) / gap_len;
            let lat_off = (gap_vec.0 * (-du.1) + gap_vec.1 * du.0).abs();
            if anti_dot < 0.990 || forward_proj < 0.990 || lat_off > max_lat {
                continue;
            }
            let mid = ((pu.0 + pv.0) * 0.5, (pu.1 + pv.1) * 0.5);
            if symbol_bboxes
                .iter()
                .any(|&bb| point_in_bbox(mid, bb, 0.2 * upm))
            {
                continue;
            }
            bridge_cands.push(((gap_len * 1000.0) as i64, u, v, lay_u.clone()));
        }
    }
    bridge_cands.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    let mut bridged_node = vec![false; node_coords.len()];
    let mut collinear_bridges = 0usize;
    for (_, u, v, lay) in bridge_cands {
        if bridged_node[u] || bridged_node[v] {
            continue;
        }
        bridged_node[u] = true;
        bridged_node[v] = true;
        let ei = edges.len();
        edges.push((u, v, lay));
        edge_entity.push(None);
        adj[u].push((v, ei));
        adj[v].push((u, ei));
        collinear_bridges += 1;
    }

    let v_count = node_coords.len();
    let mut is_stop = vec![false; v_count];
    for (vi, &nc) in node_coords.iter().enumerate() {
        if adj.get(vi).map_or(0, Vec::len) != 2 || near_any_port(nc) {
            is_stop[vi] = true;
        }
    }

    let mut used_edge = vec![false; edges.len()];
    let mut raw_runs = Vec::new();
    // 一条管线的各段是原图哪个实体画的，写进 `.pid` 时一段一段照着画
    let drawn_by = |run_edges: &[usize]| -> Vec<Option<u64>> {
        run_edges.iter().map(|&ei| edge_entity[ei]).collect()
    };

    for start_v in 0..v_count {
        if !is_stop[start_v] {
            continue;
        }
        for &(next_v, first_ei) in &adj[start_v] {
            if used_edge[first_ei] {
                continue;
            }
            used_edge[first_ei] = true;
            let lay = edges[first_ei].2.clone();
            let mut pts = vec![node_coords[start_v], node_coords[next_v]];
            let mut run_edges = vec![first_ei];
            let mut cur = next_v;
            while !is_stop[cur] {
                let Some(&(nxt, nei)) = adj[cur].iter().find(|&&(_, ei)| !used_edge[ei]) else {
                    break;
                };
                used_edge[nei] = true;
                pts.push(node_coords[nxt]);
                run_edges.push(nei);
                cur = nxt;
            }
            raw_runs.push((
                start_v,
                cur,
                ChainedRun {
                    points: pts,
                    layer: lay,
                    entities: drawn_by(&run_edges),
                },
            ));
        }
    }

    for start_ei in 0..edges.len() {
        if used_edge[start_ei] {
            continue;
        }
        used_edge[start_ei] = true;
        let (u, v, ref lay) = edges[start_ei];
        let mut pts = vec![node_coords[u], node_coords[v]];
        let mut run_edges = vec![start_ei];
        let mut cur = v;
        while cur != u {
            let Some(&(nxt, nei)) = adj[cur].iter().find(|&&(_, ei)| !used_edge[ei]) else {
                break;
            };
            used_edge[nei] = true;
            pts.push(node_coords[nxt]);
            run_edges.push(nei);
            cur = nxt;
        }
        raw_runs.push((
            u,
            cur,
            ChainedRun {
                points: pts,
                layer: lay.clone(),
                entities: drawn_by(&run_edges),
            },
        ));
    }

    let min_stub_len = 2.0 * upm;
    let max_arrow_span = 2.4 * upm;
    let mut out = Vec::new();
    let mut filtered_micro_stubs = 0usize;
    for (u_idx, v_idx, cr) in raw_runs {
        let len = polyline_length(&cr.points);
        let span = if cr.points.is_empty() {
            0.0
        } else {
            let mut x0 = f64::INFINITY;
            let mut y0 = f64::INFINITY;
            let mut x1 = f64::NEG_INFINITY;
            let mut y1 = f64::NEG_INFINITY;
            for &(px, py) in &cr.points {
                x0 = x0.min(px);
                y0 = y0.min(py);
                x1 = x1.max(px);
                y1 = y1.max(py);
            }
            (x1 - x0).hypot(y1 - y0)
        };
        let deg_u = adj.get(u_idx).map_or(0, Vec::len);
        let deg_v = adj.get(v_idx).map_or(0, Vec::len);
        let anchored = deg_u >= 3
            || deg_v >= 3
            || cr.points.first().is_some_and(|&p| near_any_port(p))
            || cr.points.last().is_some_and(|&p| near_any_port(p));
        if (len < min_stub_len || span < max_arrow_span) && !anchored {
            filtered_micro_stubs += cr.points.len().saturating_sub(1).max(1);
            continue;
        }
        out.push(cr);
    }

    (out, collinear_bridges, filtered_micro_stubs)
}

fn nearest_label_for_run(
    run: &ChainedRun,
    labels: &[PipeLabelHit],
    max_dist: f64,
) -> Option<String> {
    let mut best: Option<(f64, &str)> = None;
    for lb in labels {
        let d = run
            .points
            .windows(2)
            .map(|w| point_to_segment_dist(lb.at, w[0], w[1]))
            .fold(f64::INFINITY, f64::min);
        if d <= max_dist && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, lb.raw_text.as_str()));
        }
    }
    best.map(|(_, s)| s.to_string())
}

// Tee cuts can split one source stroke into arbitrarily many runs.
// Carry a unique number only along touching pieces of that same straight entity.
fn retain_straight_labels(runs: &[ChainedRun], labels: &mut [Option<String>], upm: f64) {
    let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
    let eps = 1e-5 * upm;
    for (idx, run) in runs.iter().enumerate() {
        for (pair, &handle) in run.points.windows(2).zip(&run.entities) {
            let Some(h) = handle else { continue };
            let (a, b) = (pair[0], pair[1]);
            let (x, y, row, vertical) = if (a.1 - b.1).abs() < eps {
                (a.0, b.0, a.1, false)
            } else if (a.0 - b.0).abs() < eps {
                (a.1, b.1, a.0, true)
            } else {
                continue;
            };
            groups
                .entry((h, &run.layer, vertical, (row / eps).round() as i64))
                .or_default()
                .push((x.min(y), x.max(y), idx));
        }
    }
    for mut pieces in groups.into_values().filter(|p| p.len() > 1) {
        pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
        if pieces.windows(2).any(|w| (w[0].1 - w[1].0).abs() > eps) {
            continue;
        }
        let names: BTreeSet<_> = pieces.iter().filter_map(|p| labels[p.2].clone()).collect();
        if names.len() != 1 {
            continue;
        }
        for (_, _, i) in pieces {
            if labels[i].is_none() && runs[i].points.len() == 2 {
                labels[i] = names.first().cloned();
            }
        }
    }
}

fn carry_valve_labels(
    runs: &[ChainedRun],
    valves: &[(super::promote::ownership::Faces, String)],
    labels: &[PipeLabelHit],
    names: &mut [Option<String>],
    upm: f64,
    snap: f64,
) {
    let mut proposals = BTreeMap::<usize, BTreeSet<String>>::new();
    for (faces, size) in valves {
        let mut ends = [Vec::new(), Vec::new()];
        for (i, run) in runs.iter().enumerate() {
            if run.points.len() < 2 {
                continue;
            }
            let last = run.points.len() - 1;
            for (side, contacts) in ends.iter_mut().enumerate() {
                for (near, far) in [(0, 1), (last, last - 1)] {
                    if faces.meets(side, run.points[near], run.points[far], snap) {
                        contacts.push(i);
                    }
                }
            }
        }
        let ([a], [b]) = (ends[0].as_slice(), ends[1].as_slice()) else {
            continue;
        };
        if a == b || runs[*a].layer != runs[*b].layer {
            continue;
        }
        for (&from, &to) in [(a, b), (b, a)] {
            let Some(tag) = names[from].as_ref() else {
                continue;
            };
            let points = &runs[to].points;
            if names[to].is_some()
                || points.len() != 2
                || labels
                    .iter()
                    .any(|lb| point_to_segment_dist(lb.at, points[0], points[1]) <= 18.0 * upm)
            {
                continue;
            }
            if let Some(line) = parse_sppid_line_number(tag) {
                if nominally_equal(size, &line.nominal_diameter_attr) {
                    proposals.entry(to).or_default().insert(tag.clone());
                }
            }
        }
    }
    for (index, choices) in proposals {
        if choices.len() == 1 {
            names[index] = choices.into_iter().next();
        }
    }
}

pub(super) fn nominally_equal(a: &str, b: &str) -> bool {
    fn value(raw: &str) -> Option<u32> {
        let s = raw.trim();
        if let Some(mm) = s.strip_suffix(" mm") {
            return mm.trim().parse().ok();
        }
        let n = s.strip_suffix(" in")?.trim();
        Some(match n {
            "1/2" | "0.5" => 15,
            "3/4" | "0.75" => 20,
            "1" => 25,
            "1 1/4" | "1.25" => 32,
            "1 1/2" | "1.5" => 40,
            "2" => 50,
            "2 1/2" | "2.5" => 65,
            "3" => 80,
            "4" => 100,
            "5" => 125,
            "6" => 150,
            "8" => 200,
            "10" => 250,
            "12" => 300,
            "14" => 350,
            "16" => 400,
            "18" => 450,
            "20" => 500,
            "22" => 550,
            "24" => 600,
            _ => return None,
        })
    }
    value(a).is_some_and(|v| v > 0 && value(b) == Some(v))
}

#[cfg(test)]
mod valve_label_tests {
    use super::*;
    use document::entities::Line;
    use document::types::Vector3;

    #[test]
    fn inline_label_needs_matching_size_unique_ends_and_no_competing_label() {
        let mut doc = document::Document::new();
        let members = [
            ((0., -1.), (0., 1.)),
            ((4., -1.), (4., 1.)),
            ((0., 1.), (4., -1.)),
            ((0., -1.), (4., 1.)),
        ]
        .map(|(a, b)| {
            doc.add_entity(document::EntityType::Line(Line::from_points(
                Vector3::new(a.0, a.1, 0.),
                Vector3::new(b.0, b.1, 0.),
            )))
            .unwrap()
        });
        let faces = super::super::promote::ownership::Faces::from_members(
            &doc,
            members.into_iter(),
            (0., -1., 4., 1.),
        )
        .unwrap();
        let tag = "100-PG-02011-B9-";
        let run = |x, y| ChainedRun {
            points: vec![(x, 0.), (y, 0.)],
            layer: "11".into(),
            entities: vec![Some(1)],
        };
        for reverse in [true, false] {
            for mode in 0..7 {
                let mut runs = vec![run(-45., 0.), run(4., 20.)];
                let mut tags = vec![Some(tag.to_owned()), None];
                let mut labels = vec![];
                let mut size = "4 in";
                match mode {
                    1 => size = "6 in",
                    2 => runs[1].layer = "other".into(),
                    3 => {
                        runs.push(run(4., 50.));
                        tags.push(None);
                    }
                    4 => labels.push(PipeLabelHit {
                        raw_text: "150-W-02101-B7-".into(),
                        at: (14., 2.),
                        layer: "11".into(),
                    }),
                    5 => runs[1].points[1] = (4., 12.),
                    6 => size = "unknown",
                    _ => (),
                }
                if reverse {
                    for row in &mut runs {
                        row.points.reverse();
                    }
                }
                carry_valve_labels(&runs, &[(faces, size.into())], &labels, &mut tags, 1., 1.8);
                assert_eq!(tags[1].as_deref(), (mode == 0).then_some(tag));
            }
        }
    }
}

struct PlacedSymbolRef {
    sym_idx: usize,
    graphic_oid: u32,
}

struct PlacedRunRef {
    points: Vec<(f64, f64)>,
    graphic_oid: u32,
    /// 它的每一段是原图哪个实体画的，写进 `.pid` 时一段一段照着粗细、虚实画。
    entities: Vec<Option<u64>>,
}

struct CoreConversionState {
    valve_inputs: super::valve_properties::Inputs,
    ordinary_symbols: usize,
    rec: SheetRecognition,
    dwg: ExportDrawing,
    report: ConvertSheetReport,
    placed_symbols: Vec<PlacedSymbolRef>,
    placed_runs: Vec<PlacedRunRef>,
}

/// A fresh recognition, with an optional verified single-label change.
/// Keep the original tag for UID allocation and publish the current tag.
pub(super) struct RecognizedInput {
    pub sheet: SheetRecognition,
    pub retag: Option<(usize, String)>,
}

fn build_core_conversion(
    doc: &Document,
    doc_name: &str,
    opts: &ConvertOptions,
    seed_reserved_oids: Option<(u32, &BTreeSet<u32>)>,
    recognized: Option<RecognizedInput>,
) -> Result<CoreConversionState, String> {
    let map = default_legend_class_map();
    let RecognizedInput { mut sheet, retag } = recognized.unwrap_or_else(|| RecognizedInput {
        sheet: recognise_sppid_sheet(doc, map, opts.thresholds),
        retag: None,
    });
    let original = if let Some((idx, tag)) = retag {
        let prior = sheet
            .symbols
            .get_mut(idx)
            .and_then(|s| s.tag.replace(tag))
            .ok_or("改号对象缺少原始位号。")?;
        Some((idx, prior))
    } else {
        None
    };
    let mut rec = sheet;
    let ordinary_symbols = rec.symbols.len();
    if let Some(tag) = opts.reviewed_new_receiver.as_deref() {
        if seed_reserved_oids.is_none()
            || opts
                .sym_library_dir
                .as_deref()
                .is_none_or(|s| s.trim().is_empty())
            || opts.external_props_path.is_some()
        {
            return Err("审定收球筒须有空白模板、原生符号库且不能叠加外部属性表。".into());
        }
        let catalog = resolve_effective_class_map(opts)?;
        super::recognize::reviewed_receiver::append(doc, &mut rec, tag, &catalog)?;
    }
    let upm = rec.units_per_mm.max(1e-6);

    let effective_doc_name: String =
        if doc_name.trim().is_empty() || doc_name.trim().eq_ignore_ascii_case("untitled") {
            rec.title_block
                .drawing_title
                .clone()
                .or_else(|| rec.title_block.drawing_number.clone())
                .unwrap_or_else(|| doc_name.to_string())
        } else {
            doc_name.to_string()
        };

    let mut alloc = UidAllocator::new(&opts.plant, &effective_doc_name);
    if let Some((min_next, reserved)) = seed_reserved_oids {
        alloc.reserve_graphic_oids(min_next, reserved);
    }

    let doc_uid = alloc.alloc_primary_uid(None, &format!("drawing:{effective_doc_name}"));
    let mut dwg = ExportDrawing::new(&opts.plant, &doc_uid, &effective_doc_name);

    let mut exported_by_class: BTreeMap<String, usize> = BTreeMap::new();
    let mut endpoints: Vec<SymbolEndpointRef> = Vec::new();
    let mut all_ports: Vec<(f64, f64)> = Vec::new();
    let mut placed_symbols: Vec<PlacedSymbolRef> = Vec::new();

    let mut valve_inputs = super::valve_properties::Inputs::default();
    let set_pressures = publish_pressure::values(doc, &rec.symbols);
    for (idx, sym) in rec.symbols.iter().enumerate() {
        if !sym.known || tier_rank(sym.tier) < tier_rank(opts.min_tier) {
            dwg.unmapped.push(UnmappedItem {
                source_id: format!("sym#{idx}@({:.2},{:.2})", sym.at.0, sym.at.1),
                raw_class: sym.source_block.clone(),
                tag: sym.tag.clone(),
                reason: if !sym.known {
                    "unmapped_block".to_string()
                } else {
                    format!("below_min_confidence_tier({:?})", sym.tier)
                },
            });
            continue;
        }

        let stable_key = format!(
            "sym:{}:{}:{idx}:{:.2},{:.2}",
            sym.sppid_class,
            original
                .as_ref()
                .filter(|(owner, _)| *owner == idx)
                .map(|(_, tag)| tag.as_str())
                .or(sym.tag.as_deref())
                .unwrap_or(""),
            sym.at.0,
            sym.at.1
        );
        let uid = alloc.alloc_primary_uid(None, &stable_key);
        // Reserve the reviewed symbol after the ordinary pipe graphics so
        // every existing representation and its relation UIDs remain stable.
        let reviewed = idx >= ordinary_symbols;
        let goid = if reviewed {
            0
        } else {
            alloc.alloc_graphic_oid(None)
        };

        let mut attrs: BTreeMap<(String, String), String> = BTreeMap::new();
        if sym.sppid_class == "PIDBranchPoint" {
            if let Some(ref tf) = sym.to_from_text {
                attrs.insert(
                    ("IOffpageConnector".to_string(), "ToFromText".to_string()),
                    tf.clone(),
                );
            }
        }
        if let Some(pressure) = set_pressures.get(&idx) {
            attrs.insert(
                ("IPressureReliefItem".into(), "ReliefPressure".into()),
                pressure.clone(),
            );
        }
        if let Some(model) = super::recognize::legacy_headers::valve_model(sym) {
            attrs.insert(
                ("IPipingComponent".into(), "PipModelCode".into()),
                model.into(),
            );
        }
        if sym.sppid_class == "PIDPipingComponent" && sym.description.as_deref() == Some("利旧") {
            super::valve_notes::apply_reuse(&mut attrs);
        }
        if matches!(sym.sppid_class.as_str(), "PIDNozzle" | "PIDPipingComponent") {
            if let Some(ref nd) = sym.nominal_diameter {
                attrs.insert(
                    (
                        "IPipeCrossSectionItem".to_string(),
                        "NominalDiameter".to_string(),
                    ),
                    nd.clone(),
                );
            }
        }

        let mut item = ExportItem {
            uid: uid.clone(),
            class: sym.sppid_class.clone(),
            name: sym.tag.clone(),
            description: sym.description.clone(),
            variant_id: sym.variant_id.clone(),
            symbol_path: sym.symbol_path.clone(),
            graphic_oids: vec![goid],
            attributes: attrs,
        };
        populate_item_tag_attributes(&mut item);
        valve_inputs.recognized(
            &item,
            super::valve_properties::recognized_kind(&sym.layer, &sym.source_block),
        );

        *exported_by_class
            .entry(sym.sppid_class.clone())
            .or_default() += 1;
        let mut ports = sym.ports.clone();
        if super::recognize::legacy_headers::valve_model(sym).is_some() && ports.len() == 5 {
            let (x0, y0, x1, y1) = sym.bbox;
            // Match the negative and positive axial faces used during promotion.
            ports = if y1 - y0 > x1 - x0 {
                vec![((x0 + x1) / 2., y0), ((x0 + x1) / 2., y1)]
            } else {
                vec![(x0, (y0 + y1) / 2.), (x1, (y0 + y1) / 2.)]
            };
        }
        all_ports.extend(ports.iter().copied());
        endpoints.push(SymbolEndpointRef {
            symbol_uid: uid,
            sppid_class: sym.sppid_class.clone(),
            bbox: sym.bbox,
            ports,
        });
        placed_symbols.push(PlacedSymbolRef {
            sym_idx: idx,
            graphic_oid: goid,
        });
        dwg.items.push(item);
    }

    let sym_bboxes: Vec<(f64, f64, f64, f64)> = endpoints
        .iter()
        .filter(|ep| {
            !matches!(
                ep.sppid_class.as_str(),
                "PIDProcessVessel"
                    | "PIDMechanicalEquipment"
                    | "PIDProcessEquipment"
                    | "PIDHeatTransferEquipment"
            )
        })
        .map(|ep| ep.bbox)
        .collect();
    // A loose valve may share the pipe layer. Its strokes already belong to
    // the placed component and must not compete with the actual pipe ends.
    let component_strokes: BTreeSet<_> = placed_symbols
        .iter()
        .map(|ps| &rec.symbols[ps.sym_idx])
        .filter(|sym| sym.sppid_class == "PIDPipingComponent")
        .flat_map(|sym| sym.member_handles.iter().copied().chain(sym.entity_handle))
        .collect();
    let marks = super::inline_marks::paired_face_marks(doc, &rec, &component_strokes);
    rec.pipe_segments.retain(|segment| {
        !segment
            .entity_handle
            .is_some_and(|id| component_strokes.contains(&id) || marks.contains(&id))
    });
    let (chained, collinear_bridges, filtered_micro_stubs) = chain_pipe_segments(
        &rec.pipe_segments,
        &opts.pipe_layers,
        &all_ports,
        &sym_bboxes,
        upm,
        opts.snap_tol_mm,
    );
    let label_dist = 18.0 * upm;
    let mut run_labels: Vec<Option<String>> = chained
        .iter()
        .map(|cr| nearest_label_for_run(cr, &rec.pipe_labels, label_dist))
        .collect();

    retain_straight_labels(&chained, &mut run_labels, upm);
    let valves: Vec<_> = rec
        .symbols
        .iter()
        .filter_map(|sym| {
            super::recognize::legacy_headers::valve_model(sym)?;
            let size = sym.nominal_diameter.as_ref()?;
            let faces = super::promote::ownership::Faces::from_members(
                doc,
                sym.member_handles
                    .iter()
                    .copied()
                    .map(document::Handle::new),
                sym.bbox,
            )?;
            Some((faces, size.clone()))
        })
        .collect();
    carry_valve_labels(
        &chained,
        &valves,
        &rec.pipe_labels,
        &mut run_labels,
        upm,
        opts.snap_tol_mm * upm,
    );
    // Propagate unambiguous line label across shared junctions on the same layer (`L3-3`).
    let junc_tol = opts.snap_tol_mm * upm;
    for _pass in 0..2 {
        let mut next_labels = run_labels.clone();
        for (ri, cr) in chained.iter().enumerate() {
            if run_labels[ri].is_some() {
                continue;
            }
            let Some(&s_pt) = cr.points.first() else {
                continue;
            };
            let Some(&e_pt) = cr.points.last() else {
                continue;
            };
            let mut neighbor_set: BTreeSet<&str> = BTreeSet::new();
            for (oj, ocr) in chained.iter().enumerate() {
                if oj == ri || ocr.layer != cr.layer {
                    continue;
                }
                let Some(ref olbl) = run_labels[oj] else {
                    continue;
                };
                let (Some(&os), Some(&oe)) = (ocr.points.first(), ocr.points.last()) else {
                    continue;
                };
                let touches = (s_pt.0 - os.0).hypot(s_pt.1 - os.1) <= junc_tol
                    || (s_pt.0 - oe.0).hypot(s_pt.1 - oe.1) <= junc_tol
                    || (e_pt.0 - os.0).hypot(e_pt.1 - os.1) <= junc_tol
                    || (e_pt.0 - oe.0).hypot(e_pt.1 - oe.1) <= junc_tol;
                if touches {
                    neighbor_set.insert(olbl.as_str());
                }
            }
            if neighbor_set.len() == 1 {
                if let Some(&only) = neighbor_set.iter().next() {
                    next_labels[ri] = Some(only.to_string());
                }
            }
        }
        run_labels = next_labels;
    }

    let mut runs_by_layer: BTreeMap<String, usize> = BTreeMap::new();
    let mut labeled_runs = 0usize;
    let mut unlabeled_runs = 0usize;
    let mut run_inputs: Vec<PipeRunInput> = Vec::new();
    let mut placed_runs: Vec<PlacedRunRef> = Vec::new();
    for (cr, line_label) in chained.iter().zip(run_labels) {
        let Some(&start) = cr.points.first() else {
            continue;
        };
        let Some(&end) = cr.points.last() else {
            continue;
        };
        *runs_by_layer.entry(cr.layer.clone()).or_default() += 1;
        if line_label.is_some() {
            labeled_runs += 1;
        } else {
            unlabeled_runs += 1;
        }
        let rgoid = alloc.alloc_graphic_oid(None);
        run_inputs.push(PipeRunInput {
            start,
            end,
            line_label,
            graphic_oid: Some(rgoid),
        });
        placed_runs.push(PlacedRunRef {
            points: cr.points.clone(),
            graphic_oid: rgoid,
            entities: cr.entities.clone(),
        });
    }

    if opts.reviewed_new_receiver.is_some() {
        if placed_symbols
            .last()
            .is_none_or(|ps| ps.sym_idx + 1 != rec.symbols.len() || ps.graphic_oid != 0)
        {
            return Err("审定收球筒顺序异常。".into());
        }
        for (ps, item) in placed_symbols.iter_mut().zip(&mut dwg.items) {
            if ps.graphic_oid == 0 {
                ps.graphic_oid = alloc.alloc_graphic_oid(None);
                item.graphic_oids[0] = ps.graphic_oid;
            }
        }
    }

    let mut piping_stats = synthesize_piping_network(
        &mut dwg,
        &mut alloc,
        &endpoints,
        &run_inputs,
        opts.snap_tol_mm * upm,
    )?;

    let mut existing_pipelines: BTreeSet<String> = dwg
        .items
        .iter()
        .filter(|i| i.class == "PIDPipeline")
        .filter_map(|i| i.name.clone())
        .collect();
    for lb in &rec.pipe_labels {
        if let Some(parsed) = parse_sppid_line_number(&lb.raw_text) {
            let pname = parsed.pipeline_name();
            if existing_pipelines.insert(pname.clone()) {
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

    let (dead_end_attribution, opc_line_label) =
        published_endpoint_census(&dwg, &endpoints, &run_inputs, opts.snap_tol_mm * upm)?;

    let mut offpage_connectors: Vec<OffpageConnectorEntry> = Vec::new();
    for ps in &placed_symbols {
        let sym = &rec.symbols[ps.sym_idx];
        if sym.sppid_class != "PIDBranchPoint" {
            continue;
        }
        let Some(ep_item) = dwg
            .items
            .iter()
            .find(|it| it.graphic_oids.contains(&ps.graphic_oid))
        else {
            continue;
        };
        offpage_connectors.push(OffpageConnectorEntry {
            uid: ep_item.uid.clone(),
            target_dwg_number: sym.to_from_text.clone(),
            description: sym.description.clone(),
            line_label: opc_line_label.get(&ep_item.uid).cloned(),
        });
    }

    let pipe_network_census = PipeNetworkCensus {
        runs_by_layer,
        labeled_runs,
        unlabeled_runs,
        collinear_bridges,
        filtered_micro_stubs,
        dead_end_attribution,
    };

    let external_props_applied = apply_configured_external_props(&mut dwg, opts)?;
    if external_props_applied.is_some() {
        valve_inputs.validate_overlay(&dwg.items)?;
    }

    let report = ConvertSheetReport {
        valve_reviews: Vec::new(),
        working_copy: None,
        recovered_items: placed_symbols
            .iter()
            .filter_map(|p| RecoveredItem::for_symbol(&rec.symbols[p.sym_idx]))
            .collect(),
        drawing_name: effective_doc_name,
        receiver_review: opts.reviewed_new_receiver.as_ref().and_then(|_| {
            let receiver = rec.symbols.last()?;
            super::recognize::reviewed_receiver::review::inspect(doc, &receiver.member_handles)
        }),
        doc_uid,
        plant: opts.plant.clone(),
        title_block: rec.title_block.clone(),
        confidence_summary: rec.confidence_summary.clone(),
        exported_by_class,
        variant_resolution: VariantResolutionSummary::default(),
        piping_synthesis: piping_stats,
        pipe_network_census,
        offpage_connectors,
        total_items_written: dwg.items.len(),
        total_relations_written: dwg.relations.len(),
        skipped_items: dwg.unmapped.clone(),
        external_props_applied,
        pid_verification: None,
    };

    Ok(CoreConversionState {
        valve_inputs,
        ordinary_symbols,
        rec,
        dwg,
        report,
        placed_symbols,
        placed_runs,
    })
}

/// Convert an in-memory `Document` into `(_Data.xml, _Meta.xml, _Coverage.json)` bytes.
pub fn convert_document_to_publish(
    doc: &Document,
    doc_name: &str,
    opts: &ConvertOptions,
) -> Result<(ExportBundle, ConvertSheetReport), String> {
    publish_recognized(doc, doc_name, opts, None)
}

fn publish_recognized(
    doc: &Document,
    doc_name: &str,
    opts: &ConvertOptions,
    recognized: Option<RecognizedInput>,
) -> Result<(ExportBundle, ConvertSheetReport), String> {
    let mut state = build_core_conversion(doc, doc_name, opts, None, recognized)?;
    let eff_map = resolve_effective_class_map(opts)?;
    state.report.valve_reviews = state.valve_inputs.reviews(&state.dwg.items, &eff_map);
    let (mut bundle, var_res) = export_drawing_bundle_with_map(&state.dwg, &eff_map)?;
    state.report.variant_resolution = var_res;
    bundle.coverage_json = serde_json::to_string_pretty(&state.report)
        .map_err(|e| format!("serialize coverage report: {e}"))?;
    Ok((bundle, state.report))
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn load_configured_seed(
    doc: &Document,
    opts: &ConvertOptions,
) -> Result<(pid_parse::PidPackage, Option<String>), String> {
    use crate::io::pid_write::{
        list_seeds_in_refdata_zip, load_seed_from_bytes, load_seed_from_path,
        load_seed_from_refdata_zip,
    };

    if let Some(ref raw) = opts.seed_pid_bytes {
        let pkg = load_seed_from_bytes(raw)?;
        return Ok((pkg, None));
    }

    let spec = opts
        .seed_pid_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "no seed_pid_path or seed_pid_bytes configured".to_string())?;

    if let Some((zip_part, entry_part)) = spec.split_once("::") {
        let pkg = load_seed_from_refdata_zip(Path::new(zip_part), entry_part.trim())?;
        let tpl = infer_igr_for_seed_name(entry_part.trim());
        return Ok((pkg, tpl));
    }

    let path = Path::new(spec);
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
    {
        let preferred = SourcePaper::of(doc).template_name();
        let available = list_seeds_in_refdata_zip(path)?;
        let chosen = available
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(preferred))
            .or_else(|| {
                available
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case("A1-W-New.pid"))
            })
            .or_else(|| available.first())
            .map(|(n, _)| n.clone())
            .ok_or_else(|| format!("no .pid seeds found in {}", path.display()))?;
        let pkg = load_seed_from_refdata_zip(path, &chosen)?;
        let tpl = infer_igr_for_seed_name(&chosen);
        return Ok((pkg, tpl));
    }

    let pkg = load_seed_from_path(path)?;
    let tpl = path
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(infer_igr_for_seed_name);
    Ok((pkg, tpl))
}

#[cfg(not(target_arch = "wasm32"))]
fn infer_igr_for_seed_name(seed_name: &str) -> Option<String> {
    let stem = Path::new(seed_name).file_stem()?.to_str()?;
    if let Some(prefix) = stem.strip_suffix("-New") {
        Some(format!("{prefix} - New.igr"))
    } else {
        Some(format!("{stem}.igr"))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn pick_seed_style_ids(seed: &pid_parse::PidPackage) -> (u32, u32) {
    use pid_parse::parsers::sheet_records::{parse_live_psm_header, SheetChain};

    let mut line_style_id: Option<u32> = None;
    let mut text_style_id: Option<u32> = None;
    if let Some(sc) = seed.get_stream("/StyleCluster") {
        for start in SheetChain::walk(&sc.data).starts {
            let Some(hdr) = parse_live_psm_header(&sc.data, start) else {
                continue;
            };
            let Some(id_bytes) = sc.data.get(hdr.body_start + 14..hdr.body_start + 18) else {
                continue;
            };
            let style_id = u32::from_le_bytes([id_bytes[0], id_bytes[1], id_bytes[2], id_bytes[3]]);
            if style_id == 0 {
                continue;
            }
            if hdr.type_code == 0x002E && line_style_id.is_none() {
                line_style_id = Some(style_id);
            } else if hdr.type_code == 0x002C && text_style_id.is_none() {
                text_style_id = Some(style_id);
            }
        }
    }
    (line_style_id.unwrap_or(1), text_style_id.unwrap_or(1))
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn compute_representation_uid_map(
    dwg: &ExportDrawing,
) -> BTreeMap<(String, u32), String> {
    let mut rep_alloc = UidAllocator::new(&dwg.plant, &dwg.doc_name);
    let _ = rep_alloc.alloc_primary_uid(Some(&dwg.doc_uid), "doc");
    for item in &dwg.items {
        if is_valid_hex32(&item.uid) {
            let _ = rep_alloc.alloc_primary_uid(Some(&item.uid), &item.uid);
        }
    }
    let mut out = BTreeMap::new();
    for item in &dwg.items {
        for &oid in &item.graphic_oids {
            let rep_uid = rep_alloc.alloc_primary_uid(None, &format!("rep:{}:{oid}", item.uid));
            out.insert((item.uid.clone(), oid), rep_uid);
        }
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn draw_run(
    inc: &mut crate::io::pid_write::PidWriteIncrements,
    layout: &SheetLayout,
    line_style_id: u32,
    graphic_oid: u32,
    source: &[(f64, f64)],
    looks: &[Option<super::loose::SourceLook>],
) -> Stroke {
    use crate::io::pid_write::{AddedLineSpec, AddedPolylineSpec};
    let mm_per_unit = layout.mm_per_unit();
    let mapped_pts: Vec<(f64, f64)> = source.iter().map(|&p| layout.map(p)).collect();
    let pens: Vec<Option<LineLook>> = looks
        .iter()
        .map(|look| look.as_ref().map(|look| look.written(mm_per_unit)))
        .collect();
    let stretches = stretches_by_pen(&pens);
    let length = |stretch: &(usize, usize, Option<&LineLook>)| {
        polyline_length(&mapped_pts[stretch.0..=stretch.1])
    };
    let own = (0..stretches.len())
        .max_by(|a, b| length(&stretches[*a]).total_cmp(&length(&stretches[*b])));
    for (index, (from, to, pen)) in stretches.iter().enumerate() {
        let preferred_oid = (Some(index) == own).then_some(graphic_oid);
        let points = &mapped_pts[*from..=*to];
        if let [start_mm, end_mm] = *points {
            inc.lines.push(AddedLineSpec {
                preferred_oid,
                start_mm,
                end_mm,
                style_index: line_style_id,
                look: pen.cloned(),
            });
        } else {
            inc.polylines.push(AddedPolylineSpec {
                preferred_oid,
                vertices_mm: points.to_vec(),
                style_index: line_style_id,
                look: pen.cloned(),
            });
        }
    }
    own.map_or_else(Vec::new, |index| {
        source[stretches[index].0..=stretches[index].1].to_vec()
    })
}

/// Convert an in-memory `Document` into publish XML plus synchronized `.pid` bytes (`#130`).
#[cfg(not(target_arch = "wasm32"))]
pub fn convert_document_to_dual(
    doc: &Document,
    doc_name: &str,
    opts: &ConvertOptions,
) -> Result<DualConvertBundle, String> {
    convert_recognized(doc, doc_name, opts, None)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn convert_recognized(
    doc: &Document,
    doc_name: &str,
    opts: &ConvertOptions,
    recognized: Option<RecognizedInput>,
) -> Result<DualConvertBundle, String> {
    use crate::io::pid_write::{
        AddedAttributeSpec, AddedSymbolSpec, PidWriteIncrements, SeedOidPool,
    };
    use pid_parse::{PidWriter, WritePlan};

    if !opts.wants_dual_pid() {
        let (publish, report) = publish_recognized(doc, doc_name, opts, recognized)?;
        return Ok(DualConvertBundle {
            publish,
            pid_bytes: None,
            report,
            sources: Vec::new(),
            loose: LooseCensus::default(),
        });
    }

    if doc.model_space_entities().take(8193).count() > 8192 {
        let plan = super::sheet_split::analyze(doc);
        if plan.sheets.len() > 1 {
            return Err(format!(
                "检测到 {} 个图框。为防止编号耗尽和跨幅误连，请先自动分幅，再逐张导出。",
                plan.sheets.len()
            ));
        }
    }
    let (mut seed_pkg, inferred_tpl) = load_configured_seed(doc, opts)?;
    // 图框和标题栏用谁的、页面多大：原图自己画了图框的，模板自带的图框这就从种子包里拿掉
    let paper = SourcePaper::of(doc);
    let border = SheetBorder::settle(doc, &paper, &mut seed_pkg);
    let page_mm = border.page_mm;
    let pool = SeedOidPool::from_seed(&seed_pkg);
    // 新图形的编号排在图纸的编号段里已用编号的后面，和 SPPID 自己存的图一样；属性行另有自己的段
    let min_next_oid = pool.next_graphic_oid();

    let mut state = build_core_conversion(
        doc,
        doc_name,
        opts,
        Some((min_next_oid, pool.used_oids())),
        recognized,
    )?;

    let layout = SheetLayout::new(&paper, page_mm);
    let sym_dir = opts
        .sym_library_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let mut barrel = None;
    let mut placed_faces = Vec::new();
    let mut placer = SymbolPlacer::new(sym_dir.as_deref());
    let (line_style_id, text_style_id) = pick_seed_style_ids(&seed_pkg);
    let rep_uid_map = compute_representation_uid_map(&state.dwg);
    // 位号和线号照原图的字写
    let lettering = Lettering::of(doc);
    let mut labels = LabelWriter::new(&lettering, &layout, page_mm, text_style_id);

    let item_by_goid: BTreeMap<u32, &ExportItem> = state
        .dwg
        .items
        .iter()
        .flat_map(|it| it.graphic_oids.iter().copied().map(move |oid| (oid, it)))
        .collect();

    let mut inc = PidWriteIncrements {
        doc_uid: Some(state.report.doc_uid.clone()),
        plant_name: Some(opts.plant.clone()),
        template_name: inferred_tpl,
        paper_mm: border.paper_mm(),
        ..Default::default()
    };

    for ps in &state.placed_symbols {
        let sym = &state.rec.symbols[ps.sym_idx];
        let rel_sym = sym
            .symbol_path
            .clone()
            .unwrap_or_else(|| format!("Symbols\\{}.sym", sym.source_block));
        let mut pose = placer.pose(
            doc,
            &layout,
            &rel_sym,
            sym.bbox,
            sym.entity_handle.map(document::Handle::new),
        );
        if opts.reviewed_new_receiver.is_some() && ps.sym_idx + 1 == state.rec.symbols.len() {
            barrel = Some(super::recognize::reviewed_receiver::placement::fit(
                doc,
                sym,
                sym_dir.as_deref().ok_or("审定收球筒必须使用原生符号库。")?,
                &layout,
                &mut pose,
            )?);
        } else if ps.sym_idx >= state.ordinary_symbols {
            let port = *sym.ports.first().ok_or("缺少管口外端。")?;
            super::recognize::reviewed_receiver::placement::fit_nozzle(
                sym_dir.as_deref().ok_or("管口必须使用原生符号库。")?,
                sym.bbox,
                port,
                &layout,
                &mut pose,
            )?;
            let (a, b, c, d) = sym.bbox;
            let (l, low) = layout.map((a, b));
            let (r, high) = layout.map((c, d));
            placed_faces.push(((l, low, r, high), layout.map(port).1, pose.insertion_mm));
        }
        inc.symbols.push(AddedSymbolSpec {
            preferred_oid: Some(ps.graphic_oid),
            symbol_rel_path: rel_sym,
            insertion_mm: pose.insertion_mm,
            rotation_rad: pose.rotation_rad,
            mirrored: pose.mirrored,
            scale: pose.scale,
            style_ref: line_style_id,
        });

        // 位号的字：配给它的，和画它的实体里的（圆圈仪表圈里的字）
        let lettered: Vec<u64> = sym
            .tag_handles
            .iter()
            .chain(&sym.member_handles)
            .copied()
            .collect();
        labels.owned_symbol_label(
            ps.graphic_oid,
            &lettered,
            sym.tag.as_deref().or(sym.to_from_text.as_deref()),
            sym.at,
        );

        if let Some(item) = item_by_goid.get(&ps.graphic_oid) {
            let rep_uid = rep_uid_map
                .get(&(item.uid.clone(), ps.graphic_oid))
                .cloned()
                .ok_or_else(|| format!("missing representation UID for {}", item.uid))?;
            inc.attributes.push(AddedAttributeSpec {
                described_graphic_oid: ps.graphic_oid,
                model_uid: item.uid.clone(),
                representation_uid: rep_uid,
                sppid_class: item.class.clone(),
                drawing_no: doc_name.to_string(),
                item_tag: item.name.clone(),
            });
        }
    }

    // 已经写成符号的实体、各条管线：没识别的图形照原样带进去时要避开它们，管线的样子也从这里定
    let used: BTreeSet<u64> = state
        .placed_symbols
        .iter()
        .flat_map(|ps| {
            let sym = &state.rec.symbols[ps.sym_idx];
            sym.member_handles.iter().copied().chain(sym.entity_handle)
        })
        .collect();
    let run_lines: Vec<Stroke> = state
        .placed_runs
        .iter()
        .map(|pr| pr.points.clone())
        .collect();
    let run_entities: Vec<Vec<Option<u64>>> = state
        .placed_runs
        .iter()
        .map(|pr| pr.entities.clone())
        .collect();
    let mm_per_unit = layout.mm_per_unit();
    let loose_strokes = LooseStrokes::new(doc, &paper, &border.frame, &used, &run_lines)
        .made_from(&run_entities)
        .scaled(mm_per_unit);

    // 管线一段一段照画它的那条原图线的粗细、虚实画；原图上没有线顺着它的还是 Normal。认管线时把样子不同的
    // 几条线接成了一条的，分几截写：最长的那一截是这条管线自己的图形（用它的编号），其余几截是普通的线。
    // `run_drawn` 记各条管线自己的图形是原图上的哪几个点
    let mut run_drawn: Vec<Stroke> = Vec::new();
    for (pr, looks) in state.placed_runs.iter().zip(loose_strokes.run_looks()) {
        run_drawn.push(draw_run(
            &mut inc,
            &layout,
            line_style_id,
            pr.graphic_oid,
            &pr.points,
            &looks,
        ));

        if let Some(item) = item_by_goid.get(&pr.graphic_oid) {
            let rep_uid = rep_uid_map
                .get(&(item.uid.clone(), pr.graphic_oid))
                .cloned()
                .ok_or_else(|| format!("missing representation UID for {}", item.uid))?;
            inc.attributes.push(AddedAttributeSpec {
                described_graphic_oid: pr.graphic_oid,
                model_uid: item.uid.clone(),
                representation_uid: rep_uid,
                sppid_class: item.class.clone(),
                drawing_no: doc_name.to_string(),
                item_tag: item.name.clone(),
            });
        }
    }

    for lb in &state.rec.pipe_labels {
        labels.line_label(&lb.raw_text, lb.at);
    }

    // 没识别的图形（罐体轮廓、说明、引线）照原样带进去；图框和标题栏用原图的就一起带，用模板的就不带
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
    let first_loose_line = inc.lines.len();
    let loose = carry_loose(
        &loose_strokes,
        &Frame::of_template(&seed_pkg, page_mm),
        &layout,
        &mut labels,
        &mut inc,
        line_style_id,
        oid_room(min_next_oid, named),
    );
    check_loose_capacity(loose.no_room)?;

    if let Some(barrel) = barrel {
        barrel.align(&mut inc.lines[first_loose_line..], &placed_faces);
    } else if opts.reviewed_new_receiver.is_some() {
        return Err("审定收球筒未写入。".into());
    }

    let labels = labels.finish();
    inc.texts
        .extend(labels.iter().map(|label| label.spec.clone()));

    crate::io::pid_write::index::apply_with_labels(
        &mut seed_pkg,
        &inc,
        sym_dir.as_deref(),
        &labels.iter().map(|l| l.owner).collect::<Vec<_>>(),
    )?;

    let pid_bytes = PidWriter::write_to_bytes(&seed_pkg, &WritePlan::default())
        .map_err(|e| format!("write .pid bytes for {doc_name}: {e}"))?;

    let eff_map = resolve_effective_class_map(opts)?;
    state.report.valve_reviews = state.valve_inputs.reviews(&state.dwg.items, &eff_map);
    let (mut publish, var_res) = export_drawing_bundle_with_map(&state.dwg, &eff_map)?;
    state.report.variant_resolution = var_res;

    let ver = verify_dual_bundle(
        &state.report.doc_uid,
        &publish.data_xml,
        &pid_bytes,
        None,
        doc_name,
    )?;
    state.report.pid_verification = Some(ver);
    publish.coverage_json = serde_json::to_string_pretty(&state.report)
        .map_err(|e| format!("serialize coverage report: {e}"))?;

    let sources = dual_sources(&state, &labels, &run_drawn);
    Ok(DualConvertBundle {
        publish,
        pid_bytes: Some(pid_bytes),
        report: state.report,
        sources,
        loose,
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn check_loose_capacity(no_room: usize) -> Result<(), String> {
    if no_room > 0 {
        return Err(format!(
            "图纸编号余量不足，仍有 {no_room} 条散线或标注未写入。请按已核图幅拆分后重新导出。"
        ));
    }
    Ok(())
}

/// 一条管线按笔分成几截：相邻两段的笔（线宽、虚实、颜色）一样的在同一截里。`pens` 一段一个，返回各截
/// 从第几个点到第几个点、用什么笔。没有样子的段（跨过断口补的，原图上那里没有线）跟前一段，开头的跟后一段。
#[cfg(not(target_arch = "wasm32"))]
fn stretches_by_pen(pens: &[Option<LineLook>]) -> Vec<(usize, usize, Option<&LineLook>)> {
    let mut filled: Vec<Option<&LineLook>> = pens.iter().map(Option::as_ref).collect();
    for k in 1..filled.len() {
        if filled[k].is_none() {
            filled[k] = filled[k - 1];
        }
    }
    for k in (1..filled.len()).rev() {
        if filled[k - 1].is_none() {
            filled[k - 1] = filled[k];
        }
    }
    let same = |a: Option<&LineLook>, b: Option<&LineLook>| match (a, b) {
        (Some(a), Some(b)) => a.same_pen(b),
        (None, None) => true,
        _ => false,
    };
    let mut stretches = Vec::new();
    let mut from = 0;
    for k in 1..=filled.len() {
        if k == filled.len() || !same(filled[k], filled[from]) {
            stretches.push((from, k, filled[from]));
            from = k;
        }
    }
    stretches
}

/// 直接导出时写进 `.pid` 的图形，各自在原图里的出处。`run_drawn` 是各条管线自己的图形在原图上的那几个点：
/// 样子不同的几段分开写的管线，只有最长的那一截用管线的编号。
#[cfg(not(target_arch = "wasm32"))]
fn dual_sources(
    state: &CoreConversionState,
    labels: &[PlacedLabel],
    run_drawn: &[Stroke],
) -> Vec<super::layout_audit::SourceGraphic> {
    use super::layout_audit::SourceGraphic;

    let mut sources = Vec::new();
    for ps in &state.placed_symbols {
        let sym = &state.rec.symbols[ps.sym_idx];
        sources.push(SourceGraphic::Symbol {
            oid: ps.graphic_oid,
            bbox: sym.bbox,
            at: sym.at,
            entity: sym.entity_handle,
            members: sym.member_handles.clone(),
        });
    }
    for (pr, drawn) in state.placed_runs.iter().zip(run_drawn) {
        sources.push(SourceGraphic::Run {
            oid: pr.graphic_oid,
            points: drawn.clone(),
        });
    }
    sources.extend(labels.iter().map(SourceGraphic::from));
    sources
}

#[cfg(not(target_arch = "wasm32"))]
type XmlRepLink = (String, u32, String, String);

#[cfg(all(test, not(target_arch = "wasm32")))]
fn parse_xml_rep_links(data_xml: &[u8]) -> Result<Vec<XmlRepLink>, String> {
    parse_document_links(data_xml, None)
}

#[cfg(not(target_arch = "wasm32"))]
fn parse_document_links(
    data_xml: &[u8],
    expected_doc: Option<&str>,
) -> Result<Vec<XmlRepLink>, String> {
    let text = std::str::from_utf8(
        data_xml
            .strip_prefix(&[0xEF, 0xBB, 0xBF])
            .unwrap_or(data_xml),
    )
    .map_err(|e| format!("invalid UTF-8 in _Data.xml: {e}"))?;
    let xml = roxmltree::Document::parse(text).map_err(|e| format!("invalid _Data.xml: {e}"))?;
    if let Some(uid) = expected_doc {
        if uid.trim().is_empty() || xml.root_element().attribute("DocUID") != Some(uid) {
            return Err("_Data.xml DocUID missing or different from the drawing".into());
        }
    }
    let mut object_uids = BTreeSet::new();
    let mut targets = BTreeMap::new();
    let mut owners = BTreeSet::new();
    let mut representations = BTreeMap::new();
    let mut models = BTreeMap::new();
    let mut graphics = BTreeSet::new();
    for record in xml.root_element().children().filter(|n| n.is_element()) {
        let kind = record.tag_name().name();
        for obj in record
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "IObject")
        {
            let id = obj
                .attribute("UID")
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| format!("missing {kind} UID"))?;
            if !object_uids.insert(id) {
                return Err(format!("duplicate {kind} UID: {id}"));
            }
            if !matches!(kind, "Rel" | "PIDRepresentation" | "PIDDrawing") {
                targets.insert(id, obj.attribute("Name").unwrap_or_default());
            }
        }
        match kind {
            "PIDRepresentation" => {
                let mut uid = None;
                let mut oid = None;
                for field in record.children().filter(|n| n.is_element()) {
                    let (slot, key) = match field.tag_name().name() {
                        "IObject" => (&mut uid, "UID"),
                        "IDrawingRepresentation" => (&mut oid, "GraphicOID"),
                        _ => continue,
                    };
                    let value = field
                        .attribute(key)
                        .filter(|s| !s.trim().is_empty())
                        .ok_or_else(|| format!("missing PIDRepresentation {key}"))?;
                    if slot.replace(value).is_some() {
                        return Err(format!("duplicate PIDRepresentation {key}"));
                    }
                }
                let uid = uid.ok_or("missing representation UID")?;
                let oid = oid
                    .ok_or("missing GraphicOID")?
                    .parse::<u32>()
                    .map_err(|_| format!("invalid GraphicOID for {uid}"))?;
                if !graphics.insert(oid) || representations.insert(uid, oid).is_some() {
                    return Err(format!(
                        "duplicate PIDRepresentation UID or GraphicOID: {uid}/{oid}"
                    ));
                }
            }
            "Rel" => {
                for rel in record.children().filter(|n| n.has_tag_name("IRel")) {
                    match rel.attribute("DefUID") {
                        Some("DwgRepresentationComposition") if expected_doc.is_some() => {
                            let rep = rel
                                .attribute("UID2")
                                .ok_or("missing representation owner target")?;
                            if rel.attribute("UID1") != expected_doc || !owners.insert(rep) {
                                return Err(format!("invalid or duplicate owner for {rep}"));
                            }
                            continue;
                        }
                        Some("DrawingItems") => {}
                        _ => continue,
                    }
                    let rep = rel
                        .attribute("UID1")
                        .filter(|v| !v.trim().is_empty())
                        .ok_or("missing DrawingItems UID1")?;
                    let model = rel
                        .attribute("UID2")
                        .filter(|v| !v.trim().is_empty())
                        .ok_or("missing DrawingItems UID2")?;
                    if models.insert(rep, model).is_some() {
                        return Err(format!("duplicate DrawingItems for {rep}"));
                    }
                }
            }
            _ => {}
        }
    }
    let mut links = Vec::with_capacity(representations.len());
    for (uid, oid) in representations {
        let model = models
            .remove(uid)
            .ok_or_else(|| format!("missing DrawingItems for {uid}"))?;
        if expected_doc.is_some() && !owners.remove(uid) {
            return Err(format!("GraphicOID {oid}: missing drawing owner"));
        }
        let Some(name) = targets.get(model) else {
            return Err(format!(
                "GraphicOID {oid}: DrawingItems {uid} references missing model {model}"
            ));
        };
        links.push((uid.to_owned(), oid, model.to_owned(), (*name).to_owned()));
    }
    if !owners.is_empty() {
        return Err("drawing owner references unknown representation".into());
    }
    if let Some(uid) = models.keys().next() {
        return Err(format!("DrawingItems without representation: {uid}"));
    }
    Ok(links)
}

#[cfg(not(target_arch = "wasm32"))]
fn missing_xml_bindings(
    links: &[XmlRepLink],
    attributes: &BTreeMap<u32, (String, String)>,
) -> Vec<String> {
    let xml_oids: BTreeSet<_> = links.iter().map(|(_, oid, _, _)| *oid).collect();
    let mut missing = Vec::new();
    for (oid, (model, drawing)) in attributes {
        if model.trim().is_empty() != drawing.trim().is_empty() {
            let field = if model.trim().is_empty() {
                "ModelID"
            } else {
                "DrawingID"
            };
            missing.push(format!("GraphicOID {oid}: .pid binding missing {field}"));
        } else if !model.is_empty() && !xml_oids.contains(oid) {
            missing.push(format!("GraphicOID {oid}: .pid binding missing in XML"));
        }
    }
    missing
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn binding_records_are_structural_and_unique() {
    let rep = r#"<PIDRepresentation><IObject UID="r1"/><IDrawingRepresentation GraphicOID="1"/></PIDRepresentation>"#;
    let rel = r#"<Rel><IRel UID1="r1" UID2="m1" DefUID="DrawingItems"/></Rel>"#;
    let check =
        |body: &str| parse_xml_rep_links(format!("<Container>{body}</Container>").as_bytes());
    let model = r#"<PIDValve><IObject UID="m1"/></PIDValve>"#;
    let one = format!("{rep}{rel}{model}");
    let two = format!(
        "{}{}",
        one.replace("><", ">\n<"),
        one.replace("r1", "r2")
            .replace("m1", "m2")
            .replace("GraphicOID=\"1\"", "GraphicOID=\"2\"")
    );
    let parsed = check(&two).unwrap();
    assert_eq!(parsed.len(), 2);
    let attrs = BTreeMap::from([
        (1, ("m1".to_owned(), "r1".to_owned())),
        (2, ("m2".to_owned(), "r2".to_owned())),
        (3, (String::new(), String::new())),
    ]);
    assert!(missing_xml_bindings(&parsed, &attrs).is_empty());
    assert_eq!(missing_xml_bindings(&parsed[..1], &attrs).len(), 1);
    assert_eq!(parsed, check(&two.replace('\n', "")).unwrap());
    for bad in [
        format!("{one}{rep}"),
        format!("{one}{rel}"),
        format!("{one}{}", rep.replace("r1", "r2")),
        two.replace("r2", "r1"),
        two.replace("GraphicOID=\"2\"", ""),
        two.replace("GraphicOID=\"2\"", "GraphicOID=\"1\""),
        format!("{one}{}", rel.replace("r1", "r3")),
        format!("{one}{}", rep.replace('1', "2")),
    ] {
        assert!(check(&bad).is_err(), "{bad}");
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn issue283_binding_targets_must_exist_and_may_be_shared() {
    let model = r#"<PIDValve><IObject UID="m"/></PIDValve>"#;
    let first = r#"<PIDRepresentation><IObject UID="a"/><IDrawingRepresentation GraphicOID="1"/></PIDRepresentation><Rel><IRel DefUID="DrawingItems" UID1="a" UID2="m"/></Rel>"#;
    let second = first.replace("\"a\"", "\"b\"").replace("\"1\"", "\"2\"");
    let check =
        |body: &str| parse_xml_rep_links(format!("<Container>{body}</Container>").as_bytes());
    let valid = format!("{first}{second}{model}");
    let links = check(&valid).unwrap();
    assert_eq!(links.len(), 2);
    assert_eq!(links, check(&valid.replace("><", ">\r\n  <")).unwrap());
    for invalid in [
        first.to_owned(),
        format!("{first}{model}{model}"),
        format!("{first}{}", model.replace("\"m\"", "\"a\"")),
        format!(
            "{first}{}",
            first.replace("GraphicOID=\"1\"", "GraphicOID=\"2\"")
        ),
        format!("{}{}", first.replace("UID2=\"m\"", "UID2=\"a\""), model),
    ] {
        assert!(check(&invalid).is_err(), "accepted {invalid}");
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn issue283_reverse_check_keeps_incomplete_bindings_in_scope() {
    let attrs = BTreeMap::from([
        (1, ("m".to_owned(), String::new())),
        (2, (String::new(), "r".to_owned())),
        (3, (String::new(), String::new())),
        (4, ("n".to_owned(), "s".to_owned())),
    ]);
    let errors = missing_xml_bindings(&[], &attrs);
    assert_eq!(errors.len(), 3, "{errors:?}");
    for id in [1, 2, 4] {
        assert!(errors
            .iter()
            .any(|e| e.contains(&format!("GraphicOID {id}"))));
    }
}

/// Verify cross-file `UID`/`GraphicOID` 100% alignment, `a`-level re-read/index
/// consistency, and optional `b`-level CAD load + `pid-plot` PDF rendering (`#130`).
#[cfg(not(target_arch = "wasm32"))]
pub fn verify_dual_bundle(
    doc_uid: &str,
    data_xml: &[u8],
    pid_bytes: &[u8],
    plot_work_dir: Option<&Path>,
    stem: &str,
) -> Result<DualVerifyReport, String> {
    use crate::io::pid_write::{load_seed_from_bytes, verify_package_index_consistency};
    use pid_parse::parsers::attribute_rows::decode_attribute_row;
    use pid_parse::parsers::sheet_records::{
        decode_dependency_objects, decode_iglines, decode_iglinestrings, decode_igpoints,
        decode_igsymbols, decode_igtextboxes, parse_live_psm_header, SheetChain,
    };
    use pid_parse::{build_normalized_geometry, SummaryPropertyValue};

    let rep_links = parse_document_links(data_xml, Some(doc_uid))?;
    let reparsed = load_seed_from_bytes(pid_bytes)?;

    let parsed_id = reparsed
        .parsed
        .summary
        .as_ref()
        .and_then(|s| s.user_properties.get("_SPID"))
        .and_then(|v| match v {
            SummaryPropertyValue::Lpstr(t) | SummaryPropertyValue::Lpwstr(t) => Some(t.as_str()),
            _ => None,
        });
    let native_id = reparsed
        .get_stream("/\x05DocumentSummaryInformation")
        .and_then(|s| super::native_identity::unicode_spid(&s.data));
    let spid_matches_doc_uid = parsed_id.or(native_id.as_deref()) == Some(doc_uid)
        && native_id.as_deref().is_none_or(|uid| uid == doc_uid);

    let mut sheet_goids: BTreeSet<u32> = BTreeSet::new();
    for (path, raw) in &reparsed.streams {
        let trimmed = path.trim_start_matches('/');
        if trimmed.contains('/') || !trimmed.starts_with("Sheet") {
            continue;
        }
        for r in decode_igpoints(&raw.data) {
            sheet_goids.insert(r.oid);
        }
        for r in decode_dependency_objects(&raw.data) {
            sheet_goids.insert(r.oid);
        }
        for r in decode_iglines(&raw.data) {
            sheet_goids.insert(r.oid);
        }
        for r in decode_iglinestrings(&raw.data) {
            sheet_goids.insert(r.oid);
        }
        for r in decode_igsymbols(&raw.data) {
            sheet_goids.insert(r.oid);
        }
        for r in decode_igtextboxes(&raw.data) {
            sheet_goids.insert(r.oid);
        }
    }

    let mut tags = BTreeMap::new();
    let mut attr_by_oid: BTreeMap<u32, (String, String)> = BTreeMap::new();
    // Native drawings can cluster attributes in several root record chains.
    // Nested JSite symbol definitions use a different OID space.
    for (path, uda) in &reparsed.streams {
        let name = path.trim_start_matches('/');
        if name.contains('/')
            || !(name == "Unclustered Dynamic Attributes"
                || name.starts_with("PSMcluster")
                || name.starts_with("Sheet"))
        {
            continue;
        }
        for start in SheetChain::walk(&uda.data).starts {
            let Some(hdr) = parse_live_psm_header(&uda.data, start) else {
                continue;
            };
            if hdr.type_code != 0x0089 {
                continue;
            }
            let Some(payload) = uda
                .data
                .get(hdr.body_start..hdr.body_start + hdr.bytes_to_follow as usize)
            else {
                continue;
            };
            if let Some(row) = decode_attribute_row(payload) {
                if row.class != "P&IDAttributes" {
                    continue;
                }
                // Relationship, drawing and label rows also carry IDs. Only
                // Symbol and Connector rows describe published graphics.
                let kind = row.text("DrawingItemType").unwrap_or_default();
                let model_id = row.text("ModelID").unwrap_or_default().to_string();
                let drawing_id = row.text("DrawingID").unwrap_or_default().to_string();
                if !matches!(kind, "Symbol" | "Connector") {
                    if kind.is_empty() && !drawing_id.is_empty() && !model_id.is_empty() {
                        return Err(format!(
                            "GraphicOID {}: missing DrawingItemType",
                            row.described
                        ));
                    }
                    continue;
                }
                for key in ["ModelID", "DrawingID", "DrawingItemType", "ItemTag"] {
                    if row.fields.iter().filter(|f| f.name == key).count() > 1 {
                        return Err(format!("GraphicOID {}: duplicate {key}", row.described));
                    }
                }
                if model_id.trim().is_empty() && drawing_id.trim().is_empty() {
                    return Err(format!(
                        "GraphicOID {}: missing ModelID and DrawingID",
                        row.described
                    ));
                }
                tags.insert(
                    row.described,
                    row.text("ItemTag").unwrap_or_default().to_owned(),
                );
                if attr_by_oid
                    .insert(row.described, (model_id, drawing_id))
                    .is_some()
                {
                    return Err(format!(
                        "duplicate .pid binding for GraphicOID {}",
                        row.described
                    ));
                }
            }
        }
    }

    let mut matched_graphic_oids = 0usize;
    let mut matched_model_uids = 0usize;
    let mut matched_representation_uids = 0usize;
    let mut missing_graphic_oids_in_pid = Vec::new();
    let mut missing_model_uids_in_pid = Vec::new();
    let mut mismatched_links = Vec::new();

    mismatched_links.extend(missing_xml_bindings(&rep_links, &attr_by_oid));

    for (rep_uid, goid, model_uid, name) in &rep_links {
        let on_sheet = sheet_goids.contains(goid);
        let attr_entry = attr_by_oid.get(goid);
        if on_sheet && attr_entry.is_some() {
            matched_graphic_oids += 1;
        } else {
            missing_graphic_oids_in_pid.push(*goid);
        }

        if let Some((pid_model_uid, pid_rep_uid)) = attr_entry {
            if tags.get(goid) != Some(name) {
                mismatched_links.push(format!(
                    "GraphicOID {goid}: PID ItemTag differs from XML model Name"
                ));
            }
            if pid_model_uid == model_uid {
                matched_model_uids += 1;
            } else {
                missing_model_uids_in_pid.push(model_uid.clone());
                mismatched_links.push(format!(
                    "GraphicOID {goid}: XML ModelID={model_uid} != .pid ModelID={pid_model_uid}"
                ));
            }
            if pid_rep_uid == rep_uid {
                matched_representation_uids += 1;
            } else {
                mismatched_links.push(format!(
                    "GraphicOID {goid}: XML RepUID={rep_uid} != .pid DrawingID={pid_rep_uid}"
                ));
            }
        } else {
            missing_model_uids_in_pid.push(model_uid.clone());
        }
    }

    let idx_chk = verify_package_index_consistency(&reparsed)?;
    let norm_geom = build_normalized_geometry(&reparsed.parsed);

    let mut b_level_cad_entities = None;
    let mut b_level_pdf_bytes = None;
    let mut b_level_pdf_primitives = None;
    let mut b_level_pdf_on_page = None;

    if let Some(work_dir) = plot_work_dir {
        std::fs::create_dir_all(work_dir)
            .map_err(|e| format!("create plot dir {}: {e}", work_dir.display()))?;
        let pid_path = work_dir.join(format!("{stem}.pid"));
        if pid_path.try_exists().map_err(|e| e.to_string())? {
            if std::fs::read(&pid_path).map_err(|e| e.to_string())? != pid_bytes {
                return Err(format!("{stem}: staged .pid differs from verified bytes"));
            }
        } else {
            use std::io::Write;
            std::fs::File::create_new(&pid_path)
                .and_then(|mut f| f.write_all(pid_bytes))
                .map_err(|e| format!("write {}: {e}", pid_path.display()))?;
        }

        let cad_doc = crate::io::load_file(&pid_path)
            .map_err(|e| format!("b-level CAD load failed for {}: {e}", pid_path.display()))?;
        b_level_cad_entities = Some(cad_doc.model_space_entities().count());

        let pdf_path = work_dir.join(format!("{stem}.pidplot.pdf"));
        super::delivery::require_unused(&pdf_path)?;
        let receipt = crate::io::pid_pdf::plot_pdf(&pid_path, &pdf_path)?;
        let pdf_raw = std::fs::read(&pdf_path)
            .map_err(|e| format!("read plotted PDF {}: {e}", pdf_path.display()))?;
        if !pdf_raw.starts_with(b"%PDF-") {
            return Err(format!(
                "plotted PDF {} missing %PDF- header",
                pdf_path.display()
            ));
        }
        b_level_pdf_bytes = Some(receipt.bytes);
        b_level_pdf_primitives = Some(receipt.primitives);
        b_level_pdf_on_page = Some(receipt.ledger.on_page);
    }

    let sppid_native_c1_status = if std::env::var_os("OCS_PID_SPPID_RUNNER")
        .is_some_and(|runner| !runner.as_os_str().to_string_lossy().trim().is_empty())
    {
        "runner_configured".to_string()
    } else {
        "unverified_no_sppid_runner".to_string()
    };

    Ok(DualVerifyReport {
        xml_rep_count: rep_links.len(),
        matched_graphic_oids,
        matched_model_uids,
        matched_representation_uids,
        missing_graphic_oids_in_pid,
        missing_model_uids_in_pid,
        mismatched_links,
        spid_matches_doc_uid,
        a_level_index_consistent: idx_chk.is_consistent(),
        a_level_normalized_entities: norm_geom.entities.len(),
        b_level_cad_entities,
        b_level_pdf_bytes,
        b_level_pdf_primitives,
        b_level_pdf_on_page,
        sppid_native_c1_status,
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn collect_input_drawings(input: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if input.is_file() {
        out.push(input.to_path_buf());
        return Ok(());
    }
    let rd = std::fs::read_dir(input).map_err(|e| format!("read dir {}: {e}", input.display()))?;
    let mut entries: Vec<PathBuf> = rd
        .map(|entry| entry.map(|e| e.path()))
        .collect::<std::io::Result<_>>()
        .map_err(|e| format!("read dir {}: {e}", input.display()))?;
    entries.sort();
    for p in entries {
        if p.is_dir() {
            collect_input_drawings(&p, out)?;
        } else if p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dxf") || ext.eq_ignore_ascii_case("dwg"))
            && p.metadata().map(|m| m.len() > 0).unwrap_or(false)
        {
            out.push(p);
        }
    }
    Ok(())
}

/// Convert a single `.dxf`/`.dwg` file or all non-empty `.dxf`/`.dwg` files in a
/// directory, writing `<stem>_Data.xml`, `<stem>_Meta.xml`, `<stem>_Coverage.json`,
/// and (when a seed `.pid` is configured) `<stem>.pid` + optional `<stem>.pidplot.pdf`.
#[cfg(not(target_arch = "wasm32"))]
pub fn convert_path_to_dir(
    input: &Path,
    out_dir: &Path,
    opts: &ConvertOptions,
) -> Result<BatchConvertSummary, String> {
    if !input.exists() {
        return Err(format!("input path does not exist: {}", input.display()));
    }
    if opts.reviewed_new_receiver.is_some() && !input.is_file() {
        return Err("审定收球筒只适用于单张原始图纸。".into());
    }
    let mut files = Vec::new();
    collect_input_drawings(input, &mut files)?;
    super::delivery::check_targets(&files, out_dir, true, opts)?;
    if opts.verify_plot_pdf && !opts.wants_dual_pid() {
        return Err("出图校验需要指定 .pid 种子模板。".to_string());
    }
    let mut summary = BatchConvertSummary::default();
    for f in files {
        let stem = super::delivery::sheet_stem(&f)?;
        let checks = summary.checks_by_sheet.entry(stem.to_owned()).or_default();
        let result =
            super::delivery::load_version_checked(&f, None, || Ok(())).and_then(|(doc, sha256)| {
                super::delivery::export_checked_document(
                    &doc,
                    stem,
                    out_dir,
                    opts,
                    false,
                    true,
                    false,
                    checks,
                    Some(super::delivery::SourceGuard {
                        path: &f,
                        sha256: &sha256,
                    }),
                )
            });
        summary.strict_pairs_checked += usize::from(checks.strict_vendor != CheckOutcome::NotRun);
        summary.plots_checked += usize::from(checks.plot != CheckOutcome::NotRun);
        match result {
            Ok(receipt) => {
                summary.files_converted += 1;
                summary.pid_files_written += usize::from(receipt.pid_written);
                summary.pdf_files_plotted += usize::from(receipt.pdf_written);
                for (path, digest) in receipt.files.iter().zip(receipt.sha256) {
                    let name = path.file_name().expect("published output file");
                    summary
                        .files_sha256
                        .insert(name.to_string_lossy().into_owned(), digest);
                }
                summary.total_items_written += receipt.report.total_items_written;
                summary.total_relations_written += receipt.report.total_relations_written;
                summary
                    .variant_resolution
                    .merge(&receipt.report.variant_resolution);
                summary.sheets.push(receipt.report);
            }
            Err(err) => {
                summary.files_failed += 1;
                summary.errors.push(format!("{stem}: {err}"));
            }
        }
    }
    summary.cross_sheet_opc_pairing = pair_cross_sheet_connectors(&summary.sheets);
    Ok(summary)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) mod receipt;
#[cfg(not(target_arch = "wasm32"))]
pub use receipt::{verify_batch_dir_strict, verify_published_xml_pair};

#[cfg(not(target_arch = "wasm32"))]
fn write_and_verify_dual_bundle(
    dual: DualConvertBundle,
    stem: &str,
    out_dir: &Path,
    opts: &ConvertOptions,
    verify_strict: bool,
) -> Result<ConvertSheetReport, String> {
    // These older command and package callers also request a PDF when
    // verifying a dual bundle. S05 selects verification and output separately.
    let mut options = opts.clone();
    options.verify_plot_pdf |= verify_strict && dual.pid_bytes.is_some();
    super::delivery::publish_sheet(
        dual,
        stem,
        out_dir,
        &options,
        true,
        verify_strict,
        &mut SheetChecks::default(),
    )
    .map(|r| r.report)
}

/// Export an in-memory CAD `Document` directly to `out_dir` (`<stem>_Data.xml`,
/// `<stem>_Meta.xml`, `<stem>_Coverage.json`, and optional `<stem>.pid` + `<stem>.pidplot.pdf`),
/// with optional `StrictVendor` + `a/b`-level verification (`L4-6` / `#141`).
#[cfg(not(target_arch = "wasm32"))]
pub fn export_document_to_dir(
    doc: &Document,
    stem: &str,
    out_dir: &Path,
    opts: &ConvertOptions,
    verify_strict: bool,
) -> Result<ConvertSheetReport, String> {
    let dual = convert_document_to_dual(doc, stem, opts)?;
    write_and_verify_dual_bundle(dual, stem, out_dir, opts, verify_strict)
}

/// Export an authored/promoted `Document` (`PID_AUTHOR` + `TopologyTable`) directly to
/// `out_dir` (XML-only or dual `.pid` + PDF), preserving human edits and newly placed
/// `PIDINSERT` symbols (`L2-7` / `L4-6` / `L6-2` / `#142`).
#[cfg(not(target_arch = "wasm32"))]
pub fn export_author_document_to_dir(
    doc: &Document,
    stem: &str,
    out_dir: &Path,
    opts: &ConvertOptions,
    verify_strict: bool,
) -> Result<ConvertSheetReport, String> {
    let dual = super::promote::save_author_document_to_dual(doc, stem, opts)?;
    write_and_verify_dual_bundle(dual, stem, out_dir, opts, verify_strict)
}

/// Load a CAD drawing (`.dxf` or `.dwg`) and save it as a standard binary `.dwg` (`AC1032`) (`#140`).
#[cfg(not(target_arch = "wasm32"))]
pub fn save_cad_file_as_binary_dwg(input: &Path, dwg_out: &Path) -> Result<(), String> {
    let doc =
        crate::io::load_file(input).map_err(|e| format!("load {} failed: {e}", input.display()))?;
    if let Some(parent) = dwg_out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("create dir {}: {e}", parent.display()))?;
        }
    }
    crate::io::save_as_version(&doc, dwg_out, document::DxfVersion::AC1032)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "valve_properties/roundtrip.rs"]
mod valve_roundtrip;

#[cfg(test)]
mod inline_tests;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::io::pid_publish_check::{
        check_publish_xml_bytes, default_publish_spec, CheckOptions, PublishXmlKind,
    };
    use document::entities::{Block, BlockEnd, Insert, Line, Point, Text};
    use document::tables::BlockRecord;
    use document::types::Vector3;
    use document::{EntityType, Handle};

    #[test]
    fn straight_labels_preserve_tees_and_stop_at_ambiguous_pieces() {
        let segment = |x: f64, h| ChainedRun {
            points: vec![(x, 10.), (x + 2., 10.)],
            entities: vec![Some(h)],
            layer: "PIPE".into(),
        };
        let runs = [
            segment(0., 1),
            segment(2., 1),
            segment(4., 1),
            segment(6., 1),
            segment(8., 2),
        ];
        let mut labels = vec![Some("a".into()), None, None, None, None];
        retain_straight_labels(&runs, &mut labels, 1.);
        assert_eq!(labels[3].as_deref(), Some("a"));
        assert_eq!(labels[4], None);
        let mut conflict = vec![Some("a".into()), None, Some("b".into()), None, None];
        retain_straight_labels(&runs, &mut conflict, 1.);
        assert!(conflict[1].is_none() && conflict[3].is_none());
        let mut gap = vec![Some("a".into()), None];
        retain_straight_labels(&[segment(0., 1), segment(4., 1)], &mut gap, 1.);
        assert!(gap[1].is_none());
    }

    #[test]
    fn reviewed_receiver_never_falls_back_to_xml_only() {
        let opts = ConvertOptions {
            reviewed_new_receiver: Some("PR-100".into()),
            ..Default::default()
        };
        assert!(convert_document_to_publish(&Document::new(), "d", &opts).is_err());
        let saved = serde_json::to_string(&opts).unwrap();
        assert!(!saved.contains("PR-100"));
    }

    #[test]
    fn coincident_pipe_edges_do_not_create_a_phantom_junction() {
        let segment = |a, b, layer: &str| PipeSegmentHit {
            start: (a, 2.),
            end: (b, 2.),
            layer: layer.to_owned(),
            entity_handle: None,
        };
        let (runs, _, _) = chain_pipe_segments(
            &[
                segment(1., 12., "PIPE"),
                segment(12., 1., "PIPE"),
                segment(12., 25., "PIPE"),
            ],
            &["PIPE".into()],
            &[],
            &[],
            1.,
            1.,
        );
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].points, vec![(1., 2.), (12., 2.), (25., 2.)]);
        let mut parallel = segment(1., 12., "PIPE");
        parallel.start.1 += 0.2;
        parallel.end.1 += 0.2;
        let (distinct, _, _) = chain_pipe_segments(
            &[segment(1., 12., "PIPE"), parallel],
            &["PIPE".into()],
            &[(1., 2.), (12., 2.)],
            &[],
            1.,
            1.,
        );
        assert_eq!(distinct.iter().map(|r| r.entities.len()).sum::<usize>(), 2);
    }

    /// 接成一条的管线记着每一段是原图哪个实体画的；跨过断口补的那一段不是哪个实体画的。
    #[test]
    fn a_chained_run_remembers_the_entity_that_draws_each_segment() {
        let segment = |a: (f64, f64), b: (f64, f64), handle: u64| PipeSegmentHit {
            start: a,
            end: b,
            layer: "PIPE".to_string(),
            entity_handle: Some(handle),
        };
        // 三根线首尾相接，后两根之间留了 3 毫米的断口
        let segments = vec![
            segment((0.0, 0.0), (100.0, 0.0), 11),
            segment((100.0, 0.0), (100.0, 50.0), 12),
            segment((100.0, 53.0), (100.0, 120.0), 13),
        ];
        let (runs, bridges, _) =
            chain_pipe_segments(&segments, &["PIPE".to_string()], &[], &[], 1.0, 1.0);
        assert_eq!((runs.len(), bridges), (1, 1));
        assert_eq!(
            runs[0].points,
            vec![
                (0.0, 0.0),
                (100.0, 0.0),
                (100.0, 50.0),
                (100.0, 53.0),
                (100.0, 120.0)
            ]
        );
        assert_eq!(runs[0].entities, vec![Some(11), Some(12), None, Some(13)]);
    }

    /// 一条管线按笔分成几截：相邻两段笔一样的在同一截（线宽取到百分之一毫米），没有样子的段跟旁边的。
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_run_is_cut_where_its_pen_changes() {
        let pen = |width_mm: f64, dashed: bool| {
            Some(LineLook {
                width_mm: Some(width_mm),
                dash_mm: if dashed { vec![3.0, 1.5] } else { Vec::new() },
                colour: None,
            })
        };
        // 整条一种笔、整条没有样子：一截
        assert_eq!(
            stretches_by_pen(&[pen(0.7, false), pen(0.7, false)]).len(),
            1
        );
        let bare = stretches_by_pen(&[None, None, None]);
        assert_eq!(bare.len(), 1);
        assert_eq!((bare[0].0, bare[0].1, bare[0].2.is_none()), (0, 3, true));
        assert!(stretches_by_pen(&[]).is_empty());
        // 开头没有样子的一段、粗实线、断口、粗实线、细虚线：前四段一截，细虚线另一截
        let pens = [
            None,
            pen(0.7, false),
            None,
            pen(0.7004, false),
            pen(0.13, true),
        ];
        let told: Vec<(usize, usize, Option<f64>, bool)> = stretches_by_pen(&pens)
            .iter()
            .map(|(from, to, pen)| {
                let pen = pen.expect("有笔");
                (*from, *to, pen.pen_width_mm(), pen.is_dashed())
            })
            .collect();
        assert_eq!(
            told,
            vec![(0, 4, Some(0.7), false), (4, 5, Some(0.13), true)]
        );
    }

    fn define_block(doc: &mut Document, name: &str, w: f64, h: f64) {
        if doc.block_records.get(name).is_some() {
            return;
        }
        let next = doc.next_handle();
        let br_handle = Handle::new(next);
        let block_handle = Handle::new(next + 1);
        let end_handle = Handle::new(next + 2);
        let mut record = BlockRecord::new(name);
        record.handle = br_handle;
        record.block_entity_handle = block_handle;
        record.block_end_handle = end_handle;
        doc.block_records.add(record).unwrap();
        let mut block = Block::new(name, Vector3::ZERO);
        block.common.handle = block_handle;
        block.common.owner_handle = br_handle;
        doc.add_entity(EntityType::Block(block)).unwrap();
        let mut end = BlockEnd::new();
        end.common.handle = end_handle;
        end.common.owner_handle = br_handle;
        doc.add_entity(EntityType::BlockEnd(end)).unwrap();

        let mut ln = Line::from_points(
            Vector3::new(-w / 2.0, -h / 2.0, 0.0),
            Vector3::new(w / 2.0, h / 2.0, 0.0),
        );
        ln.common.owner_handle = br_handle;
        doc.add_entity(EntityType::Line(ln)).unwrap();

        for px in [-w / 2.0, w / 2.0] {
            let mut pt = Point::new();
            pt.location = Vector3::new(px, 0.0, 0.0);
            pt.common.owner_handle = br_handle;
            doc.add_entity(EntityType::Point(pt)).unwrap();
        }
    }

    pub(crate) fn build_synthetic_sheet() -> Document {
        let mut doc = Document::new();
        define_block(&mut doc, "BALL VALVE TYPE 2", 6.0, 4.0);
        define_block(&mut doc, "PG-PRESSURE GAUGE", 8.0, 8.0);
        define_block(&mut doc, "_OFF-UNIT SQ", 10.0, 6.0);
        define_block(&mut doc, "UNMAPPED_CUSTOM_SYM", 6.0, 6.0);

        let mut v_ins = Insert::new("BALL VALVE TYPE 2", Vector3::new(50.0, 100.0, 0.0));
        v_ins.common.layer = "11".to_string();
        doc.add_entity(EntityType::Insert(v_ins)).unwrap();

        let mut v_txt =
            Text::with_value("BV 0201501B", Vector3::new(45.0, 104.0, 0.0)).with_height(2.5);
        v_txt.common.layer = "11".to_string();
        doc.add_entity(EntityType::Text(v_txt)).unwrap();

        let mut pg_ins = Insert::new("PG-PRESSURE GAUGE", Vector3::new(50.0, 130.0, 0.0));
        pg_ins.common.layer = "12".to_string();
        doc.add_entity(EntityType::Insert(pg_ins)).unwrap();
        let mut pg_t1 = Text::with_value("PG", Vector3::new(48.0, 131.4, 0.0)).with_height(2.5);
        pg_t1.common.layer = "12".to_string();
        doc.add_entity(EntityType::Text(pg_t1)).unwrap();
        let mut pg_t2 =
            Text::with_value("0201501A", Vector3::new(44.0, 126.1, 0.0)).with_height(2.5);
        pg_t2.common.layer = "12".to_string();
        doc.add_entity(EntityType::Text(pg_t2)).unwrap();

        let mut opc_ins = Insert::new("_OFF-UNIT SQ", Vector3::new(100.0, 100.0, 0.0));
        opc_ins.common.layer = "11".to_string();
        doc.add_entity(EntityType::Insert(opc_ins)).unwrap();
        let mut opc_t =
            Text::with_value("DWG-0001-05", Vector3::new(88.0, 99.0, 0.0)).with_height(2.5);
        opc_t.common.layer = "11".to_string();
        doc.add_entity(EntityType::Text(opc_t)).unwrap();

        let mut u_ins = Insert::new("UNMAPPED_CUSTOM_SYM", Vector3::new(200.0, 200.0, 0.0));
        u_ins.common.layer = "11".to_string();
        doc.add_entity(EntityType::Insert(u_ins)).unwrap();

        for (a, b) in [
            ((10.0, 80.0), (10.0, 100.0)),
            ((10.0, 100.0), (47.0, 100.0)),
            ((53.0, 100.0), (95.0, 100.0)),
        ] {
            let mut pl =
                Line::from_points(Vector3::new(a.0, a.1, 0.0), Vector3::new(b.0, b.1, 0.0));
            pl.common.layer = "11".to_string();
            doc.add_entity(EntityType::Line(pl)).unwrap();
        }
        let mut ln_txt = Text::with_value("25-CI-0201505-B9-EH40", Vector3::new(20.0, 103.0, 0.0))
            .with_height(2.5);
        ln_txt.common.layer = "11".to_string();
        doc.add_entity(EntityType::Text(ln_txt)).unwrap();

        doc
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn build_synthetic_seed_pid_bytes() -> Vec<u8> {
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

        let mut streams = BTreeMap::new();
        let mut empty_chain = 0x6C90_F544u32.to_le_bytes().to_vec();
        empty_chain.extend_from_slice(&0u32.to_le_bytes());

        let mut cluster0 = 0x6C90_F544u32.to_le_bytes().to_vec();
        cluster0.extend_from_slice(&2u32.to_le_bytes());
        cluster0.extend_from_slice(&make_layer(8, "Default"));
        cluster0.extend_from_slice(&make_layer(12, "Labels"));

        streams.insert(
            "/Sheet6".to_string(),
            RawStream {
                path: "/Sheet6".to_string(),
                data: empty_chain.clone(),
                modified: false,
            },
        );
        streams.insert(
            "/PSMcluster0".to_string(),
            RawStream {
                path: "/PSMcluster0".to_string(),
                data: cluster0,
                modified: false,
            },
        );
        streams.insert(
            "/Unclustered Dynamic Attributes".to_string(),
            RawStream {
                path: "/Unclustered Dynamic Attributes".to_string(),
                data: empty_chain.clone(),
                modified: false,
            },
        );
        streams.insert(
            "/StyleCluster".to_string(),
            RawStream {
                path: "/StyleCluster".to_string(),
                data: empty_chain,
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
        streams.insert(
            "/TaggedTxtData/Revision".to_string(),
            RawStream {
                path: "/TaggedTxtData/Revision".to_string(),
                data: Vec::new(),
                modified: false,
            },
        );

        let pkg = PidPackage::new(None, streams, PidDocument::default());
        PidWriter::write_to_bytes(&pkg, &WritePlan::default()).unwrap()
    }

    #[test]
    fn converts_synthetic_sheet_to_strict_valid_xml_and_conserved_coverage_report() {
        let doc = build_synthetic_sheet();
        let opts = ConvertOptions::default();
        let (bundle, report) =
            convert_document_to_publish(&doc, "SYNTH-CONV-01", &opts).expect("convert sheet");

        let spec = default_publish_spec();
        let chk_opts = CheckOptions {
            expected_plant: Some("P01".to_string()),
            ..Default::default()
        };
        let vd = check_publish_xml_bytes(
            "SYNTH-CONV-01_Data.xml",
            PublishXmlKind::Data,
            &bundle.data_xml,
            spec,
            &chk_opts,
        );
        let vm = check_publish_xml_bytes(
            "SYNTH-CONV-01_Meta.xml",
            PublishXmlKind::Meta,
            &bundle.meta_xml,
            spec,
            &chk_opts,
        );
        assert!(vd.is_empty(), "Data violations: {vd:?}");
        assert!(vm.is_empty(), "Meta violations: {vm:?}");

        let exported_syms: usize = report.exported_by_class.values().sum();
        assert_eq!(exported_syms, 3);
        assert_eq!(report.skipped_items.len(), 1);
        assert_eq!(
            report.confidence_summary.total_symbols(),
            exported_syms + report.skipped_items.len()
        );
        assert!(report.piping_synthesis.pipelines >= 1);
        assert!(report.piping_synthesis.piping_connectors >= 2);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn delivery_keeps_old_outputs_and_counts_only_the_selected_files() {
        let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
        use super::super::delivery::{export_selected_document, Stage};
        use sha2::{Digest, Sha256};
        use std::fs;
        let root = Stage::new(&std::env::temp_dir()).unwrap();
        let dir = &root.0;
        let doc = build_synthetic_sheet();
        let opts = ConvertOptions::default();
        let old_pid = dir.join("X.pid");
        let old_pdf = dir.join("X.pidplot.pdf");
        fs::write(&old_pid, b"old pid").unwrap();
        fs::write(&old_pdf, b"old pdf").unwrap();
        let mut checks = SheetChecks::default();
        let xml = export_selected_document(&doc, "X", dir, &opts, false, true, true, &mut checks)
            .unwrap();
        assert_eq!(xml.files.len(), 3);
        assert!(xml.strict_checked && !xml.plot_checked && !xml.pid_written && !xml.pdf_written);
        assert_eq!(fs::read(&old_pid).unwrap(), b"old pid");
        assert_eq!(fs::read(&old_pdf).unwrap(), b"old pdf");
        assert!(
            export_selected_document(&doc, "N", dir, &opts, false, false, false, &mut checks)
                .is_err()
        );
        let mut opts = ConvertOptions {
            verify_plot_pdf: true,
            ..opts
        };
        assert!(
            export_selected_document(&doc, "N", dir, &opts, false, true, false, &mut checks)
                .is_err()
        );
        opts.seed_pid_bytes = Some(build_synthetic_seed_pid_bytes());
        fs::write(dir.join("Y_Data.xml"), b"old data").unwrap();
        let dual = export_selected_document(&doc, "Y", dir, &opts, false, false, true, &mut checks)
            .unwrap();
        assert!(dual.strict_checked && dual.plot_checked && dual.pid_written && dual.pdf_written);
        assert_eq!(dual.files.len(), 3);
        assert_eq!(fs::read(dir.join("Y_Data.xml")).unwrap(), b"old data");
        assert!(!dir.join("Y_Meta.xml").exists());
        opts.verify_plot_pdf = false;
        let pid = export_selected_document(&doc, "Z", dir, &opts, false, false, true, &mut checks)
            .unwrap();
        assert!(pid.plot_checked && !pid.pdf_written);
        assert_eq!(pid.files.len(), 2);
        assert!(!dir.join("Z.pidplot.pdf").exists());
        for receipt in [xml, dual, pid] {
            assert_eq!(receipt.files.len(), receipt.sha256.len());
            for (path, hash) in receipt.files.iter().zip(receipt.sha256) {
                assert_eq!(
                    format!("{:x}", Sha256::digest(fs::read(path).unwrap())),
                    hash
                );
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn delivery_does_not_publish_on_meta_conflict_cancellation_or_failed_verification() {
        use super::super::delivery::{export_preview_bundle, publish_sheet, Stage};
        use std::fs;
        use std::sync::atomic::AtomicBool;
        let root = Stage::new(&std::env::temp_dir()).unwrap();
        let dir = &root.0;
        let doc = build_synthetic_sheet();
        let opts = ConvertOptions::default();
        let (bundle, _) = convert_document_to_publish(&doc, "X", &opts).unwrap();
        let preview = |cancelled| {
            export_preview_bundle(&bundle, "X", dir, "P01", &AtomicBool::new(cancelled))
        };
        let meta = dir.join("X_Meta.xml");
        fs::create_dir(&meta).unwrap();
        assert!(preview(false).is_err());
        assert!(meta.is_dir());
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
        fs::remove_dir(&meta).unwrap();
        fs::write(&meta, b"old meta").unwrap();
        let original = fs::metadata(&meta).unwrap().permissions();
        let mut readonly = original.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&meta, readonly).unwrap();
        let blocked = preview(false);
        fs::set_permissions(&meta, original).unwrap();
        assert!(blocked.is_err());
        assert_eq!(fs::read(&meta).unwrap(), b"old meta");
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
        fs::remove_file(&meta).unwrap();
        assert!(preview(true).unwrap_err().contains("取消"));
        assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
        let mut dual = convert_document_to_dual(&doc, "X", &opts).unwrap();
        dual.pid_bytes = Some(b"invalid pid".to_vec());
        let mut checks = SheetChecks::default();
        assert!(
            publish_sheet(dual, "X", dir, &opts, true, true, &mut checks)
                .unwrap_err()
                .contains("出图校验")
        );
        assert_eq!(checks.strict_vendor, CheckOutcome::Passed);
        assert_eq!(checks.plot, CheckOutcome::Failed);
        assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
        let mut bad = bundle;
        bad.meta_xml.clear();
        assert!(
            export_preview_bundle(&bad, "X", dir, "P01", &AtomicBool::new(false))
                .unwrap_err()
                .contains("StrictVendor")
        );
        assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn issue220_conflicting_sources_are_rejected_without_any_output() {
        let root = std::env::temp_dir().join(format!("ocs220-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let inputs = root.join("in");
        let out = root.join("out");
        let first = inputs.join("a/SHEET.dxf");
        let doc = build_synthetic_sheet();
        std::fs::create_dir_all(first.parent().unwrap()).unwrap();
        std::fs::create_dir(inputs.join("b")).unwrap();
        crate::io::save(&doc, &first).unwrap();
        let before = std::fs::read(&first).unwrap();
        for file_name in ["SHEET.dxf", "SHEET.dwg", "sheet.dxf"] {
            let second = inputs.join("b").join(file_name);
            crate::io::save(&doc, &second).unwrap();
            let other = std::fs::read(&second).unwrap();
            let err = convert_path_to_dir(&inputs, &out, &ConvertOptions::default()).unwrap_err();
            assert!(err.contains("同名冲突"));
            assert_eq!(std::fs::read(&first).unwrap(), before);
            assert_eq!(std::fs::read(&second).unwrap(), other);
            assert!(!out.exists());
            std::fs::remove_file(second).unwrap();
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn issue283_rejects_incomplete_or_inconsistent_batch_receipts() {
        let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
        use super::super::delivery::Stage;
        use std::fs;
        let root = Stage::new(&std::env::temp_dir()).unwrap();
        let input = root.0.join("TEST.dxf");
        crate::io::save(&build_synthetic_sheet(), &input).unwrap();
        let opts = ConvertOptions {
            seed_pid_bytes: Some(build_synthetic_seed_pid_bytes()),
            verify_plot_pdf: true,
            ..Default::default()
        };
        let out = root.0.join("out");
        let batch = convert_path_to_dir(&input, &out, &opts).unwrap();
        let verify = |b: &BatchConvertSummary| verify_batch_dir_strict(&out, "P01", b);
        verify(&batch).unwrap();
        let mut missed = Vec::new();
        let mut reject = |label, b: &BatchConvertSummary| {
            if verify(b).is_ok() {
                missed.push(label);
            }
        };
        for name in ["TEST.pid", "TEST.pidplot.pdf", "TEST_Coverage.json"] {
            let path = out.join(name);
            let original = fs::read(&path).unwrap();
            fs::remove_file(&path).unwrap();
            let mut incomplete = batch.clone();
            incomplete.files_sha256.remove(name).unwrap();
            reject(name, &incomplete);
            fs::write(path, original).unwrap();
        }
        let mut inconsistent = batch.clone();
        inconsistent.pid_files_written = 0;
        reject("pid count", &inconsistent);
        let mut inconsistent = batch.clone();
        inconsistent.plots_checked = 0;
        reject("plot count", &inconsistent);
        let mut inconsistent = batch.clone();
        inconsistent.strict_pairs_checked = 0;
        reject("strict count", &inconsistent);
        let mut inconsistent = batch.clone();
        inconsistent.total_items_written += 1;
        reject("item count", &inconsistent);
        let mut inconsistent = batch.clone();
        inconsistent.checks_by_sheet.get_mut("TEST").unwrap().plot = CheckOutcome::Failed;
        reject("failed plot", &inconsistent);
        let mut inconsistent = batch.clone();
        inconsistent.errors.push("interrupted".into());
        reject("batch error", &inconsistent);
        let mut inconsistent = batch.clone();
        inconsistent.sheets[0].pid_verification = None;
        reject("dropped verification", &inconsistent);
        let mut inconsistent = batch.clone();
        inconsistent.sheets[0].doc_uid = "A".repeat(32);
        reject("wrong document", &inconsistent);
        fs::write(out.join("earlier.txt"), b"keep").unwrap();
        verify(&batch).unwrap();
        let mut inconsistent = batch.clone();
        inconsistent.files_sha256.insert(
            "earlier.txt".into(),
            crate::io::recovery::sha256_file(&out.join("earlier.txt")).unwrap(),
        );
        reject("unexpected receipt", &inconsistent);
        assert_eq!(fs::read(out.join("earlier.txt")).unwrap(), b"keep");
        assert!(
            missed.is_empty(),
            "accepted invalid receipt cases: {missed:?}"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn issue283_rechecks_physical_files_even_with_updated_digests() {
        let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
        use super::super::delivery::Stage;
        use std::fs;
        let root = Stage::new(&std::env::temp_dir()).unwrap();
        let input = root.0.join("PAIR.dxf");
        crate::io::save(&build_synthetic_sheet(), &input).unwrap();
        let opts = ConvertOptions {
            seed_pid_bytes: Some(build_synthetic_seed_pid_bytes()),
            verify_plot_pdf: true,
            ..Default::default()
        };
        let out = root.0.join("out");
        let batch = convert_path_to_dir(&input, &out, &opts).unwrap();
        verify_batch_dir_strict(&out, "P01", &batch).unwrap();
        let other = convert_document_to_dual(&build_synthetic_sheet(), "OTHER", &opts).unwrap();
        let plot = fs::read(out.join("PAIR.pidplot.pdf")).unwrap();
        let mut damaged = plot.clone();
        damaged[..5].fill(b'X');
        let mut missed = Vec::new();
        for (name, replacement) in [
            ("PAIR_Coverage.json", b"{}".to_vec()),
            ("PAIR_Meta.xml", other.publish.meta_xml),
            ("PAIR_Data.xml", other.publish.data_xml),
            ("PAIR.pid", other.pid_bytes.unwrap()),
            ("PAIR.pidplot.pdf", damaged),
            ("PAIR.pidplot.pdf", plot[..plot.len() / 2].to_vec()),
        ] {
            let file = out.join(name);
            let original = fs::read(&file).unwrap();
            fs::write(&file, replacement).unwrap();
            let mut modified = batch.clone();
            modified.files_sha256.insert(
                name.into(),
                crate::io::recovery::sha256_file(&file).unwrap(),
            );
            if verify_batch_dir_strict(&out, "P01", &modified).is_ok() {
                missed.push(name);
            }
            fs::write(file, original).unwrap();
        }
        verify_batch_dir_strict(&out, "P01", &batch).unwrap();
        assert!(missed.is_empty(), "accepted changed artifacts: {missed:?}");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn issue283_coverage_and_receipt_must_match_the_xml_counts() {
        use std::fs;
        let root = super::super::delivery::Stage::new(&std::env::temp_dir()).unwrap();
        let input = root.0.join("COUNTS.dxf");
        crate::io::save(&build_synthetic_sheet(), &input).unwrap();
        let out = root.0.join("out");
        let summary = convert_path_to_dir(&input, &out, &ConvertOptions::default()).unwrap();
        let path = out.join("COUNTS_Coverage.json");
        let mut accepted = Vec::new();
        for kind in ["objects", "relations"] {
            let mut changed = summary.clone();
            if kind == "objects" {
                changed.sheets[0].total_items_written += 1;
                changed.total_items_written += 1;
            } else {
                changed.sheets[0].total_relations_written += 1;
                changed.total_relations_written += 1;
            }
            let mut report = serde_json::to_vec_pretty(&changed.sheets[0]).unwrap();
            report.push(b'\n');
            fs::write(&path, report).unwrap();
            changed.files_sha256.insert(
                "COUNTS_Coverage.json".to_owned(),
                crate::io::recovery::sha256_file(&path).unwrap(),
            );
            if verify_batch_dir_strict(&out, "P01", &changed).is_ok() {
                accepted.push(kind);
            }
        }
        assert!(
            accepted.is_empty(),
            "accepted wrong XML counts: {accepted:?}"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn issue283_strict_batch_accepts_pid_without_pdf() {
        let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
        let root = super::super::delivery::Stage::new(&std::env::temp_dir()).unwrap();
        let input = root.0.join("PAIR.dxf");
        crate::io::save(&build_synthetic_sheet(), &input).unwrap();
        let opts = ConvertOptions {
            seed_pid_bytes: Some(build_synthetic_seed_pid_bytes()),
            ..Default::default()
        };
        let out = root.0.join("out");
        let batch = convert_path_to_dir(&input, &out, &opts).unwrap();
        assert_eq!(batch.files_sha256.len(), 4);
        verify_batch_dir_strict(&out, "P01", &batch).unwrap();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn converts_directory_of_dxf_files_to_publish_triples() {
        let doc = build_synthetic_sheet();
        let tmp = std::env::temp_dir().join(format!("ocs_pid_conv_test_{}", std::process::id()));
        let in_dir = tmp.join("in");
        let out_dir = tmp.join("out");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&in_dir).unwrap();

        let dxf_path = in_dir.join("UNIT_SHEET_01.dxf");
        crate::io::save(&doc, &dxf_path).unwrap();
        std::fs::write(in_dir.join("EMPTY_0BYTE.dxf"), b"").unwrap();

        let summary =
            convert_path_to_dir(&in_dir, &out_dir, &ConvertOptions::default()).expect("batch");
        assert_eq!(summary.files_converted, 1);
        assert_eq!(summary.files_failed, 0);
        assert!(out_dir.join("UNIT_SHEET_01_Data.xml").is_file());
        assert!(out_dir.join("UNIT_SHEET_01_Meta.xml").is_file());
        assert!(out_dir.join("UNIT_SHEET_01_Coverage.json").is_file());
        assert_eq!(summary.files_sha256.len(), 3);
        assert_eq!(summary.strict_pairs_checked, 1);
        assert_eq!(summary.plots_checked, 0);
        assert_eq!(
            summary.checks_by_sheet["UNIT_SHEET_01"].strict_vendor,
            CheckOutcome::Passed
        );
        assert_eq!(
            summary.checks_by_sheet["UNIT_SHEET_01"].plot,
            CheckOutcome::NotRun
        );
        std::fs::write(out_dir.join("OTHER_Data.xml"), b"old").unwrap();
        verify_batch_dir_strict(&out_dir, "P01", &summary).unwrap();
        std::fs::write(out_dir.join("UNIT_SHEET_01_Meta.xml"), b"changed").unwrap();
        assert!(verify_batch_dir_strict(&out_dir, "P01", &summary).is_err());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn dual_converts_synthetic_sheet_with_100pct_uid_graphic_oid_and_ab_roundtrip() {
        let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
        let doc = build_synthetic_sheet();
        let seed_bytes = build_synthetic_seed_pid_bytes();
        let opts = ConvertOptions {
            seed_pid_bytes: Some(seed_bytes),
            verify_plot_pdf: true,
            ..Default::default()
        };

        let dual = convert_document_to_dual(&doc, "SYNTH-DUAL-01", &opts).expect("dual convert");
        let pid_bytes = dual
            .pid_bytes
            .as_ref()
            .expect("dual convert must emit .pid bytes");

        let spec = default_publish_spec();
        let chk_opts = CheckOptions {
            expected_plant: Some("P01".to_string()),
            ..Default::default()
        };
        assert!(check_publish_xml_bytes(
            "SYNTH-DUAL-01_Data.xml",
            PublishXmlKind::Data,
            &dual.publish.data_xml,
            spec,
            &chk_opts,
        )
        .is_empty());

        let tmp = std::env::temp_dir().join(format!("ocs_pid_dual_verify_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let ver = verify_dual_bundle(
            &dual.report.doc_uid,
            &dual.publish.data_xml,
            pid_bytes,
            Some(&tmp),
            "SYNTH-DUAL-01",
        )
        .expect("verify dual bundle");

        assert!(ver.xml_rep_count >= 5, "unexpected rep count: {ver:?}");
        assert!(
            ver.is_cross_file_and_a_valid(),
            "cross-file or a-level check failed: {ver:?}"
        );
        assert!(
            ver.is_b_plot_valid(),
            "b-level CAD load or PDF plot check failed: {ver:?}"
        );
        assert_eq!(ver.sppid_native_c1_status, "unverified_no_sppid_runner");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn issue183_delivery_checks_current_tag_and_ownership() {
        use super::super::delivery::{publish_sheet, Stage};
        let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
        let doc = build_synthetic_sheet();
        let opts = ConvertOptions {
            seed_pid_bytes: Some(build_synthetic_seed_pid_bytes()),
            ..Default::default()
        };
        for plot in [false, true] {
            for field in ["Name", "owner", "meta"] {
                let mut dual = convert_document_to_dual(&doc, "BIND", &opts).unwrap();
                let raw = if field == "meta" {
                    &mut dual.publish.meta_xml
                } else {
                    &mut dual.publish.data_xml
                };
                let xml = std::str::from_utf8(raw).unwrap();
                let parsed = roxmltree::Document::parse(xml).unwrap();
                let value = if field == "Name" {
                    let links = parse_xml_rep_links(raw).unwrap();
                    parsed
                        .descendants()
                        .find(|n| {
                            n.has_tag_name("IObject")
                                && n.attribute("UID") == Some(links[0].2.as_str())
                        })
                        .unwrap()
                        .attribute_node("Name")
                        .unwrap()
                } else {
                    let rel = if field == "owner" {
                        "DwgRepresentationComposition"
                    } else {
                        "VersionedDoc"
                    };
                    parsed
                        .descendants()
                        .find(|n| n.attribute("DefUID") == Some(rel))
                        .unwrap()
                        .attribute_node("UID1")
                        .unwrap()
                };
                let mut changed = xml.to_owned();
                changed.replace_range(value.range_value(), "11111111111111111111111111111111");
                assert_ne!(changed, xml);
                *raw = changed.into_bytes();
                let dir = Stage::new(&std::env::temp_dir()).unwrap();
                let mut checks = SheetChecks::default();
                assert!(
                    publish_sheet(dual, "BIND", &dir.0, &opts, true, plot, &mut checks).is_err(),
                    "published inconsistent {field}, plot={plot}"
                );
                assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn issue283_pid_reconciliation_uses_the_xml_document_and_current_bytes() {
        let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
        let doc = build_synthetic_sheet();
        let opts = ConvertOptions {
            seed_pid_bytes: Some(build_synthetic_seed_pid_bytes()),
            ..Default::default()
        };
        let dual = convert_document_to_dual(&doc, "BIND", &opts).unwrap();
        let uid = &dual.report.doc_uid;
        let pid = dual.pid_bytes.as_deref().unwrap();
        let xml = std::str::from_utf8(&dual.publish.data_xml).unwrap();
        let check = |data: &str| verify_dual_bundle(uid, data.as_bytes(), pid, None, "BIND");
        let good = check(xml).unwrap();
        assert!(good.is_cross_file_and_a_valid());
        let flat = xml.lines().map(str::trim).collect::<String>();
        assert_eq!(good.xml_rep_count, check(&flat).unwrap().xml_rep_count);
        assert!(check(&flat).unwrap().is_cross_file_and_a_valid());
        let other = xml.replacen(&format!("DocUID=\"{uid}\""), "DocUID=\"other\"", 1);
        assert_ne!(other, xml);
        assert!(!check(&other).is_ok_and(|r| r.is_cross_file_and_a_valid()));
        let links = parse_xml_rep_links(xml.as_bytes()).unwrap();
        let (rep, oid, model, _) = &links[0];
        let another = &links.iter().find(|l| &l.2 != model).unwrap().2;
        let mismatched = xml.replace(
            &format!("UID1=\"{rep}\" UID2=\"{model}\""),
            &format!("UID1=\"{rep}\" UID2=\"{another}\""),
        );
        let bad = check(&mismatched).unwrap();
        assert!(!bad.is_cross_file_and_a_valid());
        assert!(bad
            .mismatched_links
            .iter()
            .any(|s| s.contains(&oid.to_string())));
        let absent = xml.replace(
            &format!("GraphicOID=\"{oid}\""),
            "GraphicOID=\"4294967295\"",
        );
        let bad = check(&absent).unwrap();
        assert!(bad.missing_graphic_oids_in_pid.contains(&u32::MAX));
        assert!(bad
            .mismatched_links
            .iter()
            .any(|s| s.contains(&oid.to_string())));
        let dir = super::super::delivery::Stage::new(&std::env::temp_dir()).unwrap();
        let old = dir.0.join("BIND.pid");
        std::fs::write(&old, build_synthetic_seed_pid_bytes()).unwrap();
        let original = std::fs::read(&old).unwrap();
        assert!(verify_dual_bundle(uid, xml.as_bytes(), pid, Some(&dir.0), "BIND").is_err());
        assert_eq!(std::fs::read(old).unwrap(), original);
        assert!(!dir.0.join("BIND.pidplot.pdf").exists());
    }

    /// 合成图直接导出后把 `.pid` 读回来核对图面：写出去的符号、管线、文字都找得到，
    /// 管线折点之间的相对位置和原图一样。
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_pid_a_dual_convert_writes_reads_back_laid_out_as_the_drawing() {
        let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
        let doc = build_synthetic_sheet();
        let opts = ConvertOptions {
            seed_pid_bytes: Some(build_synthetic_seed_pid_bytes()),
            ..Default::default()
        };
        let dual = convert_document_to_dual(&doc, "SYNTH-LAYOUT-01", &opts).expect("dual convert");
        let pid_bytes = dual.pid_bytes.as_ref().expect(".pid bytes");

        let audit =
            crate::io::pid_convert::audit_sheet_layout(&doc, &dual.sources, pid_bytes, None)
                .expect("audit the written sheet");
        assert_eq!(
            (audit.symbols.written, audit.symbols.read_back),
            (3, 3),
            "{audit:?}"
        );
        assert!(audit.runs.written >= 2, "{audit:?}");
        assert_eq!(audit.runs.read_back, audit.runs.written, "{audit:?}");
        // 这张图没有图框，按导出图自己的整体位置比
        assert_eq!(audit.reference, "fit");
        assert!(audit.runs.offset_mm.max < 1e-6, "{audit:?}");
        assert!(audit.texts.listed >= 3, "{audit:?}");
        assert_eq!(audit.texts.read_back, audit.texts.located, "{audit:?}");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn batch_converts_directory_to_quadruple_outputs_with_pid_and_pdf() {
        let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
        let doc = build_synthetic_sheet();
        let seed_bytes = build_synthetic_seed_pid_bytes();
        let tmp = std::env::temp_dir().join(format!("ocs_pid_dual_batch_{}", std::process::id()));
        let in_dir = tmp.join("in");
        let out_dir = tmp.join("out");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&in_dir).unwrap();

        let seed_path = tmp.join("seed_blank.pid");
        std::fs::write(&seed_path, &seed_bytes).unwrap();

        let dxf_path = in_dir.join("UNIT_DUAL_01.dxf");
        crate::io::save(&doc, &dxf_path).unwrap();
        std::fs::write(in_dir.join("EMPTY_0BYTE.dxf"), b"").unwrap();

        let opts = ConvertOptions {
            seed_pid_path: Some(seed_path.to_string_lossy().into_owned()),
            verify_plot_pdf: true,
            ..Default::default()
        };

        let summary = convert_path_to_dir(&in_dir, &out_dir, &opts).expect("dual batch convert");
        assert_eq!(summary.files_converted, 1);
        assert_eq!(summary.files_failed, 0);
        assert_eq!(summary.pid_files_written, 1);
        assert_eq!(summary.pdf_files_plotted, 1);
        assert!(out_dir.join("UNIT_DUAL_01_Data.xml").is_file());
        assert!(out_dir.join("UNIT_DUAL_01_Meta.xml").is_file());
        assert!(out_dir.join("UNIT_DUAL_01.pid").is_file());
        assert!(out_dir.join("UNIT_DUAL_01_Coverage.json").is_file());
        assert!(out_dir.join("UNIT_DUAL_01.pidplot.pdf").is_file());

        let rep = &summary.sheets[0];
        let pver = rep
            .pid_verification
            .as_ref()
            .expect("sheet report carries pid_verification");
        assert!(pver.is_cross_file_and_a_valid(), "{pver:?}");
        assert!(pver.is_b_plot_valid(), "{pver:?}");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn bridges_collinear_pipe_gaps_filters_micro_stubs_and_snaps_cardinal_valve_ports() {
        use document::entities::{Block, BlockEnd, Insert, Line, Text};
        use document::tables::BlockRecord;
        use document::types::Vector3;
        use document::{EntityType, Handle};

        let mut doc = Document::new();
        // Define a valve block WITHOUT explicit Point entities (only stroke lines, 6mm wide)
        let br_h = Handle::new(100);
        let b_h = Handle::new(101);
        let e_h = Handle::new(102);
        let mut rec = BlockRecord::new("BALL VALVE TYPE 2");
        rec.handle = br_h;
        rec.block_entity_handle = b_h;
        rec.block_end_handle = e_h;
        doc.block_records.add(rec).unwrap();
        let mut blk = Block::new("BALL VALVE TYPE 2", Vector3::ZERO);
        blk.common.handle = b_h;
        blk.common.owner_handle = br_h;
        doc.add_entity(EntityType::Block(blk)).unwrap();
        let mut end = BlockEnd::new();
        end.common.handle = e_h;
        end.common.owner_handle = br_h;
        doc.add_entity(EntityType::BlockEnd(end)).unwrap();
        let mut stroke =
            Line::from_points(Vector3::new(-3.0, -2.0, 0.0), Vector3::new(3.0, 2.0, 0.0));
        stroke.common.owner_handle = br_h;
        doc.add_entity(EntityType::Line(stroke)).unwrap();

        let mut v_ins = Insert::new("BALL VALVE TYPE 2", Vector3::new(100.0, 100.0, 0.0));
        v_ins.common.layer = "11".to_string();
        doc.add_entity(EntityType::Insert(v_ins)).unwrap();

        // Upstream run broken by a 3.0mm collinear line-jump gap: (20,100)->(50,100) and (53,100)->(97,100)
        // Downstream run from right edge of valve: (103,100)->(160,100)
        // Plus two 0.8mm isolated arrow-barb micro-stubs on layer "11" far from ports
        for (a, b) in [
            ((20.0, 100.0), (50.0, 100.0)),
            ((53.0, 100.0), (97.0, 100.0)),
            ((103.0, 100.0), (160.0, 100.0)),
            ((60.0, 100.4), (60.6, 100.0)),
            ((60.0, 99.6), (60.6, 100.0)),
        ] {
            let mut ln =
                Line::from_points(Vector3::new(a.0, a.1, 0.0), Vector3::new(b.0, b.1, 0.0));
            ln.common.layer = "11".to_string();
            doc.add_entity(EntityType::Line(ln)).unwrap();
        }
        let mut lbl =
            Text::with_value("50-PG-02011-B9-", Vector3::new(30.0, 102.5, 0.0)).with_height(2.5);
        lbl.common.layer = "11".to_string();
        doc.add_entity(EntityType::Text(lbl)).unwrap();

        let (_bundle, rep) =
            convert_document_to_publish(&doc, "SYNTH-CHAIN-133", &ConvertOptions::default())
                .expect("convert");

        assert_eq!(rep.pipe_network_census.collinear_bridges, 1);
        assert!(rep.pipe_network_census.filtered_micro_stubs >= 2);
        assert_eq!(rep.piping_synthesis.piping_connectors, 2);
        assert_eq!(rep.piping_synthesis.piping_ports, 2);
        assert_eq!(
            rep.pipe_network_census
                .dead_end_attribution
                .total_endpoints(),
            rep.piping_synthesis.piping_connectors * 2
        );
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn recovery_rejects_partial_loose_geometry() {
        assert!(check_loose_capacity(0).is_ok());
        assert!(check_loose_capacity(13).unwrap_err().contains("13"));
    }

    #[test]
    fn recovery_filenames_and_conflicting_line_numbers_are_not_evidence() {
        let sheet =
            |file: &str, drawing: Option<&str>, target: &str, line: &str| ConvertSheetReport {
                drawing_name: file.to_owned(),
                title_block: TitleBlockInfo {
                    drawing_number: drawing.map(str::to_owned),
                    ..Default::default()
                },
                offpage_connectors: vec![OffpageConnectorEntry {
                    uid: file.to_owned(),
                    target_dwg_number: Some(target.into()),
                    line_label: Some(line.into()),
                    ..Default::default()
                }],
                ..Default::default()
            };
        let a = sheet("A", None, "B", "P-1");
        let b = sheet("B", None, "A", "P-1");
        assert!(pair_cross_sheet_connectors(&[a, b]).pairs.is_empty());
        let a = sheet("Q1", Some("A"), "B", "P-1");
        let b = sheet("Q2", Some("B"), "A", "P-2");
        assert!(pair_cross_sheet_connectors(&[a.clone(), b])
            .pairs
            .is_empty());
        let b = sheet("Q2", Some("B"), "A", "P-1");
        assert_eq!(
            pair_cross_sheet_connectors(&[a.clone(), b.clone()])
                .pairs
                .len(),
            1
        );
        // A filename-only hint must not shadow the controlled number.
        let hint = sheet("B", None, "A", "P-1");
        for batch in [[hint.clone(), a.clone(), b.clone()], [b.clone(), a, hint]] {
            assert_eq!(pair_cross_sheet_connectors(&batch).pairs.len(), 1);
        }
        // A second target remains unresolved even if only one target is loaded.
        let multi = sheet("Q1", Some("A"), "B/C", "P-1");
        assert!(pair_cross_sheet_connectors(&[multi, b]).pairs.is_empty());
    }

    #[test]
    fn batch_opc_keeps_equal_candidates_and_duplicate_drawing_numbers_unpaired() {
        let sheet = |name: &str, target: &str, uids: &[&str]| ConvertSheetReport {
            drawing_name: name.into(),
            title_block: TitleBlockInfo {
                drawing_number: Some(name.into()),
                ..Default::default()
            },
            offpage_connectors: uids
                .iter()
                .map(|uid| OffpageConnectorEntry {
                    uid: (*uid).into(),
                    target_dwg_number: Some(target.into()),
                    line_label: Some("PIPE-1".into()),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        for ids in [["b1", "b2"], ["b2", "b1"]] {
            let a = sheet("A", "B", &["a"]);
            let b = sheet("B", "A", &ids);
            for sheets in [[a.clone(), b.clone()], [b, a]] {
                let report = pair_cross_sheet_connectors(&sheets);
                assert!(report.pairs.is_empty());
                assert_eq!(report.one_way_in_batch, 3);
            }
        }
        let duplicate = [
            sheet("A", "B", &["a"]),
            sheet("B", "A", &["b"]),
            sheet("B", "C", &["other"]),
        ];
        let report = pair_cross_sheet_connectors(&duplicate);
        assert!(report.pairs.is_empty());
        assert_eq!(report.one_way_in_batch, 2);
        assert_eq!(report.external_target_dwg, 1);
    }

    #[test]
    fn pairs_reciprocal_one_way_and_external_offpage_connectors_across_sheets() {
        let s1 = ConvertSheetReport {
            drawing_name: "SHEET_A".to_string(),
            title_block: TitleBlockInfo {
                drawing_number: Some("DWG-0201集01-01".to_string()),
                ..Default::default()
            },
            offpage_connectors: vec![
                OffpageConnectorEntry {
                    uid: "OPC_A1".to_string(),
                    target_dwg_number: Some("DWG-0201集 01-02".to_string()),
                    description: None,
                    line_label: Some("50-PG-02011-B9-".to_string()),
                },
                OffpageConnectorEntry {
                    uid: "OPC_A2".to_string(),
                    target_dwg_number: Some("DWG-9999-EXT".to_string()),
                    description: None,
                    line_label: None,
                },
            ],
            ..Default::default()
        };
        let s2 = ConvertSheetReport {
            drawing_name: "SHEET_B".to_string(),
            title_block: TitleBlockInfo {
                drawing_number: Some("DWG-0201集01-02".to_string()),
                ..Default::default()
            },
            offpage_connectors: vec![
                OffpageConnectorEntry {
                    uid: "OPC_B1".to_string(),
                    target_dwg_number: Some("DWG-0201集01-01".to_string()),
                    description: None,
                    line_label: Some("50-PG-02011-B9-".to_string()),
                },
                OffpageConnectorEntry {
                    uid: "OPC_B2".to_string(),
                    target_dwg_number: Some("DWG-0201集01-01".to_string()),
                    description: None,
                    line_label: None,
                },
            ],
            ..Default::default()
        };

        let paired = pair_cross_sheet_connectors(&[s1, s2]);
        assert_eq!(paired.total_offpage_connectors, 4);
        assert_eq!(paired.reciprocal_paired_connectors, 2);
        assert_eq!(paired.mutual_reference_endpoints, 3);
        assert_eq!(paired.confirmed_connections, 0);
        assert_eq!(paired.one_way_in_batch, 1);
        assert_eq!(paired.external_target_dwg, 1);
        assert_eq!(paired.pairs.len(), 1);
        assert_eq!(paired.pairs[0].uid_a, "OPC_A1");
        assert_eq!(paired.pairs[0].uid_b, "OPC_B1");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn converts_legacy_autocad_blocks_circles_and_two_part_line_numbers_to_valid_dual_bundle() {
        let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
        use document::entities::Circle;

        let mut doc = Document::new();
        // TWT AutoCAD block symbols (`$VALVE$00000316` butterfly, `$TwtSys$00000132` sheet-ref)
        define_block(&mut doc, "$VALVE$00000316", 6.0, 4.0);
        define_block(&mut doc, "$TwtSys$00000132", 10.0, 6.0);

        // Tank loose circle (`r=15 mm`, inner tag `TK-1001`)
        let mut tank_c = Circle::new();
        tank_c.center = Vector3::new(30.0, 100.0, 0.0);
        tank_c.radius = 15.0;
        tank_c.common.layer = "EQUIP".to_string();
        doc.add_entity(EntityType::Circle(tank_c)).unwrap();
        let mut tank_t =
            Text::with_value("TK-1001", Vector3::new(26.0, 100.0, 0.0)).with_height(2.5);
        tank_t.common.layer = "TEXT".to_string();
        doc.add_entity(EntityType::Text(tank_t)).unwrap();

        // Butterfly valve block (`BUV-3101`)
        let mut buv = Insert::new("$VALVE$00000316", Vector3::new(80.0, 100.0, 0.0));
        buv.common.layer = "VALVE_1".to_string();
        doc.add_entity(EntityType::Insert(buv)).unwrap();
        let mut buv_t =
            Text::with_value("BUV-3101", Vector3::new(76.0, 106.0, 0.0)).with_height(2.5);
        buv_t.common.layer = "TEXT".to_string();
        doc.add_entity(EntityType::Text(buv_t)).unwrap();

        // Loose circle instrument bubble (`r=3.0 mm`, two-line `PT` / `3102`)
        let mut bub_c = Circle::new();
        bub_c.center = Vector3::new(110.0, 118.0, 0.0);
        bub_c.radius = 3.0;
        bub_c.common.layer = "INST".to_string();
        doc.add_entity(EntityType::Circle(bub_c)).unwrap();
        let mut bub_t1 = Text::with_value("PT", Vector3::new(109.2, 118.8, 0.0)).with_height(1.8);
        bub_t1.common.layer = "TEXT".to_string();
        doc.add_entity(EntityType::Text(bub_t1)).unwrap();
        let mut bub_t2 = Text::with_value("3102", Vector3::new(108.8, 116.8, 0.0)).with_height(1.8);
        bub_t2.common.layer = "TEXT".to_string();
        doc.add_entity(EntityType::Text(bub_t2)).unwrap();

        // Off-page sheet connector (`$TwtSys$00000132` + `DWG-9000AA01-02`)
        let mut opc = Insert::new("$TwtSys$00000132", Vector3::new(150.0, 100.0, 0.0));
        opc.common.layer = "PIPE-FW".to_string();
        doc.add_entity(EntityType::Insert(opc)).unwrap();
        let mut opc_t =
            Text::with_value("DWG-9000AA01-02", Vector3::new(145.0, 106.0, 0.0)).with_height(2.5);
        opc_t.common.layer = "TEXT".to_string();
        doc.add_entity(EntityType::Text(opc_t)).unwrap();

        // Pipe runs on `PIPE-FW` with 2-part legacy line number `80-FS`
        for (a, b) in [
            ((45.0, 100.0), (77.0, 100.0)),
            ((83.0, 100.0), (145.0, 100.0)),
        ] {
            let mut pl =
                Line::from_points(Vector3::new(a.0, a.1, 0.0), Vector3::new(b.0, b.1, 0.0));
            pl.common.layer = "PIPE-FW".to_string();
            doc.add_entity(EntityType::Line(pl)).unwrap();
        }
        let mut line_t = Text::with_value("80-FS", Vector3::new(58.0, 102.0, 0.0)).with_height(2.5);
        line_t.common.layer = "TEXT".to_string();
        doc.add_entity(EntityType::Text(line_t)).unwrap();

        let opts = ConvertOptions {
            seed_pid_bytes: Some(build_synthetic_seed_pid_bytes()),
            verify_plot_pdf: true,
            ..Default::default()
        };
        let dual =
            convert_document_to_dual(&doc, "LEGACY-AUTOCAD-01", &opts).expect("dual convert");

        assert!(
            dual.report.variant_resolution.exact_variant_id >= 4,
            "expected >=4 legacy symbols mapped to exact variants, got {:?}",
            dual.report.variant_resolution
        );
        assert_eq!(dual.report.variant_resolution.class_default_fallback, 0);
        assert!(dual.report.piping_synthesis.pipelines >= 1);

        let xml_str = String::from_utf8_lossy(&dual.publish.data_xml);
        assert!(xml_str.contains("TK-1001"));
        assert!(xml_str.contains("BUV-3101"));
        assert!(xml_str.contains("PT-3102"));
        assert!(xml_str.contains("80 mm-FS"));

        let spec = default_publish_spec();
        let chk_opts = CheckOptions {
            expected_plant: Some("P01".to_string()),
            ..Default::default()
        };
        assert!(check_publish_xml_bytes(
            "LEGACY-AUTOCAD-01_Data.xml",
            PublishXmlKind::Data,
            &dual.publish.data_xml,
            spec,
            &chk_opts,
        )
        .is_empty());

        let tmp = std::env::temp_dir().join(format!("ocs_legacy138_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let ver = verify_dual_bundle(
            &dual.report.doc_uid,
            &dual.publish.data_xml,
            dual.pid_bytes.as_ref().unwrap(),
            Some(&tmp),
            "LEGACY-AUTOCAD-01",
        )
        .expect("verify legacy dual bundle");
        assert!(ver.is_cross_file_and_a_valid(), "{ver:?}");
        assert!(ver.is_b_plot_valid(), "{ver:?}");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn converts_binary_dwg_file_directly_to_valid_dual_bundle() {
        let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
        let doc = build_synthetic_sheet();
        let tmp = std::env::temp_dir().join(format!("ocs_dwg140_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let src_dxf = tmp.join("BIN-SRC-01.dxf");
        crate::io::save_as_version(&doc, &src_dxf, document::DxfVersion::AC1032)
            .expect("save synthetic dxf");
        let bin_dwg = tmp.join("BIN-SRC-01.dwg");
        save_cad_file_as_binary_dwg(&src_dxf, &bin_dwg).expect("save binary dwg");

        let dwg_bytes = std::fs::read(&bin_dwg).expect("read binary dwg");
        assert!(
            dwg_bytes.starts_with(b"AC10"),
            "expected AC10* binary DWG magic, got {:?}",
            &dwg_bytes[..dwg_bytes.len().min(8)]
        );

        let seed_p = tmp.join("seed140.pid");
        std::fs::write(&seed_p, build_synthetic_seed_pid_bytes()).unwrap();
        let out_dir = tmp.join("out_dual");
        let opts = ConvertOptions {
            plant: "P01".to_string(),
            seed_pid_path: Some(seed_p.to_string_lossy().into_owned()),
            verify_plot_pdf: true,
            ..Default::default()
        };
        let summary = convert_path_to_dir(&bin_dwg, &out_dir, &opts).expect("convert binary dwg");
        assert_eq!(summary.files_converted, 1);
        assert_eq!(summary.files_failed, 0);
        assert_eq!(summary.pid_files_written, 1);
        assert_eq!(summary.pdf_files_plotted, 1);
        assert_eq!(summary.variant_resolution.class_default_fallback, 0);

        let sh = &summary.sheets[0];
        let ver = sh.pid_verification.as_ref().expect("pid_verification");
        assert!(ver.is_cross_file_and_a_valid(), "{ver:?}");
        assert!(ver.is_b_plot_valid(), "{ver:?}");

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
