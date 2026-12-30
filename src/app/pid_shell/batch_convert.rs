//! 入口一：批量转换（S01 空态与拖放导入 · S02 转换结果与分面表 · S02b 外置表干跑预览）。

use crate::app::pid_shell::appearance::InterfaceColor;
#[cfg(not(target_arch = "wasm32"))]
use crate::io::pid_convert::load_version_checked;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use iced::widget::{
    button, checkbox, column, container, opaque, row, scrollable, stack, text, text_input, Space,
};
use iced::{alignment, font, Element, Fill, Length, Task};

use super::style::{
    action_button, badge, bare_button, card_style, icon_tinted, input_style, kpi_card,
    modal_backdrop_style, mono_font, pid_tooltip, surface_style, ui_font, ButtonTone,
};
use super::{export_modal, Message as ShellMessage, PidScreen};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::io::pid_convert::{
    convert_document_to_publish, default_legend_class_map, normalize_lookup_key,
    recognise_sppid_sheet, ConfidenceThresholds, ConvertOptions,
};
use crate::ui::style::pid_tokens::{ColorToken, NumberToken};
use crate::ui::wrap_bar::PosReport;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BatchFacet {
    #[default]
    All,
    NeedsReview,
    HasFallback,
    HasDuplicate,
    Exportable,
    Failed,
}

#[derive(Clone, Debug)]
pub struct BatchSheetRow {
    pub path: PathBuf,
    pub file_name: String,
    pub format_tag: String,
    pub drawing_number: String,
    pub drawing_title: String,
    pub symbol_count: usize,
    pub high_count: usize,
    pub medium_count: usize,
    pub low_count: usize,
    pub fallback_count: usize,
    pub pipe_runs: usize,
    pub nozzle_count: usize,
    pub duplicate_count: usize,
    pub recognized_tags: Vec<String>,
    pub recognized_lines: Vec<String>,
    pub strict_ok: bool,
    pub error: Option<String>,
}

impl BatchSheetRow {
    pub fn is_exportable(&self) -> bool {
        self.strict_ok && self.error.is_none() && self.duplicate_count == 0
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecentBatchEntry {
    pub label: String,
    pub file_count: usize,
    pub files: Vec<PathBuf>,
    pub output_dir: String,
}

#[derive(Clone, Debug)]
pub struct PropsDiffRow {
    pub key: String,
    pub field: String,
    pub old_val: String,
    pub new_val: String,
    pub target: String,
}

#[derive(Clone, Debug, Default)]
pub struct PropsPreviewModal {
    pub open: bool,
    pub source_name: String,
    pub matched_entities: usize,
    pub matched_equipment: usize,
    pub matched_lines: usize,
    pub inject_count: usize,
    pub ppt_count: usize,
    pub unmatched_keys: Vec<String>,
    pub diffs: Vec<PropsDiffRow>,
    pub error: Option<String>,
}

/// Each run owns its queue and cancellation flag. A pending completion keeps
/// its token alive, so a restart cannot accidentally reuse the old identity.
#[derive(Debug)]
pub struct BatchRun {
    history: RecentBatchEntry,
    opts: ConvertOptions,
    out_dir: Option<PathBuf>,
    cancel: AtomicBool,
    // Commit and cancellation have a single ordering, including the interval
    // between publication and delivery of the iced completion message.
    published: Mutex<BTreeMap<usize, Vec<(PathBuf, String)>>>,
    #[cfg(test)]
    checkpoint: Option<fn(&str)>,
}

impl BatchRun {
    fn check(&self, _phase: &str) -> Result<(), String> {
        #[cfg(test)]
        if let Some(checkpoint) = self.checkpoint {
            checkpoint(_phase);
        }
        if self.cancel.load(Ordering::Acquire) {
            Err("已取消批量转换".into())
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Debug)]
pub struct SheetOutcome {
    pub path: PathBuf,
    pub status: &'static str,
    pub files: Vec<(PathBuf, String)>,
}

#[derive(Debug, Clone)]
pub struct RecognizedSheet {
    pub sources: Vec<crate::io::pid_convert::mapping::Source>,
    pub row: BatchSheetRow,
    pub sha256: String,
}

#[derive(Debug)]
struct AutoReview {
    path: PathBuf,
    revision: u64,
    geometry: u64,
    blocks: u64,
    original_hash: Option<String>,
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "batch_tag_audit_tests.rs"]
mod batch_tag_audit_tests;

#[derive(Debug)]
pub struct State {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) preparing: Option<Arc<AtomicBool>>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) prepared: Option<Box<crate::io::pid_convert::sheet_split::PreparedSet>>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) process_only: bool,
    pub inputs: Vec<PathBuf>,
    pub batch_label: String,
    pub external_props_path: String,
    pub ppt_routing: bool,
    pub class_map_path: String,
    pub seed_pid_path: String,
    pub output_dir: String,
    pub preview_only: bool,
    pub show_optional: bool,
    pub show_advanced: bool,
    pub show_recent: bool,
    pub running: bool,
    pub cancelled: bool,
    pub outcomes: Vec<SheetOutcome>,
    #[cfg(test)]
    pub checkpoint: Option<fn(&str)>,
    run: Option<Arc<BatchRun>>,
    pub mapping_sources: Vec<crate::io::pid_convert::mapping::Source>,
    pub source_versions: BTreeMap<PathBuf, String>,
    pub(super) generation: u64,
    auto_reviews: BTreeMap<u64, AutoReview>,
    pub status_error: Option<String>,
    pub results: Vec<BatchSheetRow>,
    pub facet: BatchFacet,
    pub search_query: String,
    pub recent_batches: Vec<RecentBatchEntry>,
    history_file: Option<super::local_settings::LocalFile>,
    history_error: Option<String>,
    project_dir: Option<PathBuf>,
    pub props_preview: PropsPreviewModal,
    /// 打开特定图纸进 `图纸核对` 时记下路径，待 `FileOpened` 后自动升格并切屏。
    pub pending_open_for_review: Option<PathBuf>,
    pub(super) locate_conflict: bool,
}

impl super::local_settings::Profile for Vec<RecentBatchEntry> {
    const FILENAME: &'static str = "recent-batches.json";

    fn validate(&self) -> Result<(), String> {
        if self.len() > 6
            || self.iter().any(|entry| {
                entry.files.is_empty()
                    || entry.file_count != entry.files.len()
                    || entry
                        .files
                        .iter()
                        .any(|p| !p.is_absolute() || !is_supported_drawing_file(p))
            })
        {
            return Err("最近批次的文件数或路径无效".into());
        }
        Ok(())
    }
}

impl State {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn restore_history(&mut self, dir: Option<&Path>) {
        let (file, loaded) = super::local_settings::LocalFile::open::<Vec<RecentBatchEntry>>(dir);
        self.history_file = Some(file);
        match loaded {
            Ok(entries) => self.recent_batches = entries.unwrap_or_default(),
            Err(reason) => self.history_error = Some(reason),
        }
    }

    pub(super) fn remember(&mut self, entry: RecentBatchEntry) {
        self.recent_batches.retain(|r| r.files != entry.files);
        self.recent_batches.insert(0, entry);
        self.recent_batches.truncate(6);
        if let Some(file) = &mut self.history_file {
            self.history_error = file.save(&self.recent_batches).err();
        }
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            preparing: None,
            #[cfg(not(target_arch = "wasm32"))]
            prepared: None,
            #[cfg(not(target_arch = "wasm32"))]
            process_only: false,
            inputs: Vec::new(),
            batch_label: String::new(),
            external_props_path: String::new(),
            ppt_routing: true,
            class_map_path: String::new(),
            seed_pid_path: String::new(),
            output_dir: String::new(),
            preview_only: true,
            show_optional: false,
            show_advanced: false,
            show_recent: false,
            running: false,
            cancelled: false,
            outcomes: Vec::new(),
            #[cfg(test)]
            checkpoint: None,
            run: None,
            source_versions: BTreeMap::new(),
            mapping_sources: Vec::new(),
            generation: 0,
            auto_reviews: BTreeMap::new(),
            status_error: None,
            results: Vec::new(),
            facet: BatchFacet::All,
            search_query: String::new(),
            recent_batches: Vec::new(),
            history_file: None,
            history_error: None,
            project_dir: None,
            props_preview: PropsPreviewModal::default(),
            pending_open_for_review: None,
            locate_conflict: false,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    #[cfg(not(target_arch = "wasm32"))]
    PrepareFrames,
    #[cfg(not(target_arch = "wasm32"))]
    FilterProcess(bool),
    #[cfg(not(target_arch = "wasm32"))]
    RestoreOriginals,
    #[cfg(not(target_arch = "wasm32"))]
    OpenFrameList,
    #[cfg(not(target_arch = "wasm32"))]
    FramesReady(
        Arc<AtomicBool>,
        Result<Box<crate::io::pid_convert::sheet_split::PreparedSet>, String>,
    ),
    PickFiles,
    PickFolder,
    #[cfg(not(target_arch = "wasm32"))]
    NewProject,
    #[cfg(not(target_arch = "wasm32"))]
    CreateProject(Option<PathBuf>),
    PickExternalProps,
    PickClassMap,
    PickSeedPid,
    PickOutputDir,
    #[cfg(not(target_arch = "wasm32"))]
    PickedFiles(Vec<PathBuf>),
    #[cfg(not(target_arch = "wasm32"))]
    PickedFolder(Option<PathBuf>),
    #[cfg(not(target_arch = "wasm32"))]
    PickedExternalProps(Option<PathBuf>),
    #[cfg(not(target_arch = "wasm32"))]
    PickedExternalPropsAndPreview(PathBuf),
    #[cfg(not(target_arch = "wasm32"))]
    PickedClassMap(Option<PathBuf>),
    #[cfg(not(target_arch = "wasm32"))]
    PickedSeedPid(Option<PathBuf>),
    #[cfg(not(target_arch = "wasm32"))]
    PickedOutputDir(Option<PathBuf>),
    ExternalPropsChanged(String),
    ClassMapChanged(String),
    SeedPidChanged(String),
    OutputDirChanged(String),
    TogglePptRouting(bool),
    TogglePreviewOnly(bool),
    ToggleOptional,
    ToggleAdvanced,
    ToggleRecent,
    RemoveInput(usize),
    ClearInputs,
    BackToImport,
    RetryPreview,
    StartBatch,
    CancelBatch,
    BatchFinished(Arc<BatchRun>, usize, Result<Box<RecognizedSheet>, String>),
    SetFacet(BatchFacet),
    SearchChanged(String),
    OpenForReview(usize),
    OpenSheetDir(usize),
    OpenPropsPreview,
    ClosePropsPreview,
    ConfirmPropsApply,
    OpenBatchExport,
    RestoreRecent(usize),
}

fn send(msg: Message) -> AppMessage {
    AppMessage::PidShell(ShellMessage::BatchConvert(msg))
}

pub(crate) fn is_supported_drawing_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("dwg")
                || ext.eq_ignore_ascii_case("dxf")
                || ext.eq_ignore_ascii_case("pid")
        })
}

pub(crate) fn enqueue_dropped_path(app: &mut OpenCADStudio, path: PathBuf) {
    if app.pid_shell.batch_convert.running || app.pid_shell.export_modal.running {
        return;
    }
    let mut added = Vec::new();
    if path.is_dir() {
        collect_supported_in_dir(&path, &mut added);
        if app.pid_shell.batch_convert.batch_label.is_empty() {
            app.pid_shell.batch_convert.batch_label = path.to_string_lossy().into_owned();
        }
    } else if is_supported_drawing_file(&path) {
        added.push(path);
    } else {
        app.pid_shell.batch_convert.status_error = Some(format!(
            "不支持的文件类型：{}（仅支持 .dwg / .dxf / .pid 或图纸目录）",
            path.display()
        ));
        return;
    }
    push_unique_inputs(&mut app.pid_shell.batch_convert, added);
}

fn push_unique_inputs(state: &mut State, paths: Vec<PathBuf>) {
    #[cfg(not(target_arch = "wasm32"))]
    if state.preparing.is_some() || state.prepared.is_some() {
        state.status_error = Some("请先返回原图，再添加新图纸。".into());
        return;
    }
    let mut seen: BTreeSet<PathBuf> = state.inputs.iter().cloned().collect();
    for p in paths {
        if seen.insert(p.clone()) {
            state.results.clear();
            state.outcomes.clear();
            state.source_versions.clear();
            state.mapping_sources.clear();
            state.inputs.push(p);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        state.status_error = crate::io::pid_convert::check_sheet_names(&state.inputs).err();
    }
    #[cfg(target_arch = "wasm32")]
    {
        state.status_error = None;
    }
    if state.batch_label.is_empty() {
        if let Some(parent) = state.inputs.first().and_then(|p| p.parent()) {
            state.batch_label = parent.to_string_lossy().into_owned();
        }
    }
}

fn collect_supported_in_dir(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            collect_supported_in_dir(&p, out);
        } else if is_supported_drawing_file(&p)
            && p.metadata().map(|m| m.len() > 0).unwrap_or(false)
        {
            out.push(p);
        }
    }
}

