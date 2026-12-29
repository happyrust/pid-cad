//! DWG/DXF-to-Smart-P&ID conversion and SPPID class/tag/publish bridging (`L3` + `L4`).
//!
//! Kept in its own module tree (`src/io/pid_convert/`) so recognition mapping,
//! tag pairing, and publish conversion evolve independently without colliding
//! with `src/io/pid/` or `src/io/pid_legend/`.

pub mod bom;
pub mod cause_effect;
pub mod class_map;
#[cfg(not(target_arch = "wasm32"))]
mod delivery;
pub mod delivery_identity;
pub mod diff;
pub mod drawing_index;
pub mod drc;
pub mod equipment;
mod equipment_recovery;
pub mod export;
pub mod external_props;
pub mod find;
pub mod hazop;
mod inline_marks;
pub mod insulation;
pub mod io_list;
pub mod isolate;
#[cfg(not(target_arch = "wasm32"))]
pub mod layout_audit;
pub mod line_list;
pub mod loops;
#[cfg(not(target_arch = "wasm32"))]
mod loose;
pub mod mapping;
#[cfg(not(target_arch = "wasm32"))]
mod native_identity;
pub mod nozzle;
pub mod opc;
pub mod package;
pub mod promote;
pub mod recognize;
pub mod relief;
pub mod renumber;
#[cfg(not(target_arch = "wasm32"))]
mod sheet_layout;
#[cfg(not(target_arch = "wasm32"))]
pub mod sheet_split;
pub mod spec_check;
pub mod specialty;
pub mod tie_in;
pub mod trace;
pub mod utility;
pub mod valve_mto;
#[cfg(not(target_arch = "wasm32"))]
mod working;
#[cfg(not(target_arch = "wasm32"))]
pub use working::{export_author_copy, export_working_copy};
mod valve_notes;
pub mod valve_properties;
mod valve_recovery;

pub use cause_effect::{
    analyze_pid_cause_effect, cause_effect_row_matches_query, format_pid_cause_effect_delimited,
    parse_sis_tag_prefix_and_loop, CauseTriggerKind, InterlockStatus, PidCauseEffectReport,
    PidCauseEffectRow, PidCauseEffectSummary, CAUSE_EFFECT_CSV_HEADERS,
};
#[cfg(not(target_arch = "wasm32"))]
pub use cause_effect::{extract_cause_effect_from_path, write_pid_cause_effect_file};
pub use diff::{
    diff_pid_documents, format_pid_diff_delimited, DiffFieldChange, DiffKind, PidDiffItem,
    PidDiffReport, PidDiffSummary, DIFF_CSV_HEADERS,
};
pub use drawing_index::{
    analyze_pid_drawing_index, drawing_index_matches_query, format_pid_drawing_index_delimited,
    DrawingIndexStatus, PidDrawingIndexReport, PidDrawingIndexRow, PidDrawingIndexSummary,
    DRAWING_INDEX_CSV_HEADERS,
};
pub use equipment::{
    analyze_pid_equipment_schedule, classify_equipment_category, equipment_row_matches_query,
    format_pid_equipment_delimited, EquipmentCategory, EquipmentTagStatus, PidEquipmentReport,
    PidEquipmentRow, PidEquipmentSummary, EQUIPMENT_CSV_HEADERS,
};
#[cfg(not(target_arch = "wasm32"))]
pub use equipment::{extract_equipment_from_path, write_pid_equipment_file};
pub use insulation::{
    analyze_pid_insulation, format_pid_insulation_delimited, insulated_line_matches_query,
    parse_insulation_spec, InsulationAuditStatus, InsulationCategory, ParsedInsulationSpec,
    PidInsulatedLineRow, PidInsulationReport, PidInsulationRollupRow, PidInsulationSummary,
    INSULATION_CSV_HEADERS,
};
#[cfg(not(target_arch = "wasm32"))]
pub use insulation::{extract_insulation_from_path, write_pid_insulation_file};
pub use io_list::{
    analyze_pid_io_list, format_pid_io_list_delimited, io_item_matches_query, ControlSystemKind,
    IoChannelKind, MountStatus, PidIoItemRow, PidIoListReport, PidIoSummary, IO_LIST_CSV_HEADERS,
};
#[cfg(not(target_arch = "wasm32"))]
pub use io_list::{extract_io_list_from_path, write_pid_io_list_file};
pub use line_list::{
    analyze_pid_line_list, format_pid_line_list_delimited, pipeline_row_matches_query,
    LineTerminationStatus, PidLineListReport, PidLineListSummary, PidPipelineRow,
    LINE_LIST_CSV_HEADERS,
};
#[cfg(not(target_arch = "wasm32"))]
pub use line_list::{extract_lines_from_path, write_pid_line_list_file};
pub use relief::{
    analyze_pid_relief_devices, classify_relief_device_type, format_pid_relief_delimited,
    relief_row_matches_query, PidReliefDeviceRow, PidReliefReport, PidReliefSummary,
    ReliefComplianceStatus, ReliefDestinationKind, ReliefDeviceType, RELIEF_CSV_HEADERS,
};
#[cfg(not(target_arch = "wasm32"))]
pub use relief::{extract_relief_from_path, write_pid_relief_file};
pub use specialty::{
    analyze_pid_specialty_items, classify_specialty_component, format_pid_specialty_delimited,
    PidSpecialtyItem, PidSpecialtyReport, PidSpecialtyRollupRow, PidSpecialtySummary,
    SpecialtyCategory, SpecialtySubtype, SPECIALTY_CSV_HEADERS,
};
pub use tie_in::{
    analyze_pid_tie_ins, format_pid_tie_in_delimited, is_explicit_tie_in_text,
    tie_in_row_matches_query, PidTieInReport, PidTieInRow, PidTieInSummary,
    TieInIsolationReadiness, TieInSourceKind, TIE_IN_CSV_HEADERS,
};
#[cfg(not(target_arch = "wasm32"))]
pub use tie_in::{extract_tie_ins_from_path, write_pid_tie_in_file};

