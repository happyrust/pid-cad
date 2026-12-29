//! S05 预检导出对话框（.pid + publish XML）。

use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use iced::widget::{
    button, checkbox, column, container, opaque, row, scrollable, stack, text, text_input, Space,
};
use iced::{alignment, font, Element, Fill, Length, Task};

use super::style::{
    action_button, bare_button, card_style, icon_tinted, input_style, modal_backdrop_style,
    mono_font, pid_tooltip, surface_style, ui_font, ButtonTone,
};
use super::{batch_convert, review, Message as ShellMessage, PidScreen};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::io::pid_convert::{
    filter_author_handles, summarize_author_review, AuthorReviewStats, CheckOutcome,
    ConvertOptions, SheetChecks,
};
use crate::pid::persist::PidAuthor;
use crate::pid::propagate::gate_save;
use crate::ui::style::pid_tokens::{ColorToken, NumberToken, PidTheme};
use crate::ui::wrap_bar::PosReport;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportScope {
    SingleTab(usize),
    Batch,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportSummary {
    /// Review artifacts never count as approved exports.
    pub review_only: bool,
    pub files_written: usize,
    pub pid_files: usize,
    pub pdf_files: usize,
    pub items_written: usize,
    pub relations_written: usize,
    pub strict_vendor_ok: bool,
    pub a_b_verified: bool,
    pub strict_checks: usize,
    pub plot_checks: usize,
    pub checks: Vec<(String, SheetChecks)>,
    pub skipped_items: usize,
    pub skipped_reasons: std::collections::BTreeMap<String, usize>,
    /// Actual files and SHA-256 values from the publisher, never a directory scan.
    pub artifacts: Vec<(PathBuf, String)>,
    pub inputs: Vec<(PathBuf, String)>,
    pub failure: Option<String>,
    pub elapsed_ms: u64,
    pub out_dir: String,
    pub notes: Vec<String>,
}

#[derive(Debug)]
pub struct State {
    pub open: bool,
    pub scope: ExportScope,
    target_tab: Option<u64>,
    job: u64,
    generation: u64,
    mapping_revision: u64,
    reviewed: BTreeMap<PathBuf, ReviewSnapshot>,
    pub out_dir: String,
    pub seed_path: String,
    pub write_pid: bool,
    pub write_xml: bool,
    pub write_pdf: bool,
    pub verify_ab: bool,
    pub running: bool,
    pub error: Option<String>,
    pub result: Option<Box<ExportSummary>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            open: false,
            scope: ExportScope::SingleTab(0),
            target_tab: None,
            job: 0,
            generation: 0,
            mapping_revision: 0,
            reviewed: BTreeMap::new(),
            out_dir: String::new(),
            seed_path: String::new(),
            write_pid: true,
            write_xml: true,
            write_pdf: false,
            verify_ab: true,
            running: false,
            error: None,
            result: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Close,
    OutDirChanged(String),
    SeedPathChanged(String),
    PickOutDir,
    PickSeedFile,
    ToggleWritePid(bool),
    ToggleWriteXml(bool),
    ToggleWritePdf(bool),
    ToggleVerifyAb(bool),
    LocateDuplicate,
    StartExport,
    StartExportValidOnly,
    #[cfg(not(target_arch = "wasm32"))]
    StartReviewCopies,
    #[cfg(not(target_arch = "wasm32"))]
    PickedOutDir(Option<PathBuf>),
    #[cfg(not(target_arch = "wasm32"))]
    PickedSeedFile(Option<PathBuf>),
    Finished(u64, Result<Box<ExportSummary>, String>),
    OpenOutDir,
}

fn send(msg: Message) -> AppMessage {
    AppMessage::PidShell(ShellMessage::ExportModal(msg))
}

pub(crate) fn open_for(app: &mut OpenCADStudio, scope: ExportScope) -> Task<AppMessage> {
    super::mapping::prepare_export(app, &scope);
    if app.pid_shell.export_modal.running || app.pid_shell.batch_convert.running {
        return Task::none();
    }
    let default_dir = if app.pid_shell.export_modal.out_dir.trim().is_empty() {
        Some(default_out_dir(app, &scope))
    } else {
        None
    };
    let mut fallback_seed: Option<String> = None;
    if app.pid_shell.export_modal.seed_path.trim().is_empty() {
        if let Ok(env_seed) = std::env::var("OCS_PID_SEED_ZIP") {
            if !env_seed.trim().is_empty() {
                fallback_seed = Some(env_seed);
            }
        }
        if fallback_seed.is_none() && !app.pid_shell.batch_convert.seed_pid_path.is_empty() {
            fallback_seed = Some(app.pid_shell.batch_convert.seed_pid_path.clone());
        }
        #[cfg(not(target_arch = "wasm32"))]
        if fallback_seed.is_none() {
            if let ExportScope::SingleTab(ti) = scope {
                if let Some(src) = app.pid_source(ti) {
                    fallback_seed = Some(src.to_string_lossy().into_owned());
                }
            }
        }
    }

    let mut reviewed = BTreeMap::new();
    let bc = &app.pid_shell.batch_convert;
    match scope {
        ExportScope::Batch => {
            for row in &bc.results {
                if let Some(i) = matching_tab(app, &row.path) {
                    reviewed.insert(row.path.clone(), ReviewSnapshot::new(app, i));
                }
            }
        }
        ExportScope::SingleTab(i) => {
            if let Some(tab) = app.tabs.get(i) {
                reviewed.insert(
                    tab.current_path.clone().unwrap_or_default(),
                    ReviewSnapshot::new(app, i),
                );
            }
        }
    }
    let modal = &mut app.pid_shell.export_modal;
    modal.generation = bc.generation;
    modal.mapping_revision = app.pid_shell.mapping.serial;
    modal.reviewed = reviewed;
    modal.open = true;
    modal.target_tab = match scope {
        ExportScope::SingleTab(i) => app.tabs.get(i).map(|t| t.id),
        ExportScope::Batch => None,
    };
    modal.scope = scope;
    modal.running = false;
    modal.error = None;
    modal.result = None;
    if let Some(dir) = default_dir {
        modal.out_dir = dir;
    }
    if let Some(seed) = fallback_seed {
        modal.seed_path = seed;
    }
    Task::none()
}

fn default_out_dir(app: &OpenCADStudio, scope: &ExportScope) -> String {
    match scope {
        ExportScope::Batch => {
            if !app.pid_shell.batch_convert.output_dir.trim().is_empty() {
                return app.pid_shell.batch_convert.output_dir.clone();
            }
            app.pid_shell
                .batch_convert
                .inputs
                .first()
                .and_then(|p| p.parent())
                .map(|p| p.join("pid-out").to_string_lossy().into_owned())
                .unwrap_or_else(|| "pid-out".to_owned())
        }
        ExportScope::SingleTab(ti) => app
            .tabs
            .get(*ti)
            .and_then(|t| t.current_path.as_ref())
            .and_then(|p| p.parent())
            .map(|p| p.join("pid-out").to_string_lossy().into_owned())
            .unwrap_or_else(|| "pid-out".to_owned()),
    }
}

/// A tab index can be recycled. Keep the identity and the same revision
/// checks used by background saves, including undo and block edits.
#[derive(Debug, PartialEq, Eq, Clone)]
struct Revision {
    tab: u64,
    revision: u64,
    geometry: u64,
    blocks: u64,
    dirty: bool,
    path: Option<PathBuf>,
}

impl Revision {
    fn capture(app: &OpenCADStudio, i: usize) -> Self {
        let t = &app.tabs[i];
        Self {
            tab: t.id,
            revision: t.edit_revision,
            geometry: t.scene.geometry_epoch,
            blocks: t.scene.block_epoch,
            dirty: t.dirty,
            path: t.current_path.clone(),
        }
    }
}

pub(super) fn matching_tab(app: &OpenCADStudio, path: &std::path::Path) -> Option<usize> {
    app.tabs
        .iter()
        .position(|t| !t.is_start && t.current_path.as_deref() == Some(path))
        .or_else(|| app.tab_showing(path))
}

#[derive(Clone)]
struct ReviewSnapshot {
    stamp: Revision,
    #[cfg(not(target_arch = "wasm32"))]
    source_hash: Option<String>,
    doc: Option<Arc<document::Document>>,
    authored: bool,
    error: Option<String>,
}

impl std::fmt::Debug for ReviewSnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReviewSnapshot")
            .field("stamp", &self.stamp)
            .finish_non_exhaustive()
    }
}