/// Automatic promotion builds the review UI. It must not turn an unedited
/// drawing into a different export than the same source opened in the CLI.
pub(crate) fn promote_for_review(app: &mut OpenCADStudio) {
    let i = app.active_tab;
    let Some(tab) = app.tabs.get(i).filter(|tab| !tab.is_start) else {
        return;
    };
    if crate::io::pid_convert::promote::is_reviewed(&tab.scene.document)
        || app
            .pid_shell
            .batch_convert
            .auto_reviews
            .contains_key(&tab.id)
    {
        return;
    }
    let path = tab.current_path.clone();
    let clean = !tab.dirty;
    let _ = app.dispatch_command("PIDPROMOTE");
    app.finish_pending_history(i);
    let Some(path) = path else { return };
    let tab = &app.tabs[i];
    let bc = &mut app.pid_shell.batch_convert;
    bc.auto_reviews
        .retain(|id, _| app.tabs.iter().any(|t| t.id == *id));
    bc.auto_reviews.insert(
        tab.id,
        AutoReview {
            original_hash: bc.source_versions.get(&path).filter(|_| clean).cloned(),
            path,
            revision: tab.edit_revision,
            geometry: tab.scene.geometry_epoch,
            blocks: tab.scene.block_epoch,
        },
    );
}

/// Some(None) means an authored review, even if the last candidate was
/// rejected. Only a matching unedited snapshot may use the original source.
pub(super) fn review_source(app: &OpenCADStudio, i: usize) -> Option<Option<&str>> {
    let tab = app.tabs.get(i)?;
    let review = app.pid_shell.batch_convert.auto_reviews.get(&tab.id)?;
    let unchanged = tab.current_path.as_ref() == Some(&review.path)
        && tab.edit_revision == review.revision
        && tab.scene.geometry_epoch == review.geometry
        && tab.scene.block_epoch == review.blocks
        && tab.history.pending.is_none();
    Some(review.original_hash.as_deref().filter(|_| unchanged))
}