#[cfg(not(target_arch = "wasm32"))]
pub use specialty::{extract_specialties_from_path, write_pid_specialty_file};

#[cfg(not(target_arch = "wasm32"))]
pub use drawing_index::{extract_drawing_index_from_path, write_pid_drawing_index_file};
pub use hazop::{
    analyze_pid_hazop_nodes, format_pid_hazop_delimited, hazop_node_matches_query,
    HazopSafeguardStatus, PidHazopNode, PidHazopReport, PidHazopSummary, HAZOP_CSV_HEADERS,
};
pub use nozzle::{
    analyze_pid_equipment_nozzles, format_pid_nozzle_delimited, nozzle_matches_equipment,
    NozzleOrientation, NozzleStatus, PidNozzleItem, PidNozzleReport, PidNozzleSummary,
    NOZZLE_CSV_HEADERS,
};

#[cfg(not(target_arch = "wasm32"))]
pub use nozzle::{extract_nozzles_from_path, write_pid_nozzle_file};
pub use utility::{
    analyze_pid_utilities_and_interfaces, classify_fluid_service, format_pid_utility_delimited,
    FluidCategory, PidBatteryLimitInterface, PidServiceSummaryRow, PidUtilityReport,
    PidUtilitySummary, UTILITY_CSV_HEADERS,
};
pub use valve_mto::{
    analyze_pid_valve_mto, classify_valve_role_and_subtype, format_pid_valve_delimited,
    PidValveItem, PidValveMtoRow, PidValveReport, PidValveSummary, ValveCategory, ValveSubtype,
    VALVE_CSV_HEADERS,
};

#[cfg(not(target_arch = "wasm32"))]
pub use valve_mto::{extract_valves_from_path, write_pid_valve_file};

#[cfg(not(target_arch = "wasm32"))]
pub use utility::{extract_utilities_from_path, write_pid_utility_file};

#[cfg(not(target_arch = "wasm32"))]
pub use hazop::{extract_hazop_from_path, write_pid_hazop_file};
pub use loops::{
    analyze_pid_loops, format_pid_loops_delimited, loop_matches_query, parse_isa_instrument_tag,
    IsaLoopRole, LoopStatus, ParsedIsaTag, PidInstrumentLoop, PidLoopMember, PidLoopReport,
    PidLoopSummary, LOOP_CSV_HEADERS,
};

#[cfg(not(target_arch = "wasm32"))]
pub use renumber::write_pid_renumber_file;
pub use renumber::{
    format_pid_renumber_delimited, plan_or_apply_sheet_renumber, PidRenumberConflict,
    PidRenumberItem, PidRenumberReport, PidRenumberSummary, RenumberOptions, SheetRenumberOutcome,
    RENUMBER_CSV_HEADERS,
};

#[cfg(not(target_arch = "wasm32"))]
pub use package::{export_handover_package_from_path, export_handover_package_from_sheets};
pub use package::{
    HandoverFileEntry, HandoverManifest, HandoverSheetDrcEntry, PackageOptions, PackageSheetInput,
};

#[cfg(not(target_arch = "wasm32"))]
pub use spec_check::write_pid_spec_file;
pub use spec_check::{
    audit_pid_spec_consistency, format_pid_spec_delimited, PidSpecFinding, PidSpecReport,
    PidSpecSummary, SpecFindingKind, SPEC_CSV_HEADERS,
};