impl ReviewSnapshot {
    fn new(app: &OpenCADStudio, i: usize) -> Self {
        let t = &app.tabs[i];
        let source = batch_convert::review_source(app, i);
        let authored =
            source == Some(None) || crate::io::pid_convert::promote::is_reviewed(&t.scene.document);
        let use_memory = !matches!(source, Some(Some(_)));
        let doc = use_memory.then(|| Arc::new(t.scene.document.clone()));
        let mut error = gate_save(&t.scene.document).err().map(|e| {
            if e.code() == "TAG_TEXT_UNRESOLVED" {
                e.to_string()
            } else {
                format!("位号重号 · {e}")
            }
        });
        #[cfg(not(target_arch = "wasm32"))]
        if let (Some(path), Some(saved)) = (&t.current_path, &t.disk_fingerprint) {
            if crate::io::edit_lock::FileFingerprint::capture(path)
                .ok()
                .as_ref()
                != Some(saved)
            {
                error = Some("打开的图纸已换版，请重新打开并预检".into());
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        let source_hash = t.current_path.as_ref().and_then(|path| {
            if let Some(hash) = app.pid_shell.batch_convert.source_versions.get(path) {
                return Some(hash.clone());
            }
            // A standalone tab never entered the batch queue. Pin the disk
            // version now, separately from the possibly edited document.
            match crate::io::recovery::sha256_file(path) {
                Ok(hash) => Some(hash),
                Err(err) => {
                    error = Some(format!("无法核对源图纸，请重新打开并预检。{err}"));
                    None
                }
            }
        });
        if t.history.pending.is_some() {
            error = Some("图纸编辑尚未结束，请提交修改并重新预检".into());
        }
        Self {
            stamp: Revision::capture(app, i),
            #[cfg(not(target_arch = "wasm32"))]
            source_hash,
            doc,
            authored,
            error,
        }
    }

    fn valid(&self, app: &OpenCADStudio, i: usize) -> Result<(), String> {
        if self.stamp != Revision::capture(app, i) || app.tabs[i].history.pending.is_some() {
            return Err("图纸已编辑或换版，请重新预检".into());
        }
        if let Some(err) = &self.error {
            return Err(err.clone());
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
struct SelectedSheet {
    path: PathBuf,
    source_hash: String,
    review: Option<ReviewSnapshot>,
    mapped: Option<super::mapping::MappedDocument>,
}

impl SelectedSheet {
    #[cfg(not(target_arch = "wasm32"))]
    fn resolve(&self) -> Result<(document::Document, bool, String), String> {
        if let Some(snapshot) = &self.review {
            if let Some(doc) = &snapshot.doc {
                if crate::io::recovery::sha256_file(&self.path)? != self.source_hash {
                    return Err("源图纸已换版，请重新识别、预检。".into());
                }
                let digest = review_digest(doc)?;
                return Ok(((**doc).clone(), snapshot.authored, digest));
            }
        }
        if let Some(super::mapping::MappedDocument(mapped)) = &self.mapped {
            if crate::io::recovery::sha256_file(&self.path)? != self.source_hash {
                return Err("图纸已换版，请重新识别".into());
            }
            return Ok(((**mapped).clone(), true, review_digest(mapped)?));
        }
        let (doc, hash) = batch_convert::load_version(&self.path, Some(&self.source_hash))?;
        let authored = crate::io::pid_convert::promote::is_reviewed(&doc);
        Ok((doc, authored, hash))
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn review_digest(doc: &document::Document) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let bytes = crate::io::save_to_bytes(doc, "dxf", document::DxfVersion::AC1032)?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PreflightState {
    pub scope_desc: String,
    pub handover_block: Option<String>,
    pub strict_ok: bool,
    pub strict_detail: String,
    pub oid_aligned_count: usize,
    pub oid_detail: String,
    pub duplicate_tags: Vec<String>,
    pub duplicate_detail: String,
    pub can_export: bool,
    pub valid_batch_count: usize,
    pub can_export_valid_only: bool,
    pub exclusions: Vec<String>,
    selected: Vec<SelectedSheet>,
}

impl State {
    fn invalid_options(&self) -> Option<&'static str> {
        if self.out_dir.trim().is_empty() {
            Some("请先选择输出目录。")
        } else if self.write_pdf && !self.write_pid {
            Some("出图需要智能图纸，请勾选 .pid 并选择种子模板。")
        } else if !self.write_xml && !self.write_pid {
            Some("请至少选择智能图纸或 XML。")
        } else if self.write_pid && self.seed_path.trim().is_empty() {
            Some("请先选择种子模板，或取消勾选 .pid 后仅导出 XML。")
        } else {
            None
        }
    }
}

pub(crate) fn compute_preflight(app: &OpenCADStudio) -> PreflightState {
    preflight(app, false)
}

// Unedited comparison copies do not make duplicates eligible for delivery.
fn preflight(app: &OpenCADStudio, comparison: bool) -> PreflightState {
    let modal = &app.pid_shell.export_modal;
    // Selection here only controls technical exports. A handover always
    // resolves its own full project scope, including on a retry.
    #[cfg(not(target_arch = "wasm32"))]
    let handover_block =
        crate::io::pid_convert::package::check_handover_authority(&ConvertOptions::default().plant)
            .err();
    #[cfg(target_arch = "wasm32")]
    let handover_block = Some("Web 版本不支持本地交付。".into());
    match modal.scope {
        ExportScope::SingleTab(ti) => {
            let Some(tab) = app
                .tabs
                .get(ti)
                .filter(|t| !t.is_start && Some(t.id) == modal.target_tab)
            else {
                return PreflightState {
                    handover_block,
                    scope_desc: "当前没有可导出的打开图纸".to_owned(),
                    strict_ok: false,
                    strict_detail: "请先打开图纸后再导出".to_owned(),
                    oid_aligned_count: 0,
                    oid_detail: "0 / 0".to_owned(),
                    duplicate_tags: Vec::new(),
                    duplicate_detail: "无图纸".to_owned(),
                    can_export: false,
                    valid_batch_count: 0,
                    can_export_valid_only: false,
                    exclusions: Vec::new(),
                    selected: Vec::new(),
                };
            };
            let stale = modal
                .reviewed
                .values()
                .next()
                .and_then(|v| v.valid(app, ti).err())
                .or_else(|| {
                    (modal.mapping_revision != app.pid_shell.mapping.serial)
                        .then(|| "映射已变更，请重新预检".to_string())
                })
                .or_else(|| {
                    tab.current_path
                        .as_deref()
                        .and_then(|p| app.pid_shell.mapping.error(app, p))
                });
            let doc = &tab.scene.document;
            let name = tab
                .current_path
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .unwrap_or(&tab.tab_title);
            let rev: AuthorReviewStats = summarize_author_review(doc);
            let tb = review::read_title_block_from_doc(doc);
            let dwg_no = tb
                .drawing_number
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("（待按文件名推断）");
            let dup_handles = filter_author_handles(doc, "DUPLICATES");
            let mut dup_tags = Vec::new();
            for h in &dup_handles {
                if let Some(a) = PidAuthor::load(doc, *h) {
                    if !a.tag.is_empty() && !dup_tags.contains(&a.tag) {
                        dup_tags.push(a.tag);
                    }
                }
            }
            let gate_err = gate_save(doc).err();
            if let Some(message) = super::editor::flow::conflict(app, ti) {
                return PreflightState {
                    handover_block,
                    strict_detail: message.clone(),
                    duplicate_detail: message,
                    can_export: false,
                    ..Default::default()
                };
            }
            let has_dup = gate_err.is_some() || !dup_tags.is_empty();
            let obj_count = if rev.total_authored_symbols > 0 {
                rev.total_authored_symbols
            } else {
                doc.model_space_entities().count()
            };
            let duplicate_detail = if let Some(error) = gate_err
                .as_ref()
                .filter(|e| e.code() == "TAG_TEXT_UNRESOLVED")
            {
                error.to_string()
            } else if has_dup {
                let list = if dup_tags.is_empty() {
                    gate_err
                        .as_ref()
                        .map(|e| e.to_string())
                        .unwrap_or_else(|| "存在重复位号".to_owned())
                } else {
                    dup_tags.join("、")
                };
                format!("发现重复位号冲突：{list}（已阻断保存与导出）")
            } else {
                "同类型编码 0 处位号重复，位号唯一性检查通过".to_owned()
            };
            PreflightState {
                handover_block,
                scope_desc: format!("当前范围：{name}（单图导出）"),
                strict_ok: stale.is_none(),
                strict_detail: stale
                    .clone()
                    .or_else(|| {
                        tab.current_path
                            .as_deref()
                            .and_then(|path| app.pid_shell.mapping.warning(path))
                    })
                    .unwrap_or_else(|| format!("导出规范校验就绪 · 标题栏图号 {dwg_no}")),
                oid_aligned_count: obj_count,
                oid_detail: format!(
                    "{obj_count} / {obj_count} 个对象将在智能图纸与 XML 中保持唯一标识一致"
                ),
                duplicate_tags: dup_tags,
                duplicate_detail,
                can_export: !has_dup
                    && !modal.running
                    && modal.invalid_options().is_none()
                    && stale.is_none()
                    && !modal.reviewed.is_empty(),
                valid_batch_count: 0,
                can_export_valid_only: false,
                exclusions: Vec::new(),
                selected: Vec::new(),
            }
        }
        ExportScope::Batch => {
            let rows = &app.pid_shell.batch_convert.results;
            let total = rows.len();
            let mut dup_sheets = Vec::new();
            let bc = &app.pid_shell.batch_convert;
            let mut selected = Vec::new();
            let mut exclusions = Vec::new();
            let mut total_syms = 0;
            for row in rows {
                let snap = modal.reviewed.get(&row.path);
                let edited = snap.is_some_and(|v| v.doc.is_some() && v.authored);
                let reason = if let Some(err) = &row.error {
                    err.clone()
                } else if modal.mapping_revision != app.pid_shell.mapping.serial {
                    "映射已变更，请重新预检".into()
                } else if let Some(err) = app.pid_shell.mapping.error(app, &row.path) {
                    err
                } else if row.duplicate_count > 0 && !edited && !comparison {
                    dup_sheets.push(row.file_name.clone());
                    format!("{} 处重号", row.duplicate_count)
                } else if !row.strict_ok {
                    "图纸预检未通过".into()
                } else if modal.generation != bc.generation {
                    "批次已变更，请重新预检".into()
                } else if let Some(hash) = bc.source_versions.get(&row.path) {
                    let valid = match (snap, matching_tab(app, &row.path)) {
                        (Some(v), Some(i)) => v.valid(app, i),
                        (None, None) => Ok(()),
                        _ => Err("图纸标签已变更，请重新预检".into()),
                    };
                    if let Err(err) = valid {
                        if err.contains("重号") {
                            dup_sheets.push(row.file_name.clone());
                        }
                        err
                    } else {
                        selected.push(SelectedSheet {
                            path: row.path.clone(),
                            source_hash: hash.clone(),
                            review: snap.cloned(),
                            mapped: app
                                .pid_shell
                                .mapping
                                .snapshot(&row.path)
                                .map(super::mapping::MappedDocument),
                        });
                        total_syms += row.symbol_count;
                        continue;
                    }
                } else {
                    "缺少输入版本，请重新识别、预检".to_owned()
                };
                exclusions.push(format!("{} · {reason}", row.file_name));
            }
            let valid_batch_count = selected.len();
            let ready = valid_batch_count > 0
                && modal.invalid_options().is_none()
                && !bc.running
                && !modal.running;
            let has_dup = !dup_sheets.is_empty();
            let dup_detail = if has_dup {
                format!(
                    "{} 张图纸存在重号阻断：{}",
                    dup_sheets.len(),
                    dup_sheets.join("、")
                )
            } else if total == 0 || !exclusions.is_empty() {
                "未通过预检的图纸请逐项核对".to_owned()
            } else {
                format!("全部 {total} 张图纸 0 重号冲突，位号唯一性检查通过")
            };
            PreflightState {
                handover_block,
                scope_desc: format!("当前范围：批量转换 {total} 张图纸（批量导出）"),
                strict_ok: total > 0 && exclusions.is_empty(),
                strict_detail: {
                    let warned = rows
                        .iter()
                        .filter(|row| app.pid_shell.mapping.warning(&row.path).is_some())
                        .count();
                    let mut detail = format!(
                        "可导出 {valid_batch_count}/{total} 张图纸，排除 {} 张",
                        exclusions.len()
                    );
                    if warned > 0 {
                        detail.push_str(&format!(" · {warned} 张图纸有待补库元件"));
                    }
                    detail
                },
                oid_aligned_count: total_syms,
                oid_detail: format!("{total_syms} 个识别符号与管段将分配跨文件唯一对象标识"),
                duplicate_tags: dup_sheets,
                duplicate_detail: dup_detail,
                can_export: ready && exclusions.is_empty(),
                valid_batch_count,
                can_export_valid_only: ready && !exclusions.is_empty(),
                exclusions,
                selected,
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn start_export(app: &mut OpenCADStudio, valid_only: bool) -> Task<AppMessage> {
    export_with_scope(app, valid_only, false)
}

#[cfg(not(target_arch = "wasm32"))]
fn can_compare(app: &OpenCADStudio) -> bool {
    let modal = &app.pid_shell.export_modal;
    let bc = &app.pid_shell.batch_convert;
    modal.open
        && !modal.running
        && !bc.running
        && matches!(modal.scope, ExportScope::Batch)
        && modal.write_xml
        && modal.write_pid
        && modal.verify_ab
        && modal.reviewed.is_empty()
        && bc.prepared.as_ref().is_some_and(|plan| {
            bc.results.iter().all(|row| {
                plan.snapshots
                    .get(&row.path)
                    .is_some_and(|hash| bc.source_versions.get(&row.path) == Some(hash))
            })
        })
        && bc.results.iter().any(|r| r.duplicate_count > 0)
}

#[cfg(not(target_arch = "wasm32"))]
fn export_with_scope(
    app: &mut OpenCADStudio,
    valid_only: bool,
    comparison: bool,
) -> Task<AppMessage> {
    if comparison && !can_compare(app) {
        app.pid_shell.export_modal.error =
            Some("核对副本只适用于未编辑的分幅批次，请启用图纸、数据及回读检查。".into());
        return Task::none();
    }
    if app.pid_shell.export_modal.open && !app.pid_shell.export_modal.running {
        let scope = &app.pid_shell.export_modal.scope;
        if let Some(plan) = &app.pid_shell.batch_convert.prepared {
            let belongs = match scope {
                ExportScope::Batch => true,
                ExportScope::SingleTab(i) => app
                    .tabs
                    .get(*i)
                    .and_then(|t| t.current_path.as_ref())
                    .is_some_and(|p| plan.snapshots.contains_key(p)),
            };
            if belongs {
                if let Err(err) = plan.verify_sources() {
                    let modal = &mut app.pid_shell.export_modal;
                    modal.error = Some(err);
                    modal.result = None;
                    return Task::none();
                }
            }
        }
    }
    let pf = preflight(app, comparison);
    let modal = &mut app.pid_shell.export_modal;
    if !modal.open || modal.running {
        return Task::none();
    }
    modal.error = None;
    modal.result = None;
    if !(if valid_only {
        pf.can_export_valid_only
    } else {
        pf.can_export
    }) {
        modal.error = Some(
            modal
                .invalid_options()
                .map(str::to_owned)
                .or_else(|| pf.exclusions.first().cloned())
                .unwrap_or_else(|| {
                    if !pf.strict_ok {
                        pf.strict_detail.clone()
                    } else {
                        "当前范围未通过预检，请先处理异常图纸。".to_owned()
                    }
                }),
        );
        return Task::none();
    }
    let bc = &app.pid_shell.batch_convert;
    let mut out_dir = PathBuf::from(modal.out_dir.trim());
    if comparison {
        out_dir = out_dir.join("待核对副本-禁止交付");
        if out_dir.try_exists().unwrap_or(true) {
            modal.error = Some("核对副本目录已存在或不可访问，请另选新目录。".into());
            return Task::none();
        }
    }
    let write_xml = modal.write_xml;
    let verify_ab = modal.write_pid && modal.verify_ab;
    let opts = ConvertOptions {
        sym_library_dir: std::env::var("OCS_PID_SYM_DIR")
            .ok()
            .filter(|path| !path.trim().is_empty()),
        seed_pid_path: modal.write_pid.then(|| modal.seed_path.trim().to_owned()),
        external_props_path: (!bc.external_props_path.trim().is_empty())
            .then(|| bc.external_props_path.trim().to_owned()),
        class_map_path: (!bc.class_map_path.trim().is_empty())
            .then(|| bc.class_map_path.trim().to_owned()),
        verify_plot_pdf: modal.write_pdf,
        ..Default::default()
    };
    modal.job = modal.job.wrapping_add(1);
    let job = modal.job;
    modal.running = true;
    match modal.scope {
        ExportScope::SingleTab(i) => {
            let tab = &app.tabs[i];
            let source = batch_convert::review_source(app, i);
            let original = source
                .flatten()
                .zip(tab.current_path.as_ref())
                .map(|(hash, p)| (p.clone(), hash.to_owned()));
            let snapshot = app.pid_shell.export_modal.reviewed.values().next();
            let doc = snapshot.and_then(|snap| snap.doc.clone());
            let input_path = tab.current_path.clone();
            let expected = snapshot.and_then(|snap| snap.source_hash.clone());
            let edited = tab.dirty;
            let authored = source == Some(None)
                || crate::io::pid_convert::promote::is_reviewed(&tab.scene.document);
            let stem = original
                .as_ref()
                .and_then(|(path, _)| path.file_stem()?.to_str().map(str::to_owned))
                .or_else(|| {
                    review::read_title_block_from_doc(&tab.scene.document)
                        .drawing_number
                        .filter(|v| !v.trim().is_empty())
                })
                .or_else(|| {
                    tab.current_path
                        .as_ref()?
                        .file_stem()?
                        .to_str()
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| tab.tab_title.clone());
            Task::perform(
                async move {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        if let Some((path, hash)) = original {
                            let (doc, hash) = batch_convert::load_version(&path, Some(&hash))?;
                            let mut result = run_single_export(
                                doc,
                                &stem,
                                &out_dir,
                                &opts,
                                false,
                                write_xml,
                                verify_ab,
                                Some(crate::io::pid_convert::SourceGuard {
                                    path: &path,
                                    sha256: &hash,
                                }),
                            )?;
                            result.inputs.push((path, hash));
                            Ok(result)
                        } else {
                            let doc = doc.ok_or("图纸已关闭")?;
                            if let (Some(path), Some(hash)) = (&input_path, &expected) {
                                if crate::io::recovery::sha256_file(path)? != *hash {
                                    return Err("源图纸已换版，请重新识别、预检。".into());
                                }
                            }
                            let digest = review_digest(&doc)?;
                            let mut result = run_single_export(
                                (*doc).clone(),
                                &stem,
                                &out_dir,
                                &opts,
                                authored,
                                write_xml,
                                verify_ab,
                                input_path.as_deref().zip(expected.as_deref()).map(
                                    |(path, sha256)| crate::io::pid_convert::SourceGuard {
                                        path,
                                        sha256,
                                    },
                                ),
                            )?;
                            result
                                .inputs
                                .push((input_path.unwrap_or_else(|| PathBuf::from(&stem)), digest));
                            if edited {
                                result.notes.push("本次使用未保存的核对快照".into());
                            }
                            Ok(result)
                        }
                    }))
                    .unwrap_or_else(|_| Err("单图导出异常，未完成交付。".to_owned()))
                },
                move |res| send(Message::Finished(job, res.map(Box::new))),
            )
        }
        ExportScope::Batch => Task::perform(
            async move {
                if comparison {
                    let prepare = || -> Result<(), String> {
                        let parent = out_dir.parent().ok_or("未指定输出目录")?;
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                        std::fs::create_dir(&out_dir).map_err(|e| e.to_string())?;
                        crate::io::pid_convert::write_new_output(
                            &out_dir.join("仅供核对.txt"),
                            |file| {
                                std::fs::write(
                                    file,
                                    "此批次含未处理的重号。禁止交付，请先核对原图和位号。",
                                )
                                .map_err(|e| e.to_string())
                            },
                        )
                    };
                    prepare()?;
                }

                let mut summary =
                    run_batch_export(&pf.selected, &out_dir, &opts, write_xml, verify_ab)?;
                if comparison {
                    summary.review_only = true;
                    summary
                        .notes
                        .insert(0, "仅限核对，含未处理的重号，禁止交付。".into());
                }
                summary.notes.extend(
                    pf.exclusions
                        .into_iter()
                        .map(|reason| format!("已排除 {reason}")),
                );
                Ok(summary)
            },
            move |res| send(Message::Finished(job, res.map(Box::new))),
        ),
    }
}

pub(crate) fn update(app: &mut OpenCADStudio, message: Message) -> Task<AppMessage> {
    if app.pid_shell.export_modal.running && !matches!(message, Message::Finished(..)) {
        return Task::none();
    }
    match message {
        #[cfg(not(target_arch = "wasm32"))]
        Message::StartReviewCopies => export_with_scope(app, false, true),
        Message::Close => {
            if !app.pid_shell.export_modal.running {
                app.pid_shell.export_modal.open = false;
                app.pid_shell.export_modal.reviewed.clear();
            }
            Task::none()
        }
        Message::OutDirChanged(v) => {
            app.pid_shell.export_modal.out_dir = v;
            Task::none()
        }
        Message::SeedPathChanged(v) => {
            app.pid_shell.export_modal.seed_path = v;
            Task::none()
        }
        Message::ToggleWritePid(v) => {
            app.pid_shell.export_modal.write_pid = v;
            Task::none()
        }
        Message::ToggleWriteXml(v) => {
            app.pid_shell.export_modal.write_xml = v;
            Task::none()
        }
        Message::ToggleWritePdf(v) => {
            app.pid_shell.export_modal.write_pdf = v;
            Task::none()
        }
        Message::ToggleVerifyAb(v) => {
            app.pid_shell.export_modal.verify_ab = v;
            Task::none()
        }
        Message::PickOutDir => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .pick_folder()
                            .await
                            .map(|h| h.path().to_path_buf())
                    },
                    |picked| send(Message::PickedOutDir(picked)),
                );
            }
            #[cfg(target_arch = "wasm32")]
            Task::none()
        }
        Message::PickSeedFile => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .add_filter("SPPID 种子模板 (.pid / .zip)", &["pid", "zip"])
                            .pick_file()
                            .await
                            .map(|h| h.path().to_path_buf())
                    },
                    |picked| send(Message::PickedSeedFile(picked)),
                );
            }
            #[cfg(target_arch = "wasm32")]
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Message::PickedOutDir(path) => {
            if let Some(p) = path {
                app.pid_shell.export_modal.out_dir = p.to_string_lossy().into_owned();
            }
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Message::PickedSeedFile(path) => {
            if let Some(p) = path {
                app.pid_shell.export_modal.seed_path = p.to_string_lossy().into_owned();
            }
            Task::none()
        }
        Message::LocateDuplicate => {
            app.pid_shell.export_modal.reviewed.clear();
            let scope = app.pid_shell.export_modal.scope.clone();
            app.pid_shell.export_modal.open = false;
            match scope {
                ExportScope::SingleTab(ti) => {
                    if ti < app.tabs.len() && ti != app.active_tab {
                        let _ = app.update(AppMessage::TabSwitch(ti));
                        app.active_tab = ti;
                    }
                    let _ = app.show_pid_screen(PidScreen::Review);
                    review::select_duplicate_facet_and_first(app);
                    Task::none()
                }
                ExportScope::Batch => {
                    let _ = app.show_pid_screen(PidScreen::BatchConvert);
                    let bc = &mut app.pid_shell.batch_convert;
                    bc.facet = batch_convert::BatchFacet::All;
                    bc.search_query.clear();
                    if let Some(index) = bc
                        .results
                        .iter()
                        .position(|r| r.duplicate_count > 0 && r.error.is_none())
                    {
                        bc.locate_conflict = true;
                        return batch_convert::open_sheet_in_review(app, index);
                    }
                    Task::none()
                }
            }
        }
        Message::StartExport | Message::StartExportValidOnly => {
            #[cfg(target_arch = "wasm32")]
            {
                app.pid_shell.export_modal.error =
                    Some("Web 版本暂不支持本地目录批量写入 .pid 与 XML。".to_owned());
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            start_export(app, matches!(message, Message::StartExportValidOnly))
        }
        Message::Finished(job, res) => {
            if !app.pid_shell.export_modal.running || app.pid_shell.export_modal.job != job {
                return Task::none();
            }
            app.pid_shell.export_modal.running = false;
            match res {
                Ok(summary) => {
                    if let Some(err) = &summary.failure {
                        app.pid_shell.export_modal.error = Some(err.clone());
                        app.command_line.push_error(err);
                    }
                    if matches!(app.pid_shell.export_modal.scope, ExportScope::Batch)
                        && !summary.inputs.is_empty()
                    {
                        let files: Vec<_> = summary
                            .inputs
                            .iter()
                            .map(|(path, _)| path.clone())
                            .collect();
                        let bc = &mut app.pid_shell.batch_convert;
                        bc.recent_batches.retain(|r| r.files != files);
                        bc.recent_batches.insert(
                            0,
                            batch_convert::RecentBatchEntry {
                                label: if summary.review_only {
                                    format!("核对副本 · {} 张图纸", files.len())
                                } else {
                                    format!("技术导出 {} 张图纸 · 未获交付确认", files.len())
                                },
                                file_count: files.len(),
                                files,
                                output_dir: summary.out_dir.clone(),
                            },
                        );
                        bc.recent_batches.truncate(6);
                    }
                    app.command_line.push_output(&format!(
                        "本次写出 {} 个文件（.pid={}，PDF={}，对象={}）· 未获交付确认 -> {}",
                        summary.files_written,
                        summary.pid_files,
                        summary.pdf_files,
                        summary.items_written,
                        summary.out_dir
                    ));
                    app.pid_shell.export_modal.result = Some(summary);
                }
                Err(err) => {
                    app.pid_shell.export_modal.error = Some(err.clone());
                    app.command_line.push_error(&format!("预检导出失败：{err}"));
                }
            }
            Task::none()
        }
        Message::OpenOutDir => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let dir = app
                    .pid_shell
                    .export_modal
                    .result
                    .as_ref()
                    .map(|r| r.out_dir.as_str())
                    .unwrap_or(app.pid_shell.export_modal.out_dir.as_str())
                    .trim();
                if !dir.is_empty() {
                    let _ = open::that(dir);
                }
            }
            Task::none()
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl ExportSummary {
    fn record(&mut self, receipt: crate::io::pid_convert::SheetReceipt) {
        let report = receipt.report;
        self.artifacts
            .extend(receipt.files.into_iter().zip(receipt.sha256));
        self.files_written = self.artifacts.len();
        self.pid_files += usize::from(receipt.pid_written);
        self.pdf_files += usize::from(receipt.pdf_written);
        self.items_written += report.total_items_written;
        self.relations_written += report.total_relations_written;
        self.skipped_items += report.skipped_items.len();
        for item in report.skipped_items {
            *self.skipped_reasons.entry(item.reason).or_default() += 1;
        }
        self.strict_checks += usize::from(receipt.strict_checked);
        self.plot_checks += usize::from(receipt.plot_checked);
        self.strict_vendor_ok = self.strict_checks > 0;
        self.a_b_verified = self.plot_checks > 0 && self.plot_checks == self.pid_files;
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
fn run_single_export(
    mut doc: document::Document,
    stem: &str,
    out_dir: &Path,
    opts: &ConvertOptions,
    authored: bool,
    write_xml: bool,
    verify_ab: bool,
    source: Option<crate::io::pid_convert::SourceGuard<'_>>,
) -> Result<ExportSummary, String> {
    let started = Instant::now();
    if authored {
        let _ = crate::io::pid_convert::sync_author_after_edit(&mut doc);
    }
    let mut checks = SheetChecks::default();
    let result = crate::io::pid_convert::export_checked_document(
        &doc,
        stem,
        out_dir,
        opts,
        authored,
        write_xml,
        verify_ab,
        &mut checks,
        source,
    );
    let mut summary = ExportSummary {
        out_dir: out_dir.to_string_lossy().into_owned(),
        elapsed_ms: started.elapsed().as_millis() as u64,
        ..Default::default()
    };
    match result {
        Ok(receipt) => summary.record(receipt),
        Err(err) => return Err(format!("{err}\n{}", check_label(stem, &checks))),
    }
    summary.checks.push((stem.to_owned(), checks));
    Ok(summary)
}

#[cfg(not(target_arch = "wasm32"))]
fn run_batch_export(
    selected: &[SelectedSheet],
    out_dir: &Path,
    opts: &ConvertOptions,
    write_xml: bool,
    verify_ab: bool,
) -> Result<ExportSummary, String> {
    let started = Instant::now();
    let files: Vec<_> = selected.iter().map(|sheet| sheet.path.clone()).collect();
    let mut summary = ExportSummary {
        out_dir: out_dir.to_string_lossy().into_owned(),
        ..Default::default()
    };
    if let Err(err) = crate::io::pid_convert::check_targets(&files, out_dir, write_xml, opts) {
        summary.failure = Some(err);
        summary
            .notes
            .extend(files.iter().map(|p| format!("未执行 {}", p.display())));
        summary.elapsed_ms = started.elapsed().as_millis() as u64;
        return Ok(summary);
    }
    for (idx, sheet) in selected.iter().enumerate() {
        let path = &sheet.path;
        let mut checks = SheetChecks::default();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            sheet.resolve().and_then(|(mut doc, authored, digest)| {
                if authored {
                    crate::pid::propagate::gate_save(&doc).map_err(|e| e.to_string())?;
                    let _ = crate::io::pid_convert::sync_author_after_edit(&mut doc);
                }
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .ok_or("图纸文件名无效")?;
                crate::io::pid_convert::export_checked_document(
                    &doc,
                    stem,
                    out_dir,
                    opts,
                    authored,
                    write_xml,
                    verify_ab,
                    &mut checks,
                    Some(crate::io::pid_convert::SourceGuard {
                        path,
                        sha256: &sheet.source_hash,
                    }),
                )
                .map(|receipt| (receipt, digest))
            })
        }))
        .unwrap_or_else(|_| Err("图纸导出异常，未完成交付。".to_owned()));
        summary.checks.push((path.display().to_string(), checks));
        match result {
            Ok((receipt, digest)) => {
                summary.record(receipt);
                if let Some(snapshot) = sheet.review.as_ref().filter(|v| v.doc.is_some()) {
                    let state = if snapshot.stamp.dirty {
                        "未保存"
                    } else {
                        "已保存"
                    };
                    summary.notes.push(format!(
                        "{} · 核对快照（{state}）· 版本 {} · 源文件 SHA-256 {}",
                        path.display(),
                        snapshot.stamp.revision,
                        sheet.source_hash
                    ));
                }
                summary.inputs.push((path.clone(), digest));
            }
            Err(err) => {
                summary.failure = Some(format!("{} 导出失败 · {err}", path.display()));
                summary.strict_vendor_ok = false;
                summary.a_b_verified = false;
                summary.notes.extend(
                    files[idx + 1..]
                        .iter()
                        .map(|p| format!("未执行 {}", p.display())),
                );
                break;
            }
        }
    }
    summary.elapsed_ms = started.elapsed().as_millis() as u64;
    Ok(summary)
}

fn check_label(name: &str, checks: &SheetChecks) -> String {
    let label = |outcome| match outcome {
        CheckOutcome::Passed => "通过",
        CheckOutcome::Failed => "失败",
        CheckOutcome::NotRun => "未执行",
    };
    format!(
        "{name} · 规范校验：{} · 出图校验：{}",
        label(checks.strict_vendor),
        label(checks.plot)
    )
}

fn preflight_card<'a>(
    theme: PidTheme,
    title: String,
    detail: String,
    fg: ColorToken,
    bg: ColorToken,
    action: Option<Element<'a, AppMessage>>,
) -> Element<'a, AppMessage> {
    let radius = NumberToken::RadiusSm.value(theme);
    let mut line = row![column![
        text(title)
            .size(12.5)
            .font(ui_font(theme, font::Weight::Semibold))
            .color(fg.color(theme)),
        text(detail)
            .size(11.5)
            .font(ui_font(theme, font::Weight::Normal))
            .color(ColorToken::TextSecondary.color(theme)),
    ]
    .spacing(3)
    .width(Fill),]
    .spacing(12)
    .align_y(alignment::Vertical::Center);
    if let Some(btn) = action {
        line = line.push(btn);
    }
    container(line)
        .width(Fill)
        .padding([10, 12])
        .style(move |_| surface_style(theme, bg, Some(fg), radius))
        .into()
}

pub(crate) fn view(app: &OpenCADStudio) -> Option<Element<'_, AppMessage>> {
    let modal = &app.pid_shell.export_modal;
    if !modal.open {
        return None;
    }
    let theme = app.pid_shell.theme;
    let pf = compute_preflight(app);
    let radius = NumberToken::RadiusSm.value(theme);
    let md_radius = NumberToken::RadiusMd.value(theme);