pub(super) fn has_unsaved_edits(app: &OpenCADStudio, path: &Path) -> bool {
    app.tabs.iter().enumerate().any(|(i, tab)| {
        tab.dirty
            && tab.current_path.as_deref().is_some_and(|p| {
                p == path
                    || p.canonicalize()
                        .ok()
                        .zip(path.canonicalize().ok())
                        .is_some_and(|(a, b)| a == b)
            })
            && !matches!(review_source(app, i), Some(Some(_)))
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn load_version(
    path: &Path,
    expected: Option<&str>,
) -> Result<(document::Document, String), String> {
    load_version_checked(path, expected, || Ok(()))
}

pub(crate) fn locate_requested_conflict(app: &mut OpenCADStudio) {
    if std::mem::take(&mut app.pid_shell.batch_convert.locate_conflict) {
        super::review::select_duplicate_facet_and_first(app);
    }
}

pub(crate) fn open_sheet_in_review(app: &mut OpenCADStudio, idx: usize) -> Task<AppMessage> {
    let Some(row) = app.pid_shell.batch_convert.results.get(idx) else {
        return Task::none();
    };
    let path = row.path.clone();
    let expected = app.pid_shell.batch_convert.source_versions.get(&path);
    if row.error.is_some()
        || expected.is_none()
        || crate::io::recovery::sha256_file(&path).ok().as_ref() != expected
    {
        let bc = &mut app.pid_shell.batch_convert;
        bc.results[idx].error = Some("源图纸已换版或无法读取，请重新识别、预检。".to_owned());
        bc.locate_conflict = false;
        return Task::none();
    }
    if let Some(tab_idx) = app.tab_showing(&path) {
        #[cfg(not(target_arch = "wasm32"))]
        if app.tabs[tab_idx]
            .disk_fingerprint
            .as_ref()
            .is_some_and(|f| {
                crate::io::edit_lock::FileFingerprint::capture(&path)
                    .as_ref()
                    .ok()
                    != Some(f)
            })
        {
            let bc = &mut app.pid_shell.batch_convert;
            bc.results[idx].error = Some("打开的图纸已换版，请重新打开并预检。".to_owned());
            bc.locate_conflict = false;
            return Task::none();
        }
        let task = app.update(AppMessage::TabSwitch(tab_idx));
        promote_for_review(app);
        let _ = app.show_pid_screen(PidScreen::Review);
        locate_requested_conflict(app);
        return task;
    }
    app.pid_shell.batch_convert.pending_open_for_review = Some(path.clone());
    app.update(AppMessage::OpenRecent(path))
}

pub(crate) fn update(app: &mut OpenCADStudio, message: Message) -> Task<AppMessage> {
    #[cfg(not(target_arch = "wasm32"))]
    if app.pid_shell.batch_convert.preparing.is_some()
        && !matches!(message, Message::CancelBatch | Message::FramesReady(..))
    {
        return Task::none();
    }
    // Do not let delayed pickers mutate a live run's input or configuration.
    if app.pid_shell.batch_convert.running
        && !matches!(message, Message::CancelBatch | Message::BatchFinished(..))
    {
        return Task::none();
    }
    match message {
        #[cfg(not(target_arch = "wasm32"))]
        Message::NewProject => Task::perform(
            async {
                rfd::AsyncFileDialog::new()
                    .set_title("新建项目 · 选择空文件夹")
                    .pick_folder()
                    .await
                    .map(|h| h.path().to_owned())
            },
            |dir| send(Message::CreateProject(dir)),
        ),
        #[cfg(not(target_arch = "wasm32"))]
        Message::CreateProject(dir) => {
            if let Some(dir) = dir {
                let bc = &mut app.pid_shell.batch_convert;
                if !bc.inputs.is_empty()
                    || !bc.results.is_empty()
                    || app.pid_shell.export_modal.running
                {
                    bc.status_error = Some("请先完成当前批次后再新建项目。".into());
                    return Task::none();
                }
                match super::project_index::create_empty(&dir) {
                    Ok(()) => {
                        bc.status_error = None;
                        bc.project_dir = Some(dir);
                    }
                    Err(reason) => bc.status_error = Some(reason),
                }
            }
            Task::none()
        }
        Message::PickFiles => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .add_filter(
                                "P&ID / CAD 图纸 (.dwg, .dxf, .pid)",
                                &["dwg", "dxf", "pid"],
                            )
                            .pick_files()
                            .await
                            .map(|list| list.into_iter().map(|h| h.path().to_path_buf()).collect())
                            .unwrap_or_default()
                    },
                    |files| send(Message::PickedFiles(files)),
                );
            }
            #[cfg(target_arch = "wasm32")]
            Task::none()
        }
        Message::PickFolder => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .pick_folder()
                            .await
                            .map(|h| h.path().to_path_buf())
                    },
                    |dir| send(Message::PickedFolder(dir)),
                );
            }
            #[cfg(target_arch = "wasm32")]
            Task::none()
        }
        Message::PickExternalProps => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .add_filter(
                                "工程属性表 (.xlsx, .xlsm, .xls, .csv, .tsv, .json)",
                                &["xlsx", "xlsm", "xls", "csv", "tsv", "json"],
                            )
                            .pick_file()
                            .await
                            .map(|h| h.path().to_path_buf())
                    },
                    |p| send(Message::PickedExternalProps(p)),
                );
            }
            #[cfg(target_arch = "wasm32")]
            Task::none()
        }
        Message::PickClassMap => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .add_filter("符号类别映射 JSON", &["json"])
                            .pick_file()
                            .await
                            .map(|h| h.path().to_path_buf())
                    },
                    |p| send(Message::PickedClassMap(p)),
                );
            }
            #[cfg(target_arch = "wasm32")]
            Task::none()
        }
        Message::PickSeedPid => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .add_filter("种子模板 (.pid, .zip)", &["pid", "zip"])
                            .pick_file()
                            .await
                            .map(|h| h.path().to_path_buf())
                    },
                    |p| send(Message::PickedSeedPid(p)),
                );
            }
            #[cfg(target_arch = "wasm32")]
            Task::none()
        }
        Message::PickOutputDir => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .pick_folder()
                            .await
                            .map(|h| h.path().to_path_buf())
                    },
                    |p| send(Message::PickedOutputDir(p)),
                );
            }
            #[cfg(target_arch = "wasm32")]
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Message::PickedFiles(files) => {
            if !files.is_empty() {
                push_unique_inputs(&mut app.pid_shell.batch_convert, files);
            }
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Message::PickedFolder(Some(dir)) => {
            let mut found = Vec::new();
            collect_supported_in_dir(&dir, &mut found);
            app.pid_shell.batch_convert.batch_label = dir.to_string_lossy().into_owned();
            if found.is_empty() {
                app.pid_shell.batch_convert.status_error = Some(format!(
                    "目录 {} 下未发现有效的 .dwg / .dxf / .pid 文件",
                    dir.display()
                ));
            } else {
                push_unique_inputs(&mut app.pid_shell.batch_convert, found);
            }
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Message::PickedFolder(None) => Task::none(),
        #[cfg(not(target_arch = "wasm32"))]
        Message::PickedExternalProps(path) => {
            if let Some(p) = path {
                app.pid_shell.batch_convert.external_props_path = p.to_string_lossy().into_owned();
                if !app.pid_shell.batch_convert.results.is_empty() {
                    refresh_props_preview(&mut app.pid_shell.batch_convert);
                }
            }
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Message::PickedExternalPropsAndPreview(p) => {
            app.pid_shell.batch_convert.external_props_path = p.to_string_lossy().into_owned();
            refresh_props_preview(&mut app.pid_shell.batch_convert);
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Message::PickedClassMap(path) => {
            if let Some(p) = path {
                app.pid_shell.batch_convert.class_map_path = p.to_string_lossy().into_owned();
            }
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Message::PickedSeedPid(path) => {
            if let Some(p) = path {
                app.pid_shell.batch_convert.seed_pid_path = p.to_string_lossy().into_owned();
            }
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Message::PickedOutputDir(path) => {
            if let Some(p) = path {
                app.pid_shell.batch_convert.output_dir = p.to_string_lossy().into_owned();
            }
            Task::none()
        }
        Message::ExternalPropsChanged(v) => {
            app.pid_shell.batch_convert.external_props_path = v;
            Task::none()
        }
        Message::ClassMapChanged(v) => {
            app.pid_shell.batch_convert.class_map_path = v;
            Task::none()
        }
        Message::SeedPidChanged(v) => {
            app.pid_shell.batch_convert.seed_pid_path = v;
            Task::none()
        }
        Message::OutputDirChanged(v) => {
            app.pid_shell.batch_convert.output_dir = v;
            Task::none()
        }
        Message::TogglePptRouting(v) => {
            app.pid_shell.batch_convert.ppt_routing = v;
            Task::none()
        }
        Message::TogglePreviewOnly(v) => {
            app.pid_shell.batch_convert.preview_only = v;
            Task::none()
        }
        Message::ToggleOptional => {
            app.pid_shell.batch_convert.show_optional = !app.pid_shell.batch_convert.show_optional;
            Task::none()
        }
        Message::ToggleAdvanced => {
            app.pid_shell.batch_convert.show_advanced = !app.pid_shell.batch_convert.show_advanced;
            Task::none()
        }
        Message::ToggleRecent => {
            app.pid_shell.batch_convert.show_recent = !app.pid_shell.batch_convert.show_recent;
            Task::none()
        }
        Message::RemoveInput(idx) => {
            if idx < app.pid_shell.batch_convert.inputs.len() {
                app.pid_shell.batch_convert.results.clear();
                let bc = &mut app.pid_shell.batch_convert;
                bc.inputs.remove(idx);
                #[cfg(not(target_arch = "wasm32"))]
                if bc.inputs.is_empty() {
                    bc.prepared = None;
                }
                bc.source_versions.clear();
                bc.mapping_sources.clear();
                bc.outcomes.clear();
                #[cfg(not(target_arch = "wasm32"))]
                {
                    bc.status_error = crate::io::pid_convert::check_sheet_names(&bc.inputs).err();
                }
            }
            Task::none()
        }
        Message::ClearInputs => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                app.pid_shell.batch_convert.prepared = None;
            }
            app.pid_shell.batch_convert.results.clear();
            app.pid_shell.batch_convert.source_versions.clear();
            app.pid_shell.batch_convert.mapping_sources.clear();
            app.pid_shell.batch_convert.outcomes.clear();
            app.pid_shell.batch_convert.inputs.clear();
            app.pid_shell.batch_convert.batch_label.clear();
            app.pid_shell.batch_convert.status_error = None;
            Task::none()
        }
        Message::RetryPreview => {
            if app.pid_shell.export_modal.running
                || app
                    .pid_shell
                    .batch_convert
                    .pending_open_for_review
                    .is_some()
            {
                return Task::none();
            }
            app.pid_shell.batch_convert.preview_only = true;
            update(app, Message::StartBatch)
        }
        Message::BackToImport => {
            app.pid_shell.batch_convert.results.clear();
            app.pid_shell.batch_convert.facet = BatchFacet::All;
            app.pid_shell.batch_convert.search_query.clear();
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Message::PrepareFrames => {
            let bc = &app.pid_shell.batch_convert;
            if bc.inputs.is_empty() || bc.preparing.is_some() || app.pid_shell.export_modal.running
            {
                return Task::none();
            }
            if bc.inputs.iter().any(|p| has_unsaved_edits(app, p)) {
                app.pid_shell.batch_convert.status_error =
                    Some("请先保存已修改的原图，再预览图幅。".into());
                return Task::none();
            }
            let bc = &mut app.pid_shell.batch_convert;
            let paths = bc.inputs.clone();
            let process = bc.process_only;
            let parent = if bc.output_dir.trim().is_empty() {
                std::env::temp_dir()
            } else {
                PathBuf::from(bc.output_dir.trim())
            };
            let token = Arc::new(AtomicBool::new(false));
            bc.preparing = Some(token.clone());
            bc.status_error = None;
            Task::perform(
                async move {
                    let cancelled = token.clone();
                    let task = move || -> Result<_, String> {
                        std::fs::create_dir_all(&parent).map_err(|e| e.to_string())?;
                        let mut random = [0; 8];
                        getrandom::fill(&mut random).map_err(|e| e.to_string())?;
                        let folder = parent.join(format!(
                            "AutoPID-sheets-{:016x}",
                            u64::from_le_bytes(random)
                        ));
                        crate::io::pid_convert::sheet_split::prepare_pending(
                            &paths,
                            &folder,
                            process,
                            false,
                            || {
                                if cancelled.load(Ordering::Acquire) {
                                    Err("分幅已取消".to_owned())
                                } else {
                                    Ok(())
                                }
                            },
                        )
                    };
                    // Keep CAD parsing off the event loop so Cancel can run
                    // while the next sheet is being written.
                    let (sender, receiver) = iced::futures::channel::oneshot::channel();
                    let worker = std::thread::Builder::new()
                        .name("pid-sheet-preview".into())
                        .stack_size(16 * 1024 * 1024)
                        .spawn(move || {
                            let _ = sender.send(task());
                        });
                    let result = match worker {
                        Ok(_) => receiver
                            .await
                            .unwrap_or_else(|_| Err("分幅读取异常，原始图纸未修改。".into())),
                        Err(e) => Err(format!("无法启动分幅任务：{e}")),
                    };
                    (token, result)
                },
                |(token, result)| send(Message::FramesReady(token, result.map(Box::new))),
            )
        }
        #[cfg(not(target_arch = "wasm32"))]
        Message::FramesReady(token, result) => {
            let bc = &mut app.pid_shell.batch_convert;
            if !bc
                .preparing
                .as_ref()
                .is_some_and(|p| Arc::ptr_eq(p, &token))
            {
                return Task::none();
            }
            bc.preparing = None;
            if token.load(Ordering::Acquire) {
                return Task::none();
            }
            match result {
                Err(reason) => bc.status_error = Some(reason),
                Ok(mut plan) => {
                    plan.accept();
                    bc.inputs = plan.paths.clone();
                    bc.prepared = Some(plan);
                    bc.preview_only = true;
                    bc.source_versions.clear();
                    bc.results.clear();
                    bc.outcomes.clear();
                    bc.status_error = None;
                    bc.generation = bc.generation.wrapping_add(1);
                    bc.mapping_sources.clear();
                    app.pid_shell.mapping.invalidate();
                }
            }
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Message::FilterProcess(yes) => {
            app.pid_shell.batch_convert.process_only = yes;
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Message::RestoreOriginals => {
            let bc = &mut app.pid_shell.batch_convert;
            if let Some(plan) = bc.prepared.take() {
                bc.inputs = plan.sources.into_iter().map(|v| v.0).collect();
                bc.results.clear();
                bc.outcomes.clear();
                bc.status_error = None;
                bc.source_versions.clear();
                bc.generation = bc.generation.wrapping_add(1);
                bc.mapping_sources.clear();
                app.pid_shell.mapping.invalidate();
            }
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Message::OpenFrameList => {
            if let Some(plan) = &app.pid_shell.batch_convert.prepared {
                if let Err(e) = open::that(&plan.manifest) {
                    app.pid_shell.batch_convert.status_error =
                        Some(format!("无法打开分幅清单：{e}"));
                }
            }
            Task::none()
        }
        Message::StartBatch => {
            #[cfg(target_arch = "wasm32")]
            {
                app.pid_shell.batch_convert.status_error =
                    Some("Web 版本暂不支持本地文件批量转换".to_owned());
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let bc = &app.pid_shell.batch_convert;
                if bc.inputs.is_empty() || app.pid_shell.export_modal.running {
                    return Task::none();
                }
                if let Some(plan) = &bc.prepared {
                    if let Err(e) = plan.verify_sources() {
                        app.pid_shell.batch_convert.status_error = Some(e);
                        return Task::none();
                    }
                }
                let out_dir = (!bc.preview_only).then(|| PathBuf::from(bc.output_dir.trim()));
                if let Some(dir) = &out_dir {
                    let error = if dir.as_os_str().is_empty() {
                        Some("请先选择输出目录或勾选仅识别预览。".to_owned())
                    } else if bc.inputs.iter().any(|p| has_unsaved_edits(app, p)) {
                        Some("图纸含未保存修改，请保存并重新识别。".to_owned())
                    } else {
                        crate::io::pid_convert::check_targets(
                            &bc.inputs,
                            &PathBuf::from(bc.output_dir.trim()),
                            true,
                            &ConvertOptions::default(),
                        )
                        .err()
                    };
                    if let Some(error) = error {
                        app.pid_shell.batch_convert.status_error = Some(error);
                        return Task::none();
                    }
                }
                let bc = &mut app.pid_shell.batch_convert;
                bc.running = true;
                bc.generation = bc.generation.wrapping_add(1);
                app.pid_shell.mapping.invalidate();
                bc.cancelled = false;
                bc.outcomes.clear();
                bc.status_error = None;
                bc.results.clear();
                bc.source_versions.clear();
                bc.mapping_sources.clear();
                bc.facet = BatchFacet::All;
                bc.search_query.clear();
                bc.pending_open_for_review = None;
                bc.locate_conflict = false;
                let ext_props = (!bc.external_props_path.trim().is_empty())
                    .then(|| bc.external_props_path.trim().to_owned());
                let class_map = (!bc.class_map_path.trim().is_empty())
                    .then(|| bc.class_map_path.trim().to_owned());
                let seed = (!bc.seed_pid_path.trim().is_empty())
                    .then(|| bc.seed_pid_path.trim().to_owned());
                let opts = ConvertOptions {
                    seed_pid_path: seed,
                    class_map_path: class_map,
                    external_props_path: ext_props,
                    ..Default::default()
                };
                let run = Arc::new(BatchRun {
                    history: RecentBatchEntry {
                        label: if bc.batch_label.is_empty() {
                            format!("{} 张图纸批次", bc.inputs.len())
                        } else {
                            bc.batch_label.clone()
                        },
                        file_count: bc.inputs.len(),
                        files: bc.inputs.clone(),
                        output_dir: bc.output_dir.clone(),
                    },
                    opts,
                    out_dir,
                    cancel: AtomicBool::new(false),
                    published: Mutex::default(),
                    #[cfg(test)]
                    checkpoint: bc.checkpoint,
                });
                bc.run = Some(run.clone());
                schedule_sheet(run, 0)
            }
        }
        Message::CancelBatch => {
            let bc = &mut app.pid_shell.batch_convert;
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(ticket) = bc.preparing.take() {
                ticket.store(true, Ordering::Release);
                bc.status_error = Some("已停止分幅，原图队列已保留。".to_string());
                return Task::none();
            }
            if !bc.running {
                return Task::none();
            }
            if let Some(run) = bc.run.take() {
                let mut committed = run.published.lock().unwrap_or_else(|e| e.into_inner());
                run.cancel.store(true, Ordering::Release);
                let current = bc.results.len();
                for (index, path) in run.history.files.iter().enumerate().skip(current) {
                    let files = committed.remove(&index).unwrap_or_default();
                    let status = if !files.is_empty() {
                        "已发布"
                    } else if index == current {
                        "已取消"
                    } else {
                        "未执行"
                    };
                    app.command_line
                        .push_info(&format!("{} · {status}", path.display()));
                    bc.outcomes.push(SheetOutcome {
                        path: path.clone(),
                        status,
                        files,
                    });
                }
            }
            bc.cancelled = true;
            bc.running = false;
            bc.status_error = Some("已取消当前批量转换，已保留待处理图纸队列。".to_owned());
            app.command_line
                .push_info("已取消当前批量转换，已保留待处理图纸队列。");
            Task::none()
        }
        Message::BatchFinished(run, index, res) => {
            let bc = &mut app.pid_shell.batch_convert;
            if !bc.running
                || !bc
                    .run
                    .as_ref()
                    .is_some_and(|active| Arc::ptr_eq(active, &run))
                || index >= run.history.files.len()
                || index != bc.results.len()
            {
                return Task::none();
            }
            let path = &run.history.files[index];
            let row = match res {
                Ok(sheet) => {
                    bc.source_versions.insert(path.clone(), sheet.sha256);
                    bc.mapping_sources.extend(sheet.sources);
                    let status = if run.out_dir.is_some() {
                        "已发布"
                    } else {
                        "已识别"
                    };
                    app.command_line
                        .push_output(&format!("{} · {status}", path.display()));
                    sheet.row
                }
                Err(err) => {
                    app.command_line
                        .push_error(&format!("{} · {err}", path.display()));
                    failed_sheet(path, err)
                }
            };
            let files = run
                .published
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&index)
                .unwrap_or_default();
            let status = if row.error.is_some() {
                "失败"
            } else if files.is_empty() {
                "已识别"
            } else {
                "已发布"
            };
            bc.outcomes.push(SheetOutcome {
                path: path.clone(),
                status,
                files,
            });
            bc.results.push(row);
            if bc.results.len() < run.history.files.len() {
                return schedule_sheet(run, index + 1);
            }
            bc.running = false;
            bc.run = None;
            let mut rec = run.history.clone();
            if run.out_dir.is_some() {
                rec.files = bc
                    .outcomes
                    .iter()
                    .filter(|item| !item.files.is_empty())
                    .map(|item| item.path.clone())
                    .collect();
                rec.file_count = rec.files.len();
            }
            if rec.files.is_empty() {
                bc.status_error = Some("本次没有发布任何图纸，请查看逐图结果。".into());
                return Task::none();
            }
            bc.remember(rec);
            let available = bc.results.iter().filter(|r| r.is_exportable()).count();
            app.command_line.push_output(&format!(
                "已完成 {} 张图纸识别与分析，可导出 {available} 张。",
                bc.results.len()
            ));
            Task::none()
        }
        Message::SetFacet(facet) => {
            app.pid_shell.batch_convert.facet = facet;
            Task::none()
        }
        Message::SearchChanged(q) => {
            app.pid_shell.batch_convert.search_query = q;
            Task::none()
        }
        Message::OpenForReview(idx) => open_sheet_in_review(app, idx),
        Message::OpenSheetDir(idx) => {
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(row) = app.pid_shell.batch_convert.results.get(idx) {
                if let Some(parent) = row.path.parent() {
                    let _ = open::that(parent);
                }
            }
            Task::none()
        }
        Message::OpenPropsPreview => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                if app
                    .pid_shell
                    .batch_convert
                    .external_props_path
                    .trim()
                    .is_empty()
                {
                    return Task::perform(
                        async {
                            rfd::AsyncFileDialog::new()
                                .add_filter(
                                    "工程属性表 (.xlsx, .xlsm, .xls, .csv, .tsv, .json)",
                                    &["xlsx", "xlsm", "xls", "csv", "tsv", "json"],
                                )
                                .pick_file()
                                .await
                                .map(|h| h.path().to_path_buf())
                        },
                        |p| {
                            if let Some(path) = p {
                                send(Message::PickedExternalPropsAndPreview(path))
                            } else {
                                send(Message::ClosePropsPreview)
                            }
                        },
                    );
                }
                refresh_props_preview(&mut app.pid_shell.batch_convert);
            }
            Task::none()
        }
        Message::ClosePropsPreview => {
            app.pid_shell.batch_convert.props_preview.open = false;
            Task::none()
        }
        Message::ConfirmPropsApply => {
            app.pid_shell.batch_convert.props_preview.open = false;
            app.command_line
                .push_info("已确认挂载外置工程属性表，将在导出或升格时同步注入。");
            update(app, Message::StartBatch)
        }
        Message::OpenBatchExport => export_modal::open_for(app, export_modal::ExportScope::Batch),
        Message::RestoreRecent(idx) => {
            let bc = &mut app.pid_shell.batch_convert;
            let Some(entry) = bc.recent_batches.get(idx).cloned() else {
                return Task::none();
            };
            if app.pid_shell.export_modal.running || bc.pending_open_for_review.is_some() {
                bc.status_error = Some("请等图纸打开或导出结束后再恢复批次。".into());
                return Task::none();
            }
            if let Some(path) = entry.files.iter().find(|p| !p.is_file()) {
                bc.status_error = Some(format!(
                    "无法读取 {}，请恢复源文件后重试，或重新选择图纸。",
                    path.display()
                ));
                return Task::none();
            }
            // History describes inputs only. Never carry write mode or overrides
            // across projects. Keep the provenance of already open review tabs.
            *bc = State {
                inputs: entry.files,
                batch_label: entry.label,
                output_dir: entry.output_dir,
                recent_batches: std::mem::take(&mut bc.recent_batches),
                history_file: bc.history_file.take(),
                history_error: bc.history_error.take(),
                auto_reviews: std::mem::take(&mut bc.auto_reviews),
                generation: bc.generation.wrapping_add(1),
                ..State::default()
            };
            app.pid_shell.mapping.invalidate();
            Task::none()
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn refresh_props_preview(bc: &mut State) {
    let path_str = bc.external_props_path.trim();
    if path_str.is_empty() {
        return;
    }
    let path = Path::new(path_str);
    let source_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path_str)
        .to_owned();
    let mut modal = PropsPreviewModal {
        open: true,
        source_name,
        ..Default::default()
    };
    let table = match crate::io::pid_convert::load_external_property_table(path) {
        Ok(t) => t,
        Err(err) => {
            modal.error = Some(err);
            bc.props_preview = modal;
            return;
        }
    };
    let mut sym_keys: BTreeSet<String> = BTreeSet::new();
    let mut line_keys: BTreeSet<String> = BTreeSet::new();
    for r in &bc.results {
        for t in &r.recognized_tags {
            sym_keys.insert(normalize_lookup_key(t));
        }
        for l in &r.recognized_lines {
            line_keys.insert(normalize_lookup_key(l));
        }
    }

    let mut matched_raw_seen: BTreeSet<String> = BTreeSet::new();
    let mut unmatched_seen: BTreeSet<String> = BTreeSet::new();
    let mut diffs = Vec::new();

    for (norm_k, rec) in &table.records_by_norm_key {
        let is_sym = sym_keys.contains(norm_k);
        let is_line = line_keys.contains(norm_k);
        if is_sym || is_line {
            if matched_raw_seen.insert(rec.raw_key.clone()) {
                modal.matched_entities += 1;
                if is_line {
                    modal.matched_lines += 1;
                } else {
                    modal.matched_equipment += 1;
                }
                for (fk, fv) in &rec.fields {
                    modal.inject_count += 1;
                    let is_ppt = is_line
                        && (fk.contains("温度")
                            || fk.contains("压力")
                            || fk.to_ascii_uppercase().contains("TEMP")
                            || fk.to_ascii_uppercase().contains("PRESSURE"));
                    if is_ppt {
                        modal.ppt_count += 1;
                    }
                    if diffs.len() < 40 {
                        diffs.push(PropsDiffRow {
                            key: rec.raw_key.clone(),
                            field: fk.clone(),
                            old_val: "（空）".to_owned(),
                            new_val: fv.clone(),
                            target: if is_ppt {
                                "智能 P&ID · 温压属性".to_owned()
                            } else {
                                "智能 P&ID + XML 工程属性".to_owned()
                            },
                        });
                    }
                }
            }
        } else if unmatched_seen.insert(rec.raw_key.clone()) {
            modal.unmatched_keys.push(rec.raw_key.clone());
        }
    }
    modal.diffs = diffs;
    bc.props_preview = modal;
}

fn failed_sheet(path: &Path, error: String) -> BatchSheetRow {
    BatchSheetRow {
        path: path.to_owned(),
        file_name: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        format_tag: path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_uppercase(),
        drawing_number: "-".to_owned(),
        drawing_title: String::new(),
        symbol_count: 0,
        high_count: 0,
        medium_count: 0,
        low_count: 0,
        fallback_count: 0,
        pipe_runs: 0,
        nozzle_count: 0,
        duplicate_count: 0,
        recognized_tags: Vec::new(),
        recognized_lines: Vec::new(),
        strict_ok: false,
        error: Some(error),
    }
}

#[cfg(target_arch = "wasm32")]
fn schedule_sheet(_: Arc<BatchRun>, _: usize) -> Task<AppMessage> {
    Task::none()
}

#[cfg(not(target_arch = "wasm32"))]
fn schedule_sheet(run: Arc<BatchRun>, index: usize) -> Task<AppMessage> {
    Task::perform(
        async move {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                recognize_sheet(&run, index)
            }))
            .unwrap_or_else(|_| Err("图纸处理异常，已停止该图写入。".to_owned()))
            .map(Box::new);
            (run, result)
        },
        move |(run, result)| send(Message::BatchFinished(run, index, result)),
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn recognize_sheet(run: &BatchRun, index: usize) -> Result<RecognizedSheet, String> {
    let path = run.history.files[index].clone();
    let opts = &run.opts;
    let legend_map = default_legend_class_map();
    run.check("before_read")?;
    let (doc, sha256) = load_version_checked(&path, None, || run.check("reading"))?;
    run.check("after_read")?;
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_owned();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let format_tag = match ext.as_str() {
        "dxf" => "DXF".to_owned(),
        "dwg" => "DWG".to_owned(),
        "pid" => "裸 .pid".to_owned(),
        _ => ext.to_uppercase(),
    };
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("SHEET")
        .to_owned();
    let rec = recognise_sppid_sheet(&doc, legend_map, ConfidenceThresholds::default());
    let mut counts = ReviewCounts {
        high: rec.confidence_summary.high,
        medium: rec.confidence_summary.medium,
        low: rec.confidence_summary.low,
        duplicates: 0,
    };
    let mut tag_counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut recognized_tags = Vec::new();
    let mut recognized_lines = Vec::new();
    let mut nozzle_count = 0usize;
    for sym in &rec.symbols {
        if sym.sppid_class == "PIDNozzle" {
            nozzle_count += 1;
        }
        if let Some(ref t) = sym.tag {
            let clean = t.trim().to_owned();
            if !clean.is_empty() {
                recognized_tags.push(clean.clone());
                *tag_counts
                    .entry((sym.sppid_class.clone(), clean))
                    .or_default() += 1;
            }
        }
    }
    for pl in &rec.pipe_labels {
        let clean = pl.raw_text.trim().to_owned();
        if !clean.is_empty() {
            recognized_lines.push(clean);
        }
    }
    let mut duplicate_count: usize = tag_counts
        .into_values()
        .filter(|&c| c > 1)
        .map(|c| c - 1)
        .sum();

    run.check("conversion")?;
    let (bundle, report) = if crate::io::pid_convert::promote::is_reviewed(&doc) {
        let mut reviewed = doc.clone();
        duplicate_count =
            crate::io::pid_convert::sync_author_after_edit(&mut reviewed).duplicated_tags;
        counts = author_counts(&reviewed);
        // Recognition generates XML only, even with a seed in the queue.
        let xml = ConvertOptions {
            seed_pid_path: None,
            seed_pid_bytes: None,
            ..opts.clone()
        };
        let dual = crate::io::pid_convert::save_author_document_to_dual(&reviewed, &stem, &xml)?;
        (dual.publish, dual.report)
    } else {
        convert_document_to_publish(&doc, &stem, opts)?
    };
    run.check("conversion")?;
    if let Some(dir) = &run.out_dir {
        if duplicate_count > 0 {
            return Err(format!("存在 {duplicate_count} 处重号，已阻断写入。"));
        }
        let prepared = crate::io::pid_convert::prepare_preview_bundle(
            &bundle,
            &stem,
            dir,
            &opts.plant,
            || run.check("staging"),
        )?;
        run.check("before_publish")?;
        if crate::io::recovery::sha256_file(&path)? != sha256 {
            return Err("写出前图纸已换版，请重新识别。".into());
        }
        let mut committed = run.published.lock().unwrap_or_else(|e| e.into_inner());
        if run.cancel.load(Ordering::Acquire) {
            return Err("已取消批量转换".into());
        }
        committed.insert(index, prepared.publish()?);
        drop(committed);
        #[cfg(test)]
        let _ = run.check("published");
    } else {
        crate::io::pid_convert::verify_published_xml_pair(
            &stem,
            &opts.plant,
            &bundle.data_xml,
            &bundle.meta_xml,
        )?;
    }
    let fallback_count = report.variant_resolution.class_default_fallback
        + report.variant_resolution.unmapped_class_variant;
    let pipe_runs = report.piping_synthesis.piping_connectors;
    let dwg_no = rec
        .title_block
        .drawing_number
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| stem.clone());
    let dwg_title = rec.title_block.drawing_title.clone().unwrap_or_default();

    Ok(RecognizedSheet {
        sources: if ext == "dwg" || ext == "dxf" {
            crate::io::pid_convert::mapping::review_inventory(&doc, &path, &sha256, &rec)
        } else {
            Vec::new()
        },
        sha256,
        row: BatchSheetRow {
            path,
            file_name,
            format_tag,
            drawing_number: dwg_no,
            drawing_title: dwg_title,
            symbol_count: counts.high + counts.pending(),
            high_count: counts.high,
            medium_count: counts.medium,
            low_count: counts.low,
            fallback_count,
            pipe_runs,
            nozzle_count,
            duplicate_count,
            recognized_tags,
            recognized_lines,
            strict_ok: true,
            error: None,
        },
    })
}

// ── 视图 ────────────────────────────────────────────────────────────────

pub(crate) fn view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let bc = &app.pid_shell.batch_convert;
    if bc.running {
        progress_view(app)
    } else if !bc.results.is_empty() {
        results_view(app)
    } else if !bc.inputs.is_empty() {
        queue_ready_view(app)
    } else {
        empty_view(app)
    }
}

fn short_name(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        Path::new(trimmed)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(trimmed)
            .to_owned()
    }
}

/// S01a：队列就绪与配置确认态（选图后、开跑前）。
fn queue_ready_view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let bc = &app.pid_shell.batch_convert;
    let radius = NumberToken::RadiusSm.value(theme);
    let total = bc.inputs.len();

    let header = container(
        row![
            column![
                text("批量转换 · 确认队列与配置")
                    .size(23)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.ui(theme)),
                text(format!(
                    "已就绪 {total} 张图纸 · 确认以下规则配置后即可开始批量识别"
                ))
                .size(12)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextSecondary.ui(theme)),
            ]
            .spacing(4),
            Space::new().width(Fill),
            action_button(
                theme,
                "添加图纸",
                Some(include_bytes!("../../../assets/icons/ui/plus.svg")),
                ButtonTone::Secondary,
                Some(send(Message::PickFiles)),
            ),
            action_button(
                theme,
                "清空列表",
                None,
                ButtonTone::Secondary,
                Some(send(Message::ClearInputs)),
            ),
            action_button(
                theme,
                format!("开始识别与转换 ({total})"),
                Some(include_bytes!("../../../assets/icons/ui/check.svg")),
                ButtonTone::Primary,
                Some(send(Message::StartBatch)),
            ),
        ]
        .spacing(10)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([8, 16]);

    let stepper = workflow_stepper(theme, 1, false);
    let props_summary = short_name(&bc.external_props_path, "未挂载（仅识别图面属性）");
    let map_summary = short_name(&bc.class_map_path, "企业默认符号映射库");
    let out_summary = if bc.preview_only || bc.output_dir.trim().is_empty() {
        "仅识别预览（暂不写盘）".to_owned()
    } else {
        short_name(&bc.output_dir, "已指定目录")
    };

    let cfg_card = |title: &'static str, value: String, msg: Message| {
        container(
            row![
                column![
                    text(title)
                        .size(11.5)
                        .font(ui_font(theme, font::Weight::Medium))
                        .color(ColorToken::TextSecondary.ui(theme)),
                    text(value)
                        .size(12)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(ColorToken::TextPrimary.ui(theme)),
                ]
                .spacing(3)
                .width(Fill),
                action_button(theme, "更换", None, ButtonTone::Secondary, Some(send(msg)),),
            ]
            .spacing(10)
            .align_y(alignment::Vertical::Center),
        )
        .width(Fill)
        .padding([12, 14])
        .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border))
    };

    let configs_row = row![
        cfg_card("外置工程属性表", props_summary, Message::PickExternalProps),
        cfg_card("符号映射规则", map_summary, Message::PickClassMap),
        cfg_card(
            "导出图框与输出（A1 默认）",
            out_summary,
            Message::PickOutputDir
        ),
    ]
    .spacing(12)
    .width(Fill);

    let mut queue_rows = column![].spacing(6);
    for (idx, p) in bc.inputs.iter().enumerate() {
        let fname = p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("file")
            .to_owned();
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("DWG")
            .to_ascii_uppercase();
        let label = bc
            .outcomes
            .get(idx)
            .filter(|entry| entry.path == *p)
            .map_or_else(
                || fname.clone(),
                |entry| format!("{fname} · {}", entry.status),
            );
        #[cfg(not(target_arch = "wasm32"))]
        let label = if let Some(info) = bc.prepared.as_ref().and_then(|p0| p0.labels.get(p)) {
            format!("{label} · {info}")
        } else {
            label
        };
        queue_rows = queue_rows.push(
            container(
                row![
                    text(format!("{:02}", idx + 1))
                        .size(11.5)
                        .font(mono_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextMuted.ui(theme))
                        .width(Length::Fixed(28.0)),
                    text(label)
                        .size(12.5)
                        .font(mono_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextPrimary.ui(theme))
                        .width(Fill),
                    badge(
                        theme,
                        ext,
                        ColorToken::TextSecondary,
                        ColorToken::BgRaised,
                        true
                    ),
                    action_button(
                        theme,
                        "移除",
                        None,
                        ButtonTone::Subtle,
                        Some(send(Message::RemoveInput(idx))),
                    ),
                ]
                .spacing(10)
                .align_y(alignment::Vertical::Center),
            )
            .width(Fill)
            .padding([8, 12])
            .style(move |_| {
                surface_style(
                    theme,
                    ColorToken::BgRaised,
                    Some(ColorToken::Border),
                    radius,
                )
            }),
        );
    }

    let queue_card = container(
        column![
            row![
                text(format!("待转换队列（{total} 张图纸）"))
                    .size(13)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.ui(theme)),
                Space::new().width(Fill),
                checkbox(bc.preview_only)
                    .label("仅识别预览，暂不导出")
                    .size(14)
                    .text_size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .on_toggle(|v| send(Message::TogglePreviewOnly(v))),
            ]
            .align_y(alignment::Vertical::Center),
            scrollable(queue_rows).height(Length::Fixed(340.0)),
        ]
        .spacing(12),
    )
    .width(Fill)
    .padding(16)
    .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border));

    let mut parts = column![stepper, configs_row];
    #[cfg(not(target_arch = "wasm32"))]
    {
        let options: Element<'_, AppMessage> = if let Some(set) = &bc.prepared {
            row![
                text(format!(
                    "已选 {} 幅 · 原清单待核 {} 幅 · 筛选排除 {} 幅",
                    bc.inputs.len(),
                    set.warnings,
                    set.excluded
                ))
                .size(12)
                .color(ColorToken::TextPrimary.ui(theme))
                .width(Fill),
                pid_tooltip(
                    theme,
                    action_button(
                        theme,
                        "查看分幅清单",
                        None,
                        ButtonTone::Secondary,
                        Some(send(Message::OpenFrameList))
                    ),
                    "查看图签、源坐标和跨界实体，核对每幅的归属",
                    iced::widget::tooltip::Position::Bottom
                ),
                action_button(
                    theme,
                    "返回原图",
                    None,
                    ButtonTone::Secondary,
                    Some(send(Message::RestoreOriginals))
                ),
            ]
            .spacing(10)
            .align_y(alignment::Vertical::Center)
            .into()
        } else if bc.preparing.is_some() {
            row![
                text("正在核对图框与来源，请稍候…")
                    .size(13)
                    .color(ColorToken::TextPrimary.ui(theme))
                    .width(Fill),
                action_button(
                    theme,
                    "取消分幅",
                    None,
                    ButtonTone::Secondary,
                    Some(send(Message::CancelBatch))
                ),
            ]
            .align_y(alignment::Vertical::Center)
            .into()
        } else {
            row![
                pid_tooltip(
                    theme,
                    action_button(
                        theme,
                        "自动分幅预览",
                        None,
                        ButtonTone::Secondary,
                        Some(send(Message::PrepareFrames))
                    ),
                    "按物理图框生成独立副本，保留原始图纸",
                    iced::widget::tooltip::Position::Bottom
                ),
                checkbox(bc.process_only)
                    .label("仅工艺及自控图")
                    .text_size(12)
                    .size(14)
                    .on_toggle(|v| send(Message::FilterProcess(v))),
                text("多幅合图可先分幅，再移除不需要的图幅。")
                    .size(12)
                    .color(ColorToken::TextMuted.ui(theme)),
            ]
            .spacing(14)
            .align_y(alignment::Vertical::Center)
            .into()
        };
        parts = parts.push(options);
    }

    parts = parts.push(queue_card);
    if let Some(reason) = &bc.status_error {
        parts = parts.push(text(reason).size(12).color(ColorToken::Danger.ui(theme)));
    }
    let body = scrollable(parts.spacing(16).padding([18, 24]).width(Fill)).height(Fill);

    PosReport::owned(
        "PID_BATCH:queue_ready".to_owned(),
        column![header, body].width(Fill).height(Fill),
    )
    .into()
}