#[cfg(not(target_arch = "wasm32"))]
pub use loops::{extract_loops_from_batch_dir, extract_loops_from_receipt, write_pid_loops_file};

#[cfg(not(target_arch = "wasm32"))]
pub use isolate::write_pid_isolation_file;
pub use isolate::{
    format_pid_isolation_delimited, solve_pid_isolation_by_query, solve_pid_isolation_from_handles,
    IsolationHazardKind, PidIsolationHazard, PidIsolationReport, PidIsolationSummary,
    PidIsolationValve, ISOLATION_CSV_HEADERS,
};

#[cfg(not(target_arch = "wasm32"))]
pub use diff::{diff_pid_files, write_pid_diff_file};

pub use trace::{
    trace_shortest_path_by_query, trace_subnet_by_query, trace_subnet_from_handles, TraceMode,
    TraceNodeKind, TraceReport, TraceStep,
};

pub use find::{match_query_rank, search_pid_entities, PidFindHit, PidFindKind};

#[cfg(not(target_arch = "wasm32"))]
pub use layout_audit::{audit_sheet_layout, SheetLayoutAudit, SourceGraphic};
#[cfg(not(target_arch = "wasm32"))]
pub use loose::LooseCensus;

pub use drc::{audit_sheet_drc, DrcFinding, DrcKind, DrcSeverity, DrcSummary, SheetDrcReport};

#[cfg(not(target_arch = "wasm32"))]
pub use bom::{extract_bom_from_batch_dir, extract_bom_from_receipt, write_bom_schedule_file};
pub use bom::{
    extract_bom_from_documents, format_bom_delimited, format_bom_json, ingest_data_xml_into_bom,
    BomScheduleReport, BomScheduleRow, BomScheduleSummary, BomSheetInput, BOM_CSV_HEADERS,
};

pub use opc::{
    analyze_open_sheets_opc, OpcConnectorItem, OpcPeerRef, OpcSheetInput, OpcStatus,
    WorkspaceOpcReport,
};

#[cfg(not(target_arch = "wasm32"))]
pub use promote::save_author_document_to_dual;
pub use promote::{
    accept_author_handles, deduplicate_author_tags, expand_author_member_handles,
    filter_author_handles, has_native_pid_semantics, promote_semantics_to_author,
    promote_sheet_to_author, reject_author_handles, resolve_owning_author_handles,
    sppid_class_to_author_type, summarize_author_review, sync_author_after_edit,
    sync_paired_canvas_tag_texts, AuthorReviewStats, AuthorSyncReport, PromoteReport,
};

pub use class_map::{
    audit_document_blocks, default_legend_class_map, BlockAuditSummary, BlockMatchKind,
    BlockOverrideRule, BlockResolution, IgnoreReason, LegendClassMap, LegendMapRules, MappedBlock,
};
#[cfg(not(target_arch = "wasm32"))]
pub use delivery::{
    check_sheet_names, check_targets, export_preview_bundle, export_selected_document,
    preflight_conversion_files, save_authored_files, write_new_output, SheetReceipt,
};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use delivery::{
    export_checked_document, load_version_checked, prepare_preview_bundle, SourceGuard,
};
#[cfg(not(target_arch = "wasm32"))]
pub use export::{
    convert_document_to_dual, convert_path_to_dir, export_author_document_to_dir,
    export_document_to_dir, save_cad_file_as_binary_dwg, verify_batch_dir_strict,
    verify_dual_bundle, verify_published_xml_pair, DualConvertBundle,
};
pub use export::{
    convert_document_to_publish, pair_cross_sheet_connectors, BatchConvertSummary, CheckOutcome,
    ConvertOptions, ConvertSheetReport, CrossSheetOpcPair, CrossSheetOpcReport, DeadEndAttribution,
    DualVerifyReport, OffpageConnectorEntry, PipeNetworkCensus, SheetChecks,
};
#[cfg(not(target_arch = "wasm32"))]
pub use external_props::load_external_property_table;
pub use external_props::{
    apply_external_properties_to_drawing, normalize_lookup_key, parse_external_property_delimited,
    parse_external_property_json, ExternalItemRecord, ExternalPropertyTable, ExternalPropsReport,
};
pub use recognize::{
    recognise_sppid_sheet, ConfidenceSummary, ConfidenceThresholds, ConfidenceTier,
    ConvertedSymbol, PipeLabelHit, PipeSegmentHit, RangeTagHit, SheetRecognition, TitleBlockInfo,
};