    let header = container(
        row![
            column![
                text("预检并导出 .pid + XML")
                    .size(16)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.color(theme)),
                text(pf.scope_desc.clone())
                    .size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.color(theme)),
            ]
            .spacing(3),
            Space::new().width(Fill),
            pid_tooltip(
                theme,
                button(icon_tinted(
                    include_bytes!("../../../assets/icons/ui/close.svg"),
                    14.0,
                    theme,
                    ColorToken::TextSecondary,
                ))
                .padding(6)
                .style(bare_button)
                .on_press_maybe((!modal.running).then(|| send(Message::Close))),
                if modal.running {
                    "导出进行中，请等待写出完成后再关闭"
                } else {
                    "关闭导出对话框（Esc）"
                },
                iced::widget::tooltip::Position::Bottom,
            ),
        ]
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([16, 20])
    .style(move |_| surface_style(theme, ColorToken::BgPanel, Some(ColorToken::Border), 0.0));

    let dup_card = if pf.duplicate_tags.is_empty() {
        preflight_card(
            theme,
            "位号查重：通过".to_owned(),
            pf.duplicate_detail.clone(),
            ColorToken::Success,
            ColorToken::SuccessSoft,
            None,
        )
    } else {
        preflight_card(
            theme,
            format!("位号查重：阻断（{} 处冲突）", pf.duplicate_tags.len()),
            pf.duplicate_detail.clone(),
            ColorToken::Danger,
            ColorToken::DangerSoft,
            Some(pid_tooltip(
                theme,
                action_button(
                    theme,
                    "定位修复",
                    None,
                    ButtonTone::Danger,
                    (!modal.running).then(|| send(Message::LocateDuplicate)),
                ),
                "跳转定位到冲突位号所在画布位置",
                iced::widget::tooltip::Position::Top,
            )),
        )
    };
    #[cfg(not(target_arch = "wasm32"))]
    let dup_card: Element<'_, AppMessage> = if can_compare(app) && !pf.duplicate_tags.is_empty() {
        column![
            dup_card,
            row![
                text("保留重号，仅供核对，禁止交付")
                    .size(12)
                    .color(ColorToken::Danger.color(theme))
                    .width(Fill),
                action_button(
                    theme,
                    "生成核对副本",
                    None,
                    ButtonTone::Secondary,
                    Some(send(Message::StartReviewCopies))
                )
            ]
            .spacing(8)
            .align_y(alignment::Vertical::Center)
        ]
        .spacing(6)
        .into()
    } else {
        dup_card
    };

    let mut body = column![
        text(if pf.handover_block.is_some() {
            "技术导出预检 · 跨版身份未核实，禁止交付"
        } else {
            "技术导出预检 · 正式交付须另行核验"
        })
        .size(12)
        .font(ui_font(theme, font::Weight::Semibold))
        .color(ColorToken::TextSecondary.color(theme)),
        preflight_card(
            theme,
            if pf.strict_ok {
                "图纸预检：就绪".to_owned()
            } else {
                "导出数据结构预检：待就绪".to_owned()
            },
            pf.strict_detail,
            if pf.strict_ok {
                ColorToken::Success
            } else {
                ColorToken::Amber
            },
            if pf.strict_ok {
                ColorToken::SuccessSoft
            } else {
                ColorToken::AmberSoft
            },
            None,
        ),
        preflight_card(
            theme,
            "对象唯一标识对齐：就绪".to_owned(),
            pf.oid_detail,
            ColorToken::Success,
            ColorToken::SuccessSoft,
            None,
        ),
        dup_card,
        text(
            "① XML 样本对照 · 未执行　② 打开智能图纸 · SPPID 未验证　③ 发布结果比对 · SPPID 未验证"
        )
        .size(11.5)
        .font(ui_font(theme, font::Weight::Normal))
        .color(ColorToken::TextSecondary.color(theme)),
        text("输出目录与产物选项")
            .size(12)
            .font(ui_font(theme, font::Weight::Semibold))
            .color(ColorToken::TextSecondary.color(theme)),
        row![
            text_input("导出目标目录…", &modal.out_dir)
                .size(12)
                .font(mono_font(theme, font::Weight::Normal))
                .padding([7, 10])
                .style(move |g, s| input_style(theme, g, s))
                .on_input(|v| send(Message::OutDirChanged(v))),
            action_button(
                theme,
                "浏览目录",
                Some(include_bytes!("../../../assets/icons/ui/folder_open.svg")),
                ButtonTone::Secondary,
                (!modal.running).then(|| send(Message::PickOutDir)),
            ),
        ]
        .spacing(8)
        .align_y(alignment::Vertical::Center),
        row![
            text_input(
                "种子 .pid 模板路径（写二进制 .pid 时需指定，可选 .zip 或 .pid）",
                &modal.seed_path
            )
            .size(12)
            .font(mono_font(theme, font::Weight::Normal))
            .padding([7, 10])
            .style(move |g, s| input_style(theme, g, s))
            .on_input(|v| send(Message::SeedPathChanged(v))),
            action_button(
                theme,
                "选择模板",
                None,
                ButtonTone::Secondary,
                (!modal.running).then(|| send(Message::PickSeedFile)),
            ),
        ]
        .spacing(8)
        .align_y(alignment::Vertical::Center),
        container(
            column![
                checkbox(modal.write_pid)
                    .label("写出智能图纸文件（.pid）")
                    .size(15)
                    .text_size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .on_toggle(|v| send(Message::ToggleWritePid(v))),
                checkbox(modal.write_xml)
                    .label("写出配套属性与结构 XML")
                    .size(15)
                    .text_size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .on_toggle(|v| send(Message::ToggleWriteXml(v))),
                checkbox(modal.write_pdf)
                    .label("同步导出对照 PDF")
                    .size(15)
                    .text_size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .on_toggle(|v| send(Message::ToggleWritePdf(v))),
                checkbox(modal.verify_ab)
                    .label("发布前执行重读与出图校验")
                    .size(15)
                    .text_size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .on_toggle(|v| send(Message::ToggleVerifyAb(v))),
            ]
            .spacing(8),
        )
        .width(Fill)
        .padding([10, 12])
        .style(move |_| surface_style(
            theme,
            ColorToken::BgRaised,
            Some(ColorToken::Border),
            radius
        )),
    ]
    .spacing(10);

    for snap in modal
        .reviewed
        .values()
        .filter(|v| v.doc.is_some() && v.stamp.dirty)
    {
        let name = snap
            .stamp
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .unwrap_or_default()
            .to_string_lossy();
        body = body.push(
            text(format!("{name} · 使用未保存的核对快照，源文件保持不变"))
                .size(12)
                .color(ColorToken::Amber.color(theme)),
        );
    }
    if !pf.exclusions.is_empty() {
        body = body.push(
            text(format!(
                "已排除 {} 张图纸\n{}",
                pf.exclusions.len(),
                pf.exclusions.join("\n")
            ))
            .size(12)
            .font(ui_font(theme, font::Weight::Normal))
            .color(ColorToken::Amber.color(theme)),
        );
    }
    if let Some(ref err) = modal.error {
        let err = err.replace("StrictVendor", "导出规范校验");
        body = body.push(
            container(
                text(format!("导出失败：{err}"))
                    .size(12)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::Danger.color(theme)),
            )
            .width(Fill)
            .padding([10, 12])
            .style(move |_| card_style(theme, ColorToken::DangerSoft, ColorToken::Danger)),
        );
    }

    if let Some(ref sum) = modal.result {
        if sum.review_only {
            body = body.push(
                text("仅供核对 · 含未处理重号，禁止交付")
                    .size(13)
                    .color(ColorToken::Danger.color(theme)),
            );
        }

        let (status, color, soft) = if sum.review_only && sum.failure.is_none() {
            ("核对副本已生成", ColorToken::Amber, ColorToken::AmberSoft)
        } else if sum.failure.is_some() {
            ("导出中止", ColorToken::Danger, ColorToken::DangerSoft)
        } else {
            (
                "技术导出成功 · 未获交付确认",
                ColorToken::Success,
                ColorToken::SuccessSoft,
            )
        };
        let checks = |count| {
            if count > 0 {
                format!("通过 {count} 次")
            } else {
                "未执行".to_owned()
            }
        };
        let mut summary_col = column![
            text(format!(
                "{status} · 共写出 {} 个文件（耗时 {} ms）",
                sum.files_written, sum.elapsed_ms
            ))
            .size(12.5)
            .font(ui_font(theme, font::Weight::Semibold))
            .color(color.color(theme)),
            text(format!(
                "已写 {} 个对象 / {} 个关系 · 未写 {} 项 · .pid {} 份 · PDF {} 份",
                sum.items_written,
                sum.relations_written,
                sum.skipped_items,
                sum.pid_files,
                sum.pdf_files
            ))
            .size(11.5)
            .font(ui_font(theme, font::Weight::Normal))
            .color(ColorToken::TextSecondary.color(theme)),
            text(format!(
                "{} · 规范校验：{} · 出图校验：{}",
                if sum.review_only {
                    "核对副本"
                } else {
                    "已导出图纸"
                },
                checks(sum.strict_checks),
                checks(sum.plot_checks)
            ))
            .size(11.5)
            .font(ui_font(theme, font::Weight::Normal))
            .color(ColorToken::TextSecondary.color(theme)),
        ]
        .spacing(6);
        for (drawing, checks) in &sum.checks {
            summary_col = summary_col.push(
                text(check_label(drawing, checks))
                    .size(11)
                    .color(ColorToken::TextSecondary.color(theme)),
            );
        }
        for (reason, count) in &sum.skipped_reasons {
            summary_col = summary_col.push(
                text(format!("未写 {count} 项 · {reason}"))
                    .size(11.5)
                    .color(ColorToken::Amber.color(theme)),
            );
        }
        for (path, digest) in &sum.inputs {
            summary_col = summary_col.push(
                text(format!("输入图纸 · {} · SHA-256 {digest}", path.display()))
                    .size(11)
                    .color(ColorToken::TextSecondary.color(theme)),
            );
        }
        for (path, digest) in &sum.artifacts {
            summary_col = summary_col.push(
                text(format!("{} · SHA-256 {digest}", path.display()))
                    .size(11)
                    .color(ColorToken::TextSecondary.color(theme)),
            );
        }
        if !sum.notes.is_empty() {
            summary_col = summary_col.push(
                text(sum.notes.join("；"))
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::Amber.color(theme)),
            );
        }
        summary_col = summary_col.push(row![
            Space::new().width(Fill),
            action_button(
                theme,
                "打开输出目录",
                Some(include_bytes!("../../../assets/icons/ui/folder_open.svg")),
                ButtonTone::Secondary,
                Some(send(Message::OpenOutDir)),
            ),
        ]);
        body = body.push(
            container(summary_col)
                .width(Fill)
                .padding([10, 12])
                .style(move |_| card_style(theme, soft, color)),
        );
    }

    let hint_text = if modal.running {
        "正在执行预检与写出产物，请稍候…".to_owned()
    } else if let Some(error) = modal.invalid_options() {
        error.to_owned()
    } else if pf.can_export_valid_only {
        format!(
            "排除 {} 张异常图，可导出 {} 张",
            pf.exclusions.len(),
            pf.valid_batch_count
        )
    } else if !pf.duplicate_tags.is_empty() {
        "请先定位并修复重号冲突。".to_owned()
    } else if !pf.can_export {
        "没有通过预检的图纸，请修复后重新识别。".to_owned()
    } else {
        "导出时将校验本轮成果，保留已有文件。".to_owned()
    };
    let hint_color = if !pf.duplicate_tags.is_empty() {
        ColorToken::Danger
    } else {
        ColorToken::TextMuted
    };

    let mut footer_row = row![
        text(hint_text.clone())
            .size(11.5)
            .font(ui_font(theme, font::Weight::Normal))
            .color(hint_color.color(theme))
            .width(Fill),
        action_button(
            theme,
            "关闭",
            None,
            ButtonTone::Secondary,
            (!modal.running).then(|| send(Message::Close)),
        ),
    ]
    .spacing(10)
    .align_y(alignment::Vertical::Center);

    if pf.can_export_valid_only {
        footer_row = footer_row
            .push(pid_tooltip(
                theme,
                action_button(
                    theme,
                    "返回核对剩余异常图",
                    None,
                    ButtonTone::Secondary,
                    (!modal.running).then(|| send(Message::LocateDuplicate)),
                ),
                "关闭弹窗并直接定位到第一张存在冲突的图纸",
                iced::widget::tooltip::Position::Top,
            ))
            .push(pid_tooltip(
                theme,
                action_button(
                    theme,
                    format!("仅导出已通过的 {} 张图纸", pf.valid_batch_count),
                    Some(include_bytes!("../../../assets/icons/ui/file_export.svg")),
                    ButtonTone::Primary,
                    (!modal.running).then(|| send(Message::StartExportValidOnly)),
                ),
                "跳过未过检图纸，先行导出已通过预检的结果",
                iced::widget::tooltip::Position::Top,
            ));
    } else {
        let start_label = if modal.running {
            "正在导出…".to_owned()
        } else if !pf.duplicate_tags.is_empty() {
            "开始导出（已阻断）".to_owned()
        } else {
            "开始导出".to_owned()
        };
        footer_row = footer_row.push(pid_tooltip(
            theme,
            action_button(
                theme,
                start_label,
                Some(include_bytes!("../../../assets/icons/ui/file_export.svg")),
                if pf.can_export && !modal.running {
                    ButtonTone::Primary
                } else {
                    ButtonTone::Subtle
                },
                (pf.can_export && !modal.running).then(|| send(Message::StartExport)),
            ),
            if pf.can_export && !modal.running {
                "开始导出 · 写出所选文件".to_owned()
            } else {
                hint_text
            },
            iced::widget::tooltip::Position::Top,
        ));
    }

    let footer = container(footer_row)
        .width(Fill)
        .padding([12, 20])
        .style(move |_| surface_style(theme, ColorToken::BgPanel, Some(ColorToken::Border), 0.0));

    let card = container(
        column![
            header,
            scrollable(container(body).width(Fill).padding(20)).height(Length::Fixed(560.0)),
            footer,
        ]
        .width(Fill),
    )
    .width(Length::Fixed(640.0))
    .style(move |_| {
        surface_style(
            theme,
            ColorToken::BgPanel,
            Some(ColorToken::BorderStrong),
            md_radius,
        )
    });

    let overlay = container(
        stack![
            button(Space::new().width(Fill).height(Fill))
                .padding(0)
                .style(bare_button)
                .on_press_maybe((!modal.running).then(|| send(Message::Close))),
            container(card)
                .width(Fill)
                .height(Fill)
                .center_x(Fill)
                .center_y(Fill)
                .padding(24),
        ]
        .width(Fill)
        .height(Fill),
    )
    .width(Fill)
    .height(Fill)
    .style(move |_| modal_backdrop_style(theme));

    Some(PosReport::owned("PID_SHELL:export_modal".to_owned(), opaque(overlay)).into())
}