/// S01b：批量转换进度与容错取消态。
fn progress_view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let bc = &app.pid_shell.batch_convert;
    let total = bc.inputs.len();
    let done = bc.results.len();
    let radius = NumberToken::RadiusSm.value(theme);

    let header = container(
        row![
            column![
                text("批量转换 · 正在识别与映射")
                    .size(23)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.ui(theme)),
                text(format!("1. 正在识别与映射（已完成 {done}/{total} 张图纸，损坏文件将自动跳过并保留摘要）"))
                    .size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.ui(theme)),
            ]
            .spacing(4),
            Space::new().width(Fill),
            pid_tooltip(theme, action_button(
                theme,
                "取消转换",
                Some(include_bytes!("../../../assets/icons/ui/close.svg")),
                ButtonTone::Secondary,
                Some(send(Message::CancelBatch)),
            ), "中止剩余图纸转换，已识别部分不会丢失", iced::widget::tooltip::Position::Bottom),
        ]
        .spacing(12)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([8, 16]);

    let props_summary = short_name(&bc.external_props_path, "未挂载");
    let map_summary = short_name(&bc.class_map_path, "企业默认库");
    let card = container(
        column![
            workflow_stepper(theme, 1, false),
            text(format!(
                "正在逐图提取图元、配对位号与推断管路连通性（{total} 张）…"
            ))
            .size(14)
            .font(ui_font(theme, font::Weight::Semibold))
            .color(ColorToken::TextPrimary.ui(theme)),
            iced::widget::progress_bar(0.0..=total.max(1) as f32, done as f32)
                .girth(6)
                .style(move |_| iced::widget::progress_bar::Style {
                    background: ColorToken::BgRaised.ui(theme).into(),
                    bar: ColorToken::Accent.ui(theme).into(),
                    border: iced::Border::default().rounded(3),
                }),
            container(
                row![
                    text(format!(
                        "生效配置：属性表 {props_summary} · 符号映射 {map_summary}"
                    ))
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.ui(theme)),
                    Space::new().width(Fill),
                    text("单图读取异常不会中断其余批次")
                        .size(11)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextMuted.ui(theme)),
                ]
                .align_y(alignment::Vertical::Center),
            )
            .width(Fill)
            .padding([8, 12])
            .style(move |_| surface_style(
                theme,
                ColorToken::BgRaised,
                Some(ColorToken::Border),
                radius
            )),
        ]
        .spacing(14),
    )
    .width(Length::Fixed(760.0))
    .padding(24)
    .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border));

    let main_area = container(card)
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill)
        .padding(24);

    PosReport::owned(
        "PID_BATCH:progress".to_owned(),
        column![header, main_area].width(Fill).height(Fill),
    )
    .into()
}

fn empty_view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let bc = &app.pid_shell.batch_convert;
    let radius = NumberToken::RadiusSm.value(theme);
    let md_radius = NumberToken::RadiusMd.value(theme);

    let header = container(
        row![
            text("批量转换")
                .size(23)
                .font(ui_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextPrimary.ui(theme)),
            Space::new().width(Fill),
            action_button(
                theme,
                if bc.recent_batches.is_empty() {
                    "最近记录".to_owned()
                } else {
                    format!("最近记录 ({})", bc.recent_batches.len())
                },
                Some(include_bytes!("../../../assets/icons/ui/list.svg")),
                ButtonTone::Secondary,
                (!bc.recent_batches.is_empty()).then(|| send(Message::ToggleRecent)),
            ),
        ]
        .spacing(12)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([8, 16]);

    let mut dz_col = column![
        container(icon_tinted(
            include_bytes!("../../../assets/icons/ui/import.svg"),
            22.0,
            theme,
            ColorToken::Accent,
        ))
        .width(48)
        .height(48)
        .center_x(48)
        .center_y(48)
        .style(move |_| surface_style(theme, ColorToken::AccentSoft, None, md_radius)),
        text("拖入 DWG 或 DXF 图纸开始转换")
            .size(15)
            .font(ui_font(theme, font::Weight::Semibold))
            .color(ColorToken::TextPrimary.ui(theme)),
        text("支持单图、多选或整套图纸目录 · 仅支持 .dwg / .dxf 存量图纸")
            .size(12)
            .font(ui_font(theme, font::Weight::Normal))
            .color(ColorToken::TextSecondary.ui(theme)),
        row![
            action_button(
                theme,
                "选择图纸文件",
                Some(include_bytes!("../../../assets/icons/ui/doc.svg")),
                ButtonTone::Primary,
                Some(send(Message::PickFiles)),
            ),
            action_button(
                theme,
                "选择文件夹",
                Some(include_bytes!("../../../assets/icons/ui/folder_open.svg")),
                ButtonTone::Secondary,
                Some(send(Message::PickFolder)),
            ),
        ]
        .spacing(10),
    ]
    .spacing(10)
    .align_x(alignment::Horizontal::Center);

    #[cfg(not(target_arch = "wasm32"))]
    {
        dz_col = dz_col.push(action_button(
            theme,
            "新建项目（空文件夹）",
            None,
            ButtonTone::Secondary,
            Some(send(Message::NewProject)),
        ));
        if let Some(dir) = &bc.project_dir {
            dz_col = dz_col.push(
                text(format!(
                    "已创建 {}。请将项目 DWG 保存到此目录，再选择该文件夹导入。",
                    dir.display()
                ))
                .size(12),
            );
        }
    }
    if !bc.inputs.is_empty() {
        let mut list = column![].spacing(4);
        for (idx, p) in bc.inputs.iter().take(6).enumerate() {
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("file")
                .to_owned();
            list = list.push(
                row![
                    text(name)
                        .size(11.5)
                        .font(mono_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextPrimary.ui(theme)),
                    Space::new().width(Fill),
                    button(
                        text("移除")
                            .size(11)
                            .font(ui_font(theme, font::Weight::Normal))
                            .color(ColorToken::TextMuted.ui(theme)),
                    )
                    .padding([2, 6])
                    .style(bare_button)
                    .on_press(send(Message::RemoveInput(idx))),
                ]
                .align_y(alignment::Vertical::Center),
            );
        }
        if bc.inputs.len() > 6 {
            list = list.push(
                text(format!("…以及其他 {} 个图纸文件", bc.inputs.len() - 6))
                    .size(11)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextMuted.ui(theme)),
            );
        }
        dz_col = dz_col.push(
            container(
                column![
                    row![
                        text(format!("已加入待转换队列：{} 张图纸", bc.inputs.len()))
                            .size(12)
                            .font(ui_font(theme, font::Weight::Semibold))
                            .color(ColorToken::Accent.ui(theme)),
                        Space::new().width(Fill),
                        button(
                            text("清空列表")
                                .size(11)
                                .font(ui_font(theme, font::Weight::Normal))
                                .color(ColorToken::Danger.ui(theme)),
                        )
                        .padding(0)
                        .style(bare_button)
                        .on_press(send(Message::ClearInputs)),
                    ]
                    .align_y(alignment::Vertical::Center),
                    list,
                ]
                .spacing(6),
            )
            .width(Fill)
            .padding([10, 14])
            .style(move |_| {
                surface_style(theme, ColorToken::BgPanel, Some(ColorToken::Border), radius)
            }),
        );
    }

    let dropzone = container(dz_col)
        .width(Fill)
        .padding([28, 24])
        .align_x(alignment::Horizontal::Center)
        .style(move |_| {
            surface_style(
                theme,
                ColorToken::BgRaised,
                Some(ColorToken::BorderStrong),
                md_radius,
            )
        });

    let short_name = |raw: &str, fallback: &str| -> String {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            fallback.to_owned()
        } else {
            Path::new(trimmed)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(trimmed)
                .to_owned()
        }
    };
    let props_summary = short_name(&bc.external_props_path, "未挂载");
    let map_summary = short_name(&bc.class_map_path, "企业默认库");
    let out_summary = if bc.preview_only || bc.output_dir.trim().is_empty() {
        "仅预览".to_owned()
    } else {
        short_name(&bc.output_dir, "已指定")
    };
    let collapsed_summary = format!(
        "可选增强：属性表（{props_summary}）· 符号映射（{map_summary}）· 导出图框（A1 默认）· 输出（{out_summary}）"
    );

    let collapsed_bar = button(
        container(
            row![
                icon_tinted(
                    if bc.show_optional {
                        include_bytes!("../../../assets/icons/ui/tri_down.svg")
                    } else {
                        include_bytes!("../../../assets/icons/ui/tri_right.svg")
                    },
                    12.0,
                    theme,
                    ColorToken::TextSecondary,
                ),
                text(collapsed_summary)
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::TextSecondary.ui(theme)),
                super::style::pid_tooltip(
                    theme,
                    icon_tinted(
                        include_bytes!("../../../assets/icons/ui/info.svg"),
                        12.0,
                        theme,
                        ColorToken::TextMuted,
                    ),
                    "未挂载外部表时自动按内置工业标准识别",
                    iced::widget::tooltip::Position::Top,
                ),
                Space::new().width(Fill),
                text(if bc.show_optional {
                    "收起配置"
                } else {
                    "选图后可预览配置再开始"
                })
                .size(11)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextMuted.ui(theme)),
            ]
            .spacing(8)
            .align_y(alignment::Vertical::Center),
        )
        .width(Fill)
        .padding([8, 10])
        .style(move |_| {
            surface_style(
                theme,
                ColorToken::BgRaised,
                Some(ColorToken::Border),
                radius,
            )
        }),
    )
    .width(Fill)
    .padding(0)
    .style(bare_button)
    .on_press(send(Message::ToggleOptional));

    let mut drop_card_col = column![dropzone, collapsed_bar].spacing(14);

    if bc.show_optional {
        let mut optional_configs = column![
            config_row(
                theme,
                radius,
                "外置工程属性表",
                "可选：.xlsx / .csv / .tsv / .json",
                &bc.external_props_path,
                Message::ExternalPropsChanged,
                Message::PickExternalProps,
                Some(
                    checkbox(bc.ppt_routing)
                        .label("温压属性自动匹配")
                        .size(14)
                        .text_size(11.5)
                        .font(ui_font(theme, font::Weight::Normal))
                        .on_toggle(|v| send(Message::TogglePptRouting(v)))
                        .into(),
                ),
            ),
            config_row(
                theme,
                radius,
                "图例类别映射表",
                "默认内置工程标准映射规则",
                &bc.class_map_path,
                Message::ClassMapChanged,
                Message::PickClassMap,
                None,
            ),
            config_row(
                theme,
                radius,
                "双产物输出目录（.pid + XML）",
                "留空则先仅识别预览，可后续导出",
                &bc.output_dir,
                Message::OutputDirChanged,
                Message::PickOutputDir,
                None,
            ),
            row![
                Space::new().width(Fill),
                button(
                    text(if bc.show_advanced {
                        "收起种子模板设置"
                    } else {
                        "展开种子模板设置"
                    })
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::Accent.ui(theme)),
                )
                .padding(0)
                .style(bare_button)
                .on_press(send(Message::ToggleAdvanced)),
            ],
        ]
        .spacing(10);

        if bc.show_advanced {
            optional_configs = optional_configs.push(config_row(
                theme,
                radius,
                "种子模板文件",
                "默认内置工程空白模板",
                &bc.seed_pid_path,
                Message::SeedPidChanged,
                Message::PickSeedPid,
                None,
            ));
        }
        drop_card_col = drop_card_col.push(optional_configs);
    }

    if !bc.inputs.is_empty() {
        let can_start = !bc.running;
        let action_row = row![
            checkbox(bc.preview_only)
                .label("仅识别预览，暂不导出")
                .size(14)
                .text_size(12)
                .font(ui_font(theme, font::Weight::Normal))
                .on_toggle(|v| send(Message::TogglePreviewOnly(v))),
            Space::new().width(Fill),
            action_button(
                theme,
                if bc.running {
                    "正在识别与转换…"
                } else {
                    "开始识别与转换"
                },
                Some(include_bytes!("../../../assets/icons/ui/check.svg")),
                if can_start {
                    ButtonTone::Primary
                } else {
                    ButtonTone::Subtle
                },
                can_start.then(|| send(Message::StartBatch)),
            ),
        ]
        .spacing(12)
        .align_y(alignment::Vertical::Center);
        drop_card_col = drop_card_col.push(action_row);
    }

    if let Some(ref err) = bc.status_error {
        drop_card_col = drop_card_col.push(
            container(
                text(err)
                    .size(12)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::Danger.ui(theme)),
            )
            .width(Fill)
            .padding([10, 12])
            .style(move |_| card_style(theme, ColorToken::DangerSoft, ColorToken::Danger)),
        );
    }

    let drop_card = container(drop_card_col)
        .width(Length::Fixed(760.0))
        .padding(20)
        .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border));

    let recent_header = row![
        text("继续最近工作")
            .size(12.5)
            .font(ui_font(theme, font::Weight::Semibold))
            .color(ColorToken::TextPrimary.ui(theme)),
        Space::new().width(Fill),
        text("最近批次仅恢复输入与输出目录，已保存的核对结果随图读取")
            .size(11)
            .font(ui_font(theme, font::Weight::Normal))
            .color(ColorToken::TextMuted.ui(theme)),
    ]
    .align_y(alignment::Vertical::Center);

    let mut recent_col = column![recent_header].spacing(10);
    if let Some(reason) = &bc.history_error {
        recent_col = recent_col.push(text(reason).size(12).color(ColorToken::Danger.ui(theme)));
    }
    if bc.recent_batches.is_empty() {
        recent_col = recent_col.push(
            container(
                row![
                    text("暂无最近转换批次")
                        .size(12)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextMuted.ui(theme)),
                    Space::new().width(Fill),
                    button(
                        text("打开 SPPID 文件 →")
                            .size(11.5)
                            .font(ui_font(theme, font::Weight::Medium))
                            .color(ColorToken::Accent.ui(theme)),
                    )
                    .padding([2, 6])
                    .style(bare_button)
                    .on_press(AppMessage::PidShell(ShellMessage::Show(
                        PidScreen::SppidFiles
                    ))),
                ]
                .align_y(alignment::Vertical::Center),
            )
            .width(Fill)
            .padding([10, 12])
            .style(move |_| {
                surface_style(
                    theme,
                    ColorToken::BgRaised,
                    Some(ColorToken::Border),
                    radius,
                )
            }),
        );
    } else {
        let limit = if bc.show_recent {
            bc.recent_batches.len()
        } else {
            3
        };
        for (idx, r) in bc.recent_batches.iter().take(limit).enumerate() {
            recent_col = recent_col.push(
                button(
                    container(
                        row![
                            container(Space::new()).width(7).height(7).style(move |_| {
                                surface_style(theme, ColorToken::Accent, None, 3.5)
                            }),
                            column![
                                text(r.label.clone())
                                    .size(12.5)
                                    .font(ui_font(theme, font::Weight::Semibold))
                                    .color(ColorToken::TextPrimary.ui(theme)),
                                text(format!("共 {} 张图纸 · 恢复输入后重新预检", r.file_count))
                                    .size(11)
                                    .font(mono_font(theme, font::Weight::Normal))
                                    .color(ColorToken::TextSecondary.ui(theme)),
                            ]
                            .spacing(2),
                            Space::new().width(Fill),
                            text("恢复队列 →")
                                .size(11.5)
                                .font(ui_font(theme, font::Weight::Medium))
                                .color(ColorToken::Amber.ui(theme)),
                        ]
                        .spacing(10)
                        .align_y(alignment::Vertical::Center),
                    )
                    .width(Fill)
                    .padding([10, 14])
                    .style(move |_| {
                        surface_style(
                            theme,
                            ColorToken::BgRaised,
                            Some(ColorToken::Border),
                            radius,
                        )
                    }),
                )
                .width(Fill)
                .padding(0)
                .style(bare_button)
                .on_press(send(Message::RestoreRecent(idx))),
            );
        }
    }

    let recent_card = container(recent_col)
        .width(Length::Fixed(760.0))
        .padding([16, 20])
        .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border));

    let main_area = scrollable(
        container(
            column![drop_card, recent_card]
                .spacing(16)
                .align_x(alignment::Horizontal::Center),
        )
        .width(Fill)
        .padding([28, 32])
        .center_x(Fill),
    )
    .height(Fill);

    PosReport::owned(
        "PID_BATCH:empty".to_owned(),
        column![header, main_area].width(Fill).height(Fill),
    )
    .into()
}

fn workflow_stepper<'a>(
    theme: crate::ui::style::pid_tokens::PidTheme,
    active_step: u8,
    allow_back_to_import: bool,
) -> Element<'a, AppMessage> {
    let radius = NumberToken::RadiusSm.value(theme);
    let step_pill =
        |num: u8, label: &'static str, on_press: Option<AppMessage>| -> Element<'a, AppMessage> {
            let is_current = active_step == num;
            let is_done = active_step > num;
            let fg = if is_current {
                ColorToken::Accent
            } else if is_done {
                ColorToken::Success
            } else {
                ColorToken::TextMuted
            };
            let bg = if is_current {
                ColorToken::AccentSoft
            } else if is_done {
                ColorToken::SuccessSoft
            } else {
                ColorToken::BgRaised
            };
            let chip = container(
                row![
                    text(format!("{num}"))
                        .size(11)
                        .font(mono_font(theme, font::Weight::Semibold))
                        .color(fg.ui(theme)),
                    text(label)
                        .size(11.5)
                        .font(ui_font(
                            theme,
                            if is_current {
                                font::Weight::Semibold
                            } else {
                                font::Weight::Medium
                            },
                        ))
                        .color(if is_current || is_done {
                            fg.ui(theme)
                        } else {
                            ColorToken::TextSecondary.ui(theme)
                        }),
                ]
                .spacing(6)
                .align_y(alignment::Vertical::Center),
            )
            .padding([5, 10])
            .style(move |_| {
                surface_style(
                    theme,
                    bg,
                    Some(if is_current {
                        ColorToken::Accent
                    } else {
                        ColorToken::Border
                    }),
                    radius,
                )
            });

            if let Some(msg) = on_press {
                button(chip)
                    .padding(0)
                    .style(bare_button)
                    .on_press(msg)
                    .into()
            } else {
                chip.into()
            }
        };

    container(
        row![
            step_pill(
                1,
                "批量导入与规则配置",
                allow_back_to_import.then(|| send(Message::BackToImport)),
            ),
            icon_tinted(
                include_bytes!("../../../assets/icons/ui/arrow_long_right.svg"),
                14.0,
                theme,
                ColorToken::TextMuted,
            ),
            step_pill(2, "识别结果与预检清单", None),
            icon_tinted(
                include_bytes!("../../../assets/icons/ui/arrow_long_right.svg"),
                14.0,
                theme,
                ColorToken::TextMuted,
            ),
            step_pill(3, "逐图核对 / 批量导出", None),
        ]
        .spacing(8)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([8, 12])
    .style(move |_| {
        surface_style(
            theme,
            ColorToken::BgRaised,
            Some(ColorToken::Border),
            radius,
        )
    })
    .into()
}

/// An edited review may have fixed a duplicate or introduced one since recognition.
#[derive(Clone, Copy, Debug)]
pub(super) struct ReviewCounts {
    high: usize,
    medium: usize,
    low: usize,
    pub(super) duplicates: usize,
}

impl ReviewCounts {
    pub(super) fn pending(self) -> usize {
        self.medium + self.low
    }
}

pub(super) fn review_counts(app: &OpenCADStudio, row: &BatchSheetRow) -> ReviewCounts {
    if let Some(i) = export_modal::matching_tab(app, &row.path) {
        let t = &app.tabs[i];
        let source = review_source(app, i);
        if source == Some(None)
            || (source.is_none() && crate::io::pid_convert::promote::is_reviewed(&t.scene.document))
        {
            return author_counts(&t.scene.document);
        }
    }
    ReviewCounts {
        high: row.high_count,
        medium: row.medium_count,
        low: row.low_count,
        duplicates: row.duplicate_count,
    }
}

fn author_counts(doc: &document::Document) -> ReviewCounts {
    let stats = crate::io::pid_convert::summarize_author_review(doc);
    ReviewCounts {
        high: stats.high + stats.confirmed,
        medium: stats.medium,
        low: stats.low,
        duplicates: stats
            .duplicated_tags
            .max(usize::from(crate::pid::propagate::gate_save(doc).is_err())),
    }
}

fn results_view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let bc = &app.pid_shell.batch_convert;

    let total = bc.results.len();
    let failed = bc.results.iter().filter(|r| r.error.is_some()).count();
    let counts: Vec<_> = bc.results.iter().map(|r| review_counts(app, r)).collect();
    let exportable = |i: usize| {
        let r = &bc.results[i];
        r.strict_ok
            && r.error.is_none()
            && counts[i].duplicates == 0
            && bc.source_versions.contains_key(&r.path)
    };
    let exportable_count = (0..bc.results.len()).filter(|&i| exportable(i)).count();
    let review_count = counts.iter().filter(|r| r.pending() > 0).count();
    let dup_count = counts.iter().filter(|c| c.duplicates > 0).count();
    let fallback_sheets = bc.results.iter().filter(|r| r.fallback_count > 0).count();
    let total_syms: usize = counts.iter().map(|r| r.high + r.pending()).sum();
    let dxf_n = bc.results.iter().filter(|r| r.format_tag == "DXF").count();
    let dwg_n = bc.results.iter().filter(|r| r.format_tag == "DWG").count();
    let pid_n = bc
        .results
        .iter()
        .filter(|r| r.format_tag == "裸 .pid")
        .count();

    let format_desc = if pid_n > 0 {
        format!("DXF {dxf_n} / DWG {dwg_n} / 裸 .pid {pid_n}")
    } else {
        format!("DXF {dxf_n} / DWG {dwg_n}")
    };

    let width = app.pid_shell.window().map_or(1600., |size| size.0)
        - app.pid_shell.nav_width_for(PidScreen::BatchConvert);
    let compact = width < 1140.;
    let tight = width < 920.;
    let actions = row![
        action_button(
            theme,
            if bc.cancelled {
                "返回队列重新开始"
            } else {
                "添加/替换图纸"
            },
            Some(include_bytes!("../../../assets/icons/ui/plus.svg")),
            ButtonTone::Secondary,
            Some(send(Message::BackToImport)),
        ),
        action_button(
            theme,
            {
                let notes = bc.mapping_sources.iter().filter(|s| s.is_text()).count();
                if notes == 0 {
                    format!("图例映射 · {} 处", bc.mapping_sources.len())
                } else {
                    format!(
                        "图例映射 · {} 处 · {notes} 条原文",
                        bc.mapping_sources.len() - notes
                    )
                }
            },
            None,
            ButtonTone::Secondary,
            Some(AppMessage::PidShell(super::Message::Mapping(
                super::mapping::Message::FromBatch
            )))
        ),
        action_button(
            theme,
            "属性表预览",
            Some(include_bytes!("../../../assets/icons/ui/preview.svg")),
            ButtonTone::Secondary,
            Some(send(Message::OpenPropsPreview)),
        ),
        pid_tooltip(
            theme,
            action_button(
                theme,
                "批量导出 .pid + XML",
                Some(include_bytes!("../../../assets/icons/ui/file_export.svg")),
                ButtonTone::Primary,
                (exportable_count > 0).then(|| send(Message::OpenBatchExport)),
            ),
            if exportable_count == 0 {
                "当前没有可导出图纸，请修复读取或重号问题后重新识别"
            } else {
                "将已通过预检的图纸批量导出为智能图纸与 XML"
            },
            iced::widget::tooltip::Position::Bottom,
        ),
    ]
    .spacing(8)
    .align_y(alignment::Vertical::Center)
    .wrap();
    let heading = column![
        text("批量转换")
            .size(if compact { 21 } else { 28 })
            .font(ui_font(theme, font::Weight::Bold))
            .color(ColorToken::TextPrimary.ui(theme)),
        text(format!(
            "{} · {total} 张图纸 · {format_desc}",
            if bc.batch_label.is_empty() {
                "当前批次"
            } else {
                &bc.batch_label
            }
        ))
        .size(12)
        .font(ui_font(theme, font::Weight::Normal))
        .color(ColorToken::TextSecondary.ui(theme))
        .wrapping(iced::widget::text::Wrapping::None)
        .ellipsis(iced::widget::text::Ellipsis::End),
    ]
    .spacing(2)
    .width(Fill);
    let header: Element<'_, AppMessage> = if compact {
        column![heading, actions].spacing(6).into()
    } else {
        row![heading, container(actions).width(665)]
            .spacing(10)
            .align_y(alignment::Vertical::Center)
            .into()
    };
    let header = container(header).padding([4, 12]).width(Fill);

    let facets = [
        (
            BatchFacet::All,
            "全部图纸",
            total,
            ColorToken::TextPrimary,
            include_bytes!("../../../assets/icons/ui/pid_sheets.svg").as_slice(),
        ),
        (
            BatchFacet::HasDuplicate,
            "重号阻断",
            dup_count,
            ColorToken::Danger,
            include_bytes!("../../../assets/icons/ui/warning_triangle.svg").as_slice(),
        ),
        (
            BatchFacet::NeedsReview,
            "需复核",
            review_count,
            ColorToken::Amber,
            include_bytes!("../../../assets/icons/ui/pid_inspect.svg").as_slice(),
        ),
        (
            BatchFacet::HasFallback,
            "兜底映射",
            fallback_sheets,
            ColorToken::TextSecondary,
            include_bytes!("../../../assets/icons/ui/pid_layers.svg").as_slice(),
        ),
        (
            BatchFacet::Exportable,
            "可导出",
            exportable_count,
            ColorToken::Success,
            include_bytes!("../../../assets/icons/ui/check.svg").as_slice(),
        ),
    ];
    let mut sidebar = column![text("预检状态")
        .size(if compact { 15 } else { 19 })
        .font(ui_font(theme, font::Weight::Bold))
        .color(ColorToken::TextPrimary.ui(theme)),]
    .spacing(if compact { 5 } else { 12 })
    .padding(if compact { 8 } else { 14 });
    let mut current = "全部图纸";
    for (facet, label, count, tone, glyph) in facets {
        let active = bc.facet == facet;
        if active {
            current = label;
        }
        let ink = if active {
            ColorToken::Accent
        } else {
            ColorToken::TextPrimary
        };
        let face = row![
            icon_tinted(
                glyph,
                if tight { 14. } else { 17. },
                theme,
                if active { ink } else { tone }
            ),
            text(label)
                .font(ui_font(
                    theme,
                    if active {
                        font::Weight::Bold
                    } else {
                        font::Weight::Medium
                    }
                ))
                .size(if tight { 12 } else { 14 })
                .color(ink.ui(theme))
                .width(Fill),
            text(count.to_string())
                .font(mono_font(theme, font::Weight::Bold))
                .size(if tight { 12 } else { 14 })
                .color((if active { ink } else { tone }).ui(theme))
        ]
        .spacing(if tight { 4 } else { 9 })
        .align_y(alignment::Vertical::Center);
        sidebar = sidebar.push(PosReport::owned(
            format!("PID_BATCH:facet:{facet:?}"),
            button(
                container(face)
                    .width(Fill)
                    .center_y(if compact { 35 } else { 51 })
                    .padding([0, if tight { 5 } else { 12 }]),
            )
            .width(Fill)
            .padding(0)
            .style(move |_, state| button::Style {
                background: if active {
                    Some(iced::Background::Color(ColorToken::BgPanel.ui(theme)))
                } else if matches!(state, button::Status::Hovered | button::Status::Pressed) {
                    Some(iced::Background::Color(ColorToken::AccentSoft.ui(theme)))
                } else {
                    None
                },
                border: iced::Border {
                    radius: 11.0.into(),
                    width: if active { 1. } else { 0. },
                    color: ColorToken::Border.ui(theme),
                },
                ..Default::default()
            })
            .on_press(send(Message::SetFacet(facet))),
        ));
    }
    let overlap = bc
        .results
        .iter()
        .enumerate()
        .filter(|(i, r)| r.fallback_count > 0 && counts[*i].pending() > 0)
        .count();
    if overlap > 0 {
        sidebar = sidebar.push(
            text(format!("需复核中有 {overlap} 张含兜底映射"))
                .size(11)
                .color(ColorToken::TextSecondary.ui(theme)),
        );
    }
    sidebar = sidebar.push(
        text("本批图纸")
            .size(14)
            .font(ui_font(theme, font::Weight::Semibold))
            .color(ColorToken::TextPrimary.ui(theme)),
    );
    for (label, value, unit) in [
        ("DWG", dwg_n, "张"),
        ("DXF", dxf_n, "张"),
        ("PID", pid_n, "张"),
        ("识别符号", total_syms, "个"),
    ] {
        if label == "PID" && value == 0 {
            continue;
        }
        sidebar = sidebar.push(
            row![
                text(label)
                    .size(12)
                    .width(Fill)
                    .color(ColorToken::TextSecondary.ui(theme)),
                text(format!("{value} {unit}"))
                    .size(12)
                    .font(ui_font(theme, font::Weight::Bold))
                    .color(ColorToken::TextPrimary.ui(theme))
            ]
            .spacing(4),
        );
    }
    if let Some(idx) = counts.iter().position(|n| n.duplicates > 0) {
        let sheet = &bc.results[idx];
        sidebar = sidebar.push(
            container(
                column![
                    text("重号阻断")
                        .size(13)
                        .color(ColorToken::Danger.ui(theme)),
                    text(format!(
                        "{} · {} 处",
                        sheet.file_name, counts[idx].duplicates
                    ))
                    .size(12)
                    .color(ColorToken::TextPrimary.ui(theme)),
                    action_button(
                        theme,
                        "去核对",
                        None,
                        ButtonTone::Subtle,
                        sheet
                            .error
                            .is_none()
                            .then(|| send(Message::OpenForReview(idx)))
                    )
                ]
                .spacing(6),
            )
            .width(Fill)
            .padding(10)
            .style(move |_| surface_style(theme, ColorToken::BgPanel, None, 12.)),
        );
    }
    let filters = container(scrollable(sidebar).height(Fill))
        .height(Fill)
        .width(if tight {
            146
        } else if compact {
            184
        } else if width < 1380. {
            216
        } else {
            277
        })
        .style(move |_| card_style(theme, ColorToken::BgHover, ColorToken::Border));
    let q = bc.search_query.trim().to_ascii_lowercase();
    let filtered: Vec<(usize, &BatchSheetRow)> = bc
        .results
        .iter()
        .enumerate()
        .filter(|(i, r)| match bc.facet {
            BatchFacet::All => true,
            BatchFacet::Failed => r.error.is_some(),
            BatchFacet::NeedsReview => counts[*i].pending() > 0,
            BatchFacet::HasFallback => r.fallback_count > 0,
            BatchFacet::HasDuplicate => counts[*i].duplicates > 0,
            BatchFacet::Exportable => exportable(*i),
        })
        .filter(|(_, r)| {
            q.is_empty()
                || r.file_name.to_ascii_lowercase().contains(&q)
                || r.drawing_number.to_ascii_lowercase().contains(&q)
                || r.drawing_title.to_ascii_lowercase().contains(&q)
        })
        .collect();

    let filter_bar = container(
        row![
            text(current)
                .size(if compact { 16 } else { 20 })
                .font(ui_font(theme, font::Weight::Bold))
                .color(ColorToken::TextPrimary.ui(theme)),
            text(format!("{} 张", filtered.len()))
                .size(13)
                .color(ColorToken::TextSecondary.ui(theme)),
            Space::new().width(Fill),
            text_input("按图号或文件名搜索", &bc.search_query)
                .width(if tight {
                    170
                } else if compact {
                    210
                } else {
                    296
                })
                .size(13)
                .font(ui_font(theme, font::Weight::Normal))
                .padding([8, 12])
                .style(move |g, s| input_style(theme, g, s))
                .on_input(|v| send(Message::SearchChanged(v))),
        ]
        .spacing(10)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding(if compact { [8, 10] } else { [14, 18] });

    let tbl_header: Element<'_, AppMessage> = if compact {
        container(
            row![
                text("文件名与图签信息")
                    .size(12)
                    .color(ColorToken::TextSecondary.ui(theme))
                    .width(Fill),
                text("预检状态")
                    .size(12)
                    .color(ColorToken::TextSecondary.ui(theme))
                    .width(112),
                text("操作")
                    .size(12)
                    .color(ColorToken::TextSecondary.ui(theme))
                    .width(140),
            ]
            .spacing(6),
        )
        .width(Fill)
        .padding([8, 12])
        .style(move |_| surface_style(theme, ColorToken::BgRaised, None, 0.))
        .into()
    } else {
        container(
            row![
                text("文件名与图签信息")
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextSecondary.ui(theme))
                    .width(Length::FillPortion(3)),
                text("识别符号")
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextSecondary.ui(theme))
                    .width(Length::FillPortion(1)),
                text("高 / 中 / 低置信度")
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextSecondary.ui(theme))
                    .width(Length::FillPortion(2)),
                text("兜底映射")
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextSecondary.ui(theme))
                    .width(Length::FillPortion(1)),
                text("管段 / 管口")
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextSecondary.ui(theme))
                    .width(Length::FillPortion(1)),
                text("预检状态")
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextSecondary.ui(theme))
                    .width(Length::FillPortion(2)),
                text("操作")
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextSecondary.ui(theme))
                    .width(Length::Fixed(160.0)),
            ]
            .spacing(12)
            .align_y(alignment::Vertical::Center),
        )
        .width(Fill)
        .padding([10, 16])
        .style(move |_| surface_style(theme, ColorToken::BgRaised, Some(ColorToken::Border), 0.0))
        .into()
    };

    let mut rows_col = column![].width(Fill);
    for &(orig_idx, r) in &filtered {
        let status_badge = if let Some(ref err) = r.error {
            badge(
                theme,
                format!("处理失败 · {err}"),
                ColorToken::Danger,
                ColorToken::DangerSoft,
                false,
            )
        } else if counts[orig_idx].duplicates > 0 {
            badge(
                theme,
                format!("重号阻断 · {}", counts[orig_idx].duplicates),
                ColorToken::Danger,
                ColorToken::DangerSoft,
                false,
            )
        } else if !exportable(orig_idx) {
            badge(
                theme,
                "请重新识别",
                ColorToken::Amber,
                ColorToken::AmberSoft,
                false,
            )
        } else if counts[orig_idx].pending() > 0 {
            badge(
                theme,
                format!("待复核 {} 项", counts[orig_idx].pending()),
                ColorToken::Amber,
                ColorToken::AmberSoft,
                false,
            )
        } else {
            badge(
                theme,
                "预检通过",
                ColorToken::Success,
                ColorToken::SuccessSoft,
                false,
            )
        };
        let actions = row![
            PosReport::owned(
                format!("PID_BATCH:review:{orig_idx}"),
                pid_tooltip(
                    theme,
                    action_button(
                        theme,
                        "去核对",
                        None,
                        ButtonTone::Secondary,
                        r.error
                            .is_none()
                            .then(|| send(Message::OpenForReview(orig_idx))),
                    ),
                    if r.error.is_none() {
                        "打开单图核对界面，处理低置信或重号项"
                    } else {
                        "源文件损坏或已换版，请检查路径后重新导入"
                    },
                    iced::widget::tooltip::Position::Top
                )
            ),
            action_button(
                theme,
                "目录",
                None,
                ButtonTone::Subtle,
                Some(send(Message::OpenSheetDir(orig_idx))),
            ),
        ]
        .spacing(6)
        .width(if compact { 140 } else { 160 });
        let mut name = column![
            text(r.file_name.clone())
                .size(13)
                .font(mono_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextPrimary.ui(theme)),
            text(format!(
                "{}  {}  {}",
                r.format_tag, r.drawing_number, r.drawing_title
            ))
            .size(12)
            .font(ui_font(theme, font::Weight::Normal))
            .color(ColorToken::TextSecondary.ui(theme)),
        ]
        .spacing(4);
        let row_el: Element<'_, AppMessage> = if compact {
            name = name.push(
                text(format!(
                    "符号 {} · 高/中/低 {}/{}/{} · 兜底 {} · 管段/管口 {}/{}",
                    counts[orig_idx].high + counts[orig_idx].pending(),
                    r.high_count,
                    r.medium_count,
                    r.low_count,
                    r.fallback_count,
                    r.pipe_runs,
                    r.nozzle_count
                ))
                .size(11)
                .color(ColorToken::TextSecondary.ui(theme)),
            );
            row![
                name.width(Fill),
                container(status_badge).width(112),
                actions
            ]
            .spacing(6)
            .align_y(alignment::Vertical::Center)
            .into()
        } else {
            row![
                name.width(Length::FillPortion(3)),
                text(format!(
                    "{}",
                    counts[orig_idx].high + counts[orig_idx].pending()
                ))
                .size(12)
                .font(mono_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextPrimary.ui(theme))
                .width(Length::FillPortion(1)),
                text(format!(
                    "{} / {} / {}",
                    counts[orig_idx].high, counts[orig_idx].medium, counts[orig_idx].low
                ))
                .size(12)
                .font(mono_font(theme, font::Weight::Normal))
                .color(ColorToken::TextSecondary.ui(theme))
                .width(Length::FillPortion(2)),
                text(format!("{}", r.fallback_count))
                    .size(12)
                    .font(mono_font(theme, font::Weight::Normal))
                    .color(
                        if r.fallback_count > 0 {
                            ColorToken::Amber
                        } else {
                            ColorToken::TextSecondary
                        }
                        .ui(theme)
                    )
                    .width(Length::FillPortion(1)),
                text(format!("{} / {}", r.pipe_runs, r.nozzle_count))
                    .size(12)
                    .font(mono_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.ui(theme))
                    .width(Length::FillPortion(1)),
                container(status_badge).width(Length::FillPortion(2)),
                actions,
            ]
            .spacing(12)
            .align_y(alignment::Vertical::Center)
            .into()
        };
        rows_col = rows_col
            .push(
                container(row_el)
                    .width(Fill)
                    .padding(if compact { [10, 12] } else { [18, 16] }),
            )
            .push(
                container(Space::new())
                    .height(1)
                    .width(Fill)
                    .style(move |_| surface_style(theme, ColorToken::Border, None, 0.)),
            );
    }

    if bc.cancelled {
        for item in &bc.outcomes {
            rows_col = rows_col.push(
                text(format!("{} · {}", item.path.display(), item.status))
                    .size(12)
                    .color(ColorToken::TextSecondary.ui(theme)),
            );
        }
    }
    if filtered.is_empty() {
        rows_col = rows_col.push(
            container(
                text("当前筛选条件下无匹配图纸")
                    .size(12.5)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextMuted.ui(theme)),
            )
            .width(Fill)
            .padding(24)
            .center_x(Fill),
        );
    }

    let table_card = container(
        column![filter_bar, tbl_header, scrollable(rows_col).height(Fill)]
            .width(Fill)
            .height(Fill),
    )
    .width(Fill)
    .height(Fill)
    .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border));
    let mut content = column![].spacing(6).height(Fill);
    if failed > 0 || bc.status_error.is_some() {
        content = content.push(
            row![
                text(
                    bc.status_error
                        .as_deref()
                        .unwrap_or("请修复或替换失败的源图，再重新预检整批图纸。")
                )
                .width(Fill)
                .size(12)
                .color(ColorToken::Danger.ui(theme)),
                action_button(
                    theme,
                    "整批重新预检（不写出）",
                    None,
                    ButtonTone::Secondary,
                    Some(send(Message::RetryPreview))
                )
            ]
            .align_y(alignment::Vertical::Center),
        );
    }
    let body = container(
        content.push(
            row![filters, table_card]
                .spacing(if compact { 8 } else { 16 })
                .height(Fill),
        ),
    )
    .width(Fill)
    .height(Fill)
    .padding(iced::Padding {
        top: 6.,
        right: if compact { 10. } else { 24. },
        bottom: 6.,
        left: 4.,
    });

    PosReport::owned(
        "PID_BATCH:results".to_owned(),
        column![header, body].width(Fill).height(Fill),
    )
    .into()
}

pub(crate) fn props_preview_modal(app: &OpenCADStudio) -> Option<Element<'_, AppMessage>> {
    let modal = &app.pid_shell.batch_convert.props_preview;
    if !modal.open {
        return None;
    }
    let theme = app.pid_shell.theme;
    let radius = NumberToken::RadiusSm.value(theme);
    let md_radius = NumberToken::RadiusMd.value(theme);

    let header = container(
        row![
            column![
                text("外置工程属性表 · 模拟写入预览")
                    .size(16)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.ui(theme)),
                text(format!("来源：{}", modal.source_name))
                    .size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.ui(theme)),
            ]
            .spacing(3),
            Space::new().width(Fill),
            button(icon_tinted(
                include_bytes!("../../../assets/icons/ui/close.svg"),
                14.0,
                theme,
                ColorToken::TextSecondary,
            ))
            .padding(6)
            .style(bare_button)
            .on_press(send(Message::ClosePropsPreview)),
        ]
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([16, 20])
    .style(move |_| surface_style(theme, ColorToken::BgPanel, Some(ColorToken::Border), 0.0));

    let mut body = column![].spacing(12);
    if let Some(ref err) = modal.error {
        body = body.push(
            container(
                text(format!("解析外置表失败：{err}"))
                    .size(12)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::Danger.ui(theme)),
            )
            .width(Fill)
            .padding([10, 12])
            .style(move |_| card_style(theme, ColorToken::DangerSoft, ColorToken::Danger)),
        );
    } else {
        body = body.push(
            row![
                kpi_card(
                    theme,
                    "命中实体",
                    format!("{}", modal.matched_entities),
                    format!(
                        "设备/仪表 {} · 管线 {}",
                        modal.matched_equipment, modal.matched_lines
                    ),
                    ColorToken::TextPrimary,
                ),
                kpi_card(
                    theme,
                    "预计注入属性",
                    format!("{}", modal.inject_count),
                    "字段级对齐写入".to_owned(),
                    ColorToken::Accent,
                ),
                kpi_card(
                    theme,
                    "更新温压属性",
                    format!("{}", modal.ppt_count),
                    "自动匹配至工艺参数节点".to_owned(),
                    ColorToken::Success,
                ),
                kpi_card(
                    theme,
                    "未匹配孤立行",
                    format!("{}", modal.unmatched_keys.len()),
                    "自动跳过".to_owned(),
                    ColorToken::Amber,
                ),
            ]
            .spacing(10),
        );

        let tbl_hdr = container(
            row![
                text("位号 / 线号")
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextSecondary.ui(theme))
                    .width(Length::Fixed(135.0)),
                text("属性字段")
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextSecondary.ui(theme))
                    .width(Length::Fixed(120.0)),
                text("原值")
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextSecondary.ui(theme))
                    .width(Length::Fixed(85.0)),
                text("新值（注入）")
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextSecondary.ui(theme))
                    .width(Length::Fixed(115.0)),
                text("写入目标")
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextSecondary.ui(theme))
                    .width(Fill),
            ]
            .spacing(8),
        )
        .width(Fill)
        .padding([8, 12])
        .style(move |_| surface_style(theme, ColorToken::BgRaised, Some(ColorToken::Border), 0.0));

        let mut diff_rows = column![tbl_hdr];
        for (i, d) in modal.diffs.iter().enumerate() {
            let bg = if i % 2 == 0 {
                ColorToken::BgPanel
            } else {
                ColorToken::BgRaised
            };
            diff_rows = diff_rows.push(
                container(
                    row![
                        text(d.key.clone())
                            .size(11.5)
                            .font(mono_font(theme, font::Weight::Semibold))
                            .color(ColorToken::TextPrimary.ui(theme))
                            .width(Length::Fixed(135.0)),
                        text(d.field.clone())
                            .size(11.5)
                            .font(ui_font(theme, font::Weight::Normal))
                            .color(ColorToken::TextSecondary.ui(theme))
                            .width(Length::Fixed(120.0)),
                        text(d.old_val.clone())
                            .size(11.5)
                            .font(ui_font(theme, font::Weight::Normal))
                            .color(ColorToken::TextMuted.ui(theme))
                            .width(Length::Fixed(85.0)),
                        text(d.new_val.clone())
                            .size(11.5)
                            .font(mono_font(theme, font::Weight::Semibold))
                            .color(ColorToken::Accent.ui(theme))
                            .width(Length::Fixed(115.0)),
                        text(d.target.clone())
                            .size(11)
                            .font(mono_font(theme, font::Weight::Normal))
                            .color(ColorToken::TextSecondary.ui(theme))
                            .width(Fill),
                    ]
                    .spacing(8),
                )
                .width(Fill)
                .padding([7, 12])
                .style(move |_| surface_style(theme, bg, None, 0.0)),
            );
        }
        body = body.push(
            container(scrollable(diff_rows).height(Length::Fixed(260.0)))
                .width(Fill)
                .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border)),
        );

        if !modal.unmatched_keys.is_empty() {
            let preview_list = modal
                .unmatched_keys
                .iter()
                .take(5)
                .cloned()
                .collect::<Vec<_>>()
                .join("、");
            body = body.push(
                container(
                    text(format!(
                        "{} 行外置表位号在当前批次图纸中未找到（{}），本次将自动跳过。",
                        modal.unmatched_keys.len(),
                        preview_list
                    ))
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::Amber.ui(theme)),
                )
                .width(Fill)
                .padding([9, 12])
                .style(move |_| {
                    surface_style(
                        theme,
                        ColorToken::AmberSoft,
                        Some(ColorToken::Amber),
                        radius,
                    )
                }),
            );
        }
    }

    let footer = container(
        row![
            text("注：注入后仍保留单步 UNDO 回退能力，且不覆盖手工锁定字段")
                .size(11.5)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextMuted.ui(theme))
                .width(Fill),
            action_button(
                theme,
                "取消",
                None,
                ButtonTone::Secondary,
                Some(send(Message::ClosePropsPreview)),
            ),
            action_button(
                theme,
                format!("确认注入属性（{} 项）", modal.inject_count),
                None,
                ButtonTone::Primary,
                (modal.error.is_none() && modal.inject_count > 0)
                    .then(|| send(Message::ConfirmPropsApply)),
            ),
        ]
        .spacing(10)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([12, 20])
    .style(move |_| surface_style(theme, ColorToken::BgPanel, Some(ColorToken::Border), 0.0));

    let card = container(column![header, container(body).padding(20), footer].width(Fill))
        .width(Length::Fixed(720.0))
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
                .on_press(send(Message::ClosePropsPreview)),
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

    Some(PosReport::owned("PID_BATCH:props_preview".to_owned(), opaque(overlay)).into())
}

fn config_row<'a>(
    theme: crate::ui::style::pid_tokens::PidTheme,
    radius: f32,
    title: &'static str,
    placeholder: &'static str,
    val: &'a str,
    on_in: fn(String) -> Message,
    pick_msg: Message,
    extra: Option<Element<'a, AppMessage>>,
) -> Element<'a, AppMessage> {
    let mut r = row![
        text(title)
            .size(12)
            .font(ui_font(theme, font::Weight::Medium))
            .color(ColorToken::TextPrimary.ui(theme))
            .width(Length::Fixed(210.0)),
        text_input(placeholder, val)
            .size(12)
            .font(mono_font(theme, font::Weight::Normal))
            .padding([6, 10])
            .style(move |g, s| input_style(theme, g, s))
            .on_input(move |s| send(on_in(s))),
    ]
    .spacing(10)
    .align_y(alignment::Vertical::Center);
    if let Some(ex) = extra {
        r = r.push(ex);
    }
    r = r.push(action_button(
        theme,
        "选择",
        None,
        ButtonTone::Secondary,
        Some(send(pick_msg)),
    ));
    container(r)
        .width(Fill)
        .padding([10, 14])
        .style(move |_| {
            surface_style(
                theme,
                ColorToken::BgRaised,
                Some(ColorToken::Border),
                radius,
            )
        })
        .into()
}
