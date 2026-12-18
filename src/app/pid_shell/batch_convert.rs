//! 入口一：批量转换（S01 空态与拖放导入 · S02 转换结果与分面表 · S02b 外置表干跑预览）。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use iced::widget::{
    button, checkbox, column, container, opaque, row, scrollable, stack, text, text_input, Space,
};
use iced::{alignment, font, Element, Fill, Length, Task};

use super::style::{
    action_button, badge, bare_button, card_style, icon_tinted, input_style, kpi_card,
    modal_backdrop_style, mono_font, panel_style, surface_style, ui_font, ButtonTone,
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
    pub fn needs_review(&self) -> bool {
        self.medium_count > 0 || self.low_count > 0
    }

    pub fn is_exportable(&self) -> bool {
        self.error.is_none() && self.duplicate_count == 0
    }
}

#[derive(Clone, Debug)]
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

#[derive(Debug)]
pub struct State {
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
    pub status_error: Option<String>,
    pub results: Vec<BatchSheetRow>,
    pub facet: BatchFacet,
    pub search_query: String,
    pub recent_batches: Vec<RecentBatchEntry>,
    pub props_preview: PropsPreviewModal,
    /// 打开特定图纸进 `图纸核对` 时记下路径，待 `FileOpened` 后自动升格并切屏。
    pub pending_open_for_review: Option<PathBuf>,
}

impl Default for State {
    fn default() -> Self {
        Self {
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
            status_error: None,
            results: Vec::new(),
            facet: BatchFacet::All,
            search_query: String::new(),
            recent_batches: Vec::new(),
            props_preview: PropsPreviewModal::default(),
            pending_open_for_review: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    PickFiles,
    PickFolder,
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
    StartBatch,
    CancelBatch,
    BatchFinished(Result<Vec<BatchSheetRow>, String>),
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
    let mut seen: BTreeSet<PathBuf> = state.inputs.iter().cloned().collect();
    for p in paths {
        if seen.insert(p.clone()) {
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

pub(crate) fn open_sheet_in_review(app: &mut OpenCADStudio, idx: usize) -> Task<AppMessage> {
    let Some(row) = app.pid_shell.batch_convert.results.get(idx) else {
        return Task::none();
    };
    let path = row.path.clone();
    if let Some(tab_idx) = app.tab_showing(&path) {
        let task = app.update(AppMessage::TabSwitch(tab_idx));
        if crate::io::pid_convert::summarize_author_review(&app.tabs[tab_idx].scene.document)
            .total_authored_symbols
            == 0
        {
            let _ = app.dispatch_command("PIDPROMOTE");
        }
        let _ = app.show_pid_screen(PidScreen::Review);
        return task;
    }
    app.pid_shell.batch_convert.pending_open_for_review = Some(path.clone());
    app.update(AppMessage::OpenRecent(path))
}

pub(crate) fn update(app: &mut OpenCADStudio, message: Message) -> Task<AppMessage> {
    match message {
        Message::PickFiles => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .add_filter("P&ID / CAD 图纸 (.dwg, .dxf, .pid)", &["dwg", "dxf", "pid"])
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
                app.pid_shell.batch_convert.status_error =
                    Some(format!("目录 {} 下未发现有效的 .dwg / .dxf / .pid 文件", dir.display()));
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
                let bc = &mut app.pid_shell.batch_convert;
                bc.inputs.remove(idx);
                #[cfg(not(target_arch = "wasm32"))]
                {
                    bc.status_error = crate::io::pid_convert::check_sheet_names(&bc.inputs).err();
                }
            }
            Task::none()
        }
        Message::ClearInputs => {
            app.pid_shell.batch_convert.inputs.clear();
            app.pid_shell.batch_convert.batch_label.clear();
            app.pid_shell.batch_convert.status_error = None;
            Task::none()
        }
        Message::BackToImport => {
            app.pid_shell.batch_convert.results.clear();
            app.pid_shell.batch_convert.facet = BatchFacet::All;
            app.pid_shell.batch_convert.search_query.clear();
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
                let bc = &mut app.pid_shell.batch_convert;
                if bc.inputs.is_empty() || bc.running {
                    return Task::none();
                }
                if !bc.preview_only {
                    let error = if bc.output_dir.trim().is_empty() {
                        Some("请先选择输出目录或勾选仅识别预览。".to_owned())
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
                        bc.status_error = Some(error);
                        return Task::none();
                    }
                }
                bc.running = true;
                bc.cancelled = false;
                bc.status_error = None;
                let inputs = bc.inputs.clone();
                let ext_props = (!bc.external_props_path.trim().is_empty())
                    .then(|| bc.external_props_path.trim().to_owned());
                let class_map = (!bc.class_map_path.trim().is_empty())
                    .then(|| bc.class_map_path.trim().to_owned());
                let seed = (!bc.seed_pid_path.trim().is_empty())
                    .then(|| bc.seed_pid_path.trim().to_owned());
                let out_dir = (!bc.preview_only && !bc.output_dir.trim().is_empty())
                    .then(|| PathBuf::from(bc.output_dir.trim()));
                let opts = ConvertOptions {
                    seed_pid_path: seed,
                    class_map_path: class_map,
                    external_props_path: ext_props,
                    ..Default::default()
                };
                Task::perform(
                    async move { run_batch_recognition(inputs, opts, out_dir) },
                    |res| send(Message::BatchFinished(res)),
                )
            }
        }
        Message::CancelBatch => {
            let bc = &mut app.pid_shell.batch_convert;
            bc.cancelled = true;
            bc.running = false;
            app.command_line
                .push_info("已取消当前批量转换，已保留待处理图纸队列。");
            Task::none()
        }
        Message::BatchFinished(res) => {
            let bc = &mut app.pid_shell.batch_convert;
            if bc.cancelled {
                bc.cancelled = false;
                bc.running = false;
                return Task::none();
            }
            bc.running = false;
            match res {
                Ok(rows) => {
                    let count = rows.len();
                    let label = if bc.batch_label.is_empty() {
                        format!("{count} 张图纸批次")
                    } else {
                        bc.batch_label.clone()
                    };
                    let rec = RecentBatchEntry {
                        label,
                        file_count: bc.inputs.len(),
                        files: bc.inputs.clone(),
                        output_dir: bc.output_dir.clone(),
                    };
                    bc.recent_batches.retain(|r| r.files != rec.files);
                    bc.recent_batches.insert(0, rec);
                    bc.recent_batches.truncate(6);
                    for row in &rows {
                        if let Some(err) = &row.error {
                            app.command_line
                                .push_error(&format!("{} · {err}", row.path.display()));
                        }
                    }
                    bc.results = rows;
                    bc.facet = BatchFacet::All;
                    app.command_line
                        .push_output(&format!("PIDCONVERT: 已完成 {count} 张图纸识别与分析。"));
                }
                Err(err) => {
                    bc.status_error = Some(err.clone());
                    app.command_line.push_error(&format!("PIDCONVERT: {err}"));
                }
            }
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
                if app.pid_shell.batch_convert.external_props_path.trim().is_empty() {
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
            app.command_line.push_info("已确认挂载外置工程属性表，将在导出或升格时同步注入。");
            update(app, Message::StartBatch)
        }
        Message::OpenBatchExport => export_modal::open_for(app, export_modal::ExportScope::Batch),
        Message::RestoreRecent(idx) => {
            if let Some(entry) = app.pid_shell.batch_convert.recent_batches.get(idx).cloned() {
                app.pid_shell.batch_convert.inputs = entry.files;
                app.pid_shell.batch_convert.batch_label = entry.label;
                app.pid_shell.batch_convert.output_dir = entry.output_dir;
                app.pid_shell.batch_convert.show_recent = false;
            }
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

#[cfg(not(target_arch = "wasm32"))]
fn run_batch_recognition(
    inputs: Vec<PathBuf>,
    opts: ConvertOptions,
    out_dir: Option<PathBuf>,
) -> Result<Vec<BatchSheetRow>, String> {
    if let Some(ref dir) = out_dir {
        crate::io::pid_convert::check_sheet_names(&inputs)?;
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("无法创建输出目录 {}: {e}", dir.display()))?;
    }
    let legend_map = default_legend_class_map();
    let mut rows = Vec::with_capacity(inputs.len());
    for path in inputs {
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
        let doc = match crate::io::load_file(&path) {
            Ok(d) => d,
            Err(err) => {
                rows.push(BatchSheetRow {
                    path,
                    file_name,
                    format_tag,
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
                    error: Some(err),
                });
                continue;
            }
        };

        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("SHEET")
            .to_owned();
        let rec = recognise_sppid_sheet(&doc, legend_map, ConfidenceThresholds::default());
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
        let duplicate_count: usize = tag_counts
            .into_values()
            .filter(|&c| c > 1)
            .map(|c| c - 1)
            .sum();

        let (fallback_count, pipe_runs, strict_ok, err_msg) =
            match convert_document_to_publish(&doc, &stem, &opts) {
                Ok((bundle, report)) => {
                    let checked = if let Some(ref dir) = out_dir {
                        crate::io::pid_convert::export_preview_bundle(
                            &bundle,
                            &stem,
                            dir,
                            &opts.plant,
                            &std::sync::atomic::AtomicBool::new(false),
                        )
                    } else {
                        crate::io::pid_convert::verify_published_xml_pair(
                            &stem,
                            &opts.plant,
                            &bundle.data_xml,
                            &bundle.meta_xml,
                        )
                    };
                    let fb = report.variant_resolution.class_default_fallback
                        + report.variant_resolution.unmapped_class_variant;
                    let runs = report.piping_synthesis.piping_connectors;
                    (fb, runs, checked.is_ok(), checked.err())
                }
                Err(e) => (0, rec.pipe_segments.len(), false, Some(e)),
            };

        let dwg_no = rec
            .title_block
            .drawing_number
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| stem.clone());
        let dwg_title = rec.title_block.drawing_title.clone().unwrap_or_default();

        rows.push(BatchSheetRow {
            path,
            file_name,
            format_tag,
            drawing_number: dwg_no,
            drawing_title: dwg_title,
            symbol_count: rec.confidence_summary.total_symbols(),
            high_count: rec.confidence_summary.high,
            medium_count: rec.confidence_summary.medium,
            low_count: rec.confidence_summary.low,
            fallback_count,
            pipe_runs,
            nozzle_count,
            duplicate_count,
            recognized_tags,
            recognized_lines,
            strict_ok,
            error: err_msg,
        });
    }
    Ok(rows)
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
                    .size(18)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.color(theme)),
                text(format!("已就绪 {total} 张图纸 · 确认以下规则配置后即可开始批量识别"))
                    .size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.color(theme)),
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
    .padding([16, 24])
    .style(move |_| panel_style(theme));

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
                        .color(ColorToken::TextSecondary.color(theme)),
                    text(value)
                        .size(12)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(ColorToken::TextPrimary.color(theme)),
                ]
                .spacing(3)
                .width(Fill),
                action_button(
                    theme,
                    "更换",
                    None,
                    ButtonTone::Secondary,
                    Some(send(msg)),
                ),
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
        cfg_card("导出图框与输出（A1 默认）", out_summary, Message::PickOutputDir),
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
        queue_rows = queue_rows.push(
            container(
                row![
                    text(format!("{:02}", idx + 1))
                        .size(11.5)
                        .font(mono_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextMuted.color(theme))
                        .width(Length::Fixed(28.0)),
                    text(fname)
                        .size(12.5)
                        .font(mono_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextPrimary.color(theme))
                        .width(Fill),
                    badge(theme, ext, ColorToken::TextSecondary, ColorToken::BgRaised, true),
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
                surface_style(theme, ColorToken::BgRaised, Some(ColorToken::Border), radius)
            }),
        );
    }

    let queue_card = container(
        column![
            row![
                text(format!("待转换队列（{total} 张图纸）"))
                    .size(13)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.color(theme)),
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

    let body = scrollable(
        column![stepper, configs_row, queue_card]
            .spacing(16)
            .padding([18, 24])
            .width(Fill),
    )
    .height(Fill);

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
    let radius = NumberToken::RadiusSm.value(theme);

    let header = container(
        row![
            column![
                text("批量转换 · 正在识别与映射")
                    .size(18)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.color(theme)),
                text(format!("1. 正在识别与映射（共 {total} 张图纸，损坏文件将自动跳过并保留摘要）"))
                    .size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.color(theme)),
            ]
            .spacing(4),
            Space::new().width(Fill),
            action_button(
                theme,
                "取消转换",
                Some(include_bytes!("../../../assets/icons/ui/close.svg")),
                ButtonTone::Secondary,
                Some(send(Message::CancelBatch)),
            ),
        ]
        .spacing(12)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([16, 24])
    .style(move |_| panel_style(theme));

    let props_summary = short_name(&bc.external_props_path, "未挂载");
    let map_summary = short_name(&bc.class_map_path, "企业默认库");
    let card = container(
        column![
            workflow_stepper(theme, 1, false),
            text(format!("正在逐图提取图元、配对位号与推断管路连通性（{total} 张）…"))
                .size(14)
                .font(ui_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextPrimary.color(theme)),
            container(
                container(Space::new())
                    .width(Length::FillPortion(2))
                    .height(6)
                    .style(move |_| surface_style(theme, ColorToken::Accent, None, 3.0)),
            )
            .width(Fill)
            .height(6)
            .style(move |_| surface_style(theme, ColorToken::BgRaised, Some(ColorToken::Border), 3.0)),
            container(
                row![
                    text(format!("生效配置：属性表 {props_summary} · 符号映射 {map_summary}"))
                        .size(11.5)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.color(theme)),
                    Space::new().width(Fill),
                    text("单图读取异常不会中断其余批次")
                        .size(11)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextMuted.color(theme)),
                ]
                .align_y(alignment::Vertical::Center),
            )
            .width(Fill)
            .padding([8, 12])
            .style(move |_| surface_style(theme, ColorToken::BgRaised, Some(ColorToken::Border), radius)),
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
                .size(18)
                .font(ui_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextPrimary.color(theme)),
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
    .padding([16, 24])
    .style(move |_| panel_style(theme));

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
            .color(ColorToken::TextPrimary.color(theme)),
        text("支持单图、多选或整套图纸目录 · 仅支持 .dwg / .dxf 存量图纸")
            .size(12)
            .font(ui_font(theme, font::Weight::Normal))
            .color(ColorToken::TextSecondary.color(theme)),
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
                        .color(ColorToken::TextPrimary.color(theme)),
                    Space::new().width(Fill),
                    button(
                        text("移除")
                            .size(11)
                            .font(ui_font(theme, font::Weight::Normal))
                            .color(ColorToken::TextMuted.color(theme)),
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
                    .color(ColorToken::TextMuted.color(theme)),
            );
        }
        dz_col = dz_col.push(
            container(
                column![
                    row![
                        text(format!("已加入待转换队列：{} 张图纸", bc.inputs.len()))
                            .size(12)
                            .font(ui_font(theme, font::Weight::Semibold))
                            .color(ColorToken::Accent.color(theme)),
                        Space::new().width(Fill),
                        button(
                            text("清空列表")
                                .size(11)
                                .font(ui_font(theme, font::Weight::Normal))
                                .color(ColorToken::Danger.color(theme)),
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
            .style(move |_| surface_style(theme, ColorToken::BgPanel, Some(ColorToken::Border), radius)),
        );
    }

    let dropzone = container(dz_col)
        .width(Fill)
        .padding([28, 24])
        .align_x(alignment::Horizontal::Center)
        .style(move |_| surface_style(theme, ColorToken::BgRaised, Some(ColorToken::BorderStrong), md_radius));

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
                    .color(ColorToken::TextSecondary.color(theme)),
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
                text(if bc.show_optional { "收起配置" } else { "选图后可预览配置再开始" })
                    .size(11)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextMuted.color(theme)),
            ]
            .spacing(8)
            .align_y(alignment::Vertical::Center),
        )
        .width(Fill)
        .padding([8, 10])
        .style(move |_| surface_style(theme, ColorToken::BgRaised, Some(ColorToken::Border), radius)),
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
                    text(if bc.show_advanced { "收起种子模板设置" } else { "展开种子模板设置" })
                        .size(11.5)
                        .font(ui_font(theme, font::Weight::Medium))
                        .color(ColorToken::Accent.color(theme)),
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
                if bc.running { "正在识别与转换…" } else { "开始识别与转换" },
                Some(include_bytes!("../../../assets/icons/ui/check.svg")),
                if can_start { ButtonTone::Primary } else { ButtonTone::Subtle },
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
                    .color(ColorToken::Danger.color(theme)),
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
            .color(ColorToken::TextPrimary.color(theme)),
        Space::new().width(Fill),
        text("点击直接回到上次图纸现场")
            .size(11)
            .font(ui_font(theme, font::Weight::Normal))
            .color(ColorToken::TextMuted.color(theme)),
    ]
    .align_y(alignment::Vertical::Center);

    let mut recent_col = column![recent_header].spacing(10);
    if bc.recent_batches.is_empty() {
        recent_col = recent_col.push(
            container(
                row![
                    text("暂无最近转换批次")
                        .size(12)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextMuted.color(theme)),
                    Space::new().width(Fill),
                    button(
                        text("打开 SPPID 文件 →")
                            .size(11.5)
                            .font(ui_font(theme, font::Weight::Medium))
                            .color(ColorToken::Accent.color(theme)),
                    )
                    .padding([2, 6])
                    .style(bare_button)
                    .on_press(AppMessage::PidShell(ShellMessage::Show(PidScreen::SppidFiles))),
                ]
                .align_y(alignment::Vertical::Center),
            )
            .width(Fill)
            .padding([10, 12])
            .style(move |_| surface_style(theme, ColorToken::BgRaised, Some(ColorToken::Border), radius)),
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
                            container(Space::new())
                                .width(7)
                                .height(7)
                                .style(move |_| surface_style(theme, ColorToken::Accent, None, 3.5)),
                            column![
                                text(r.label.clone())
                                    .size(12.5)
                                    .font(ui_font(theme, font::Weight::Semibold))
                                    .color(ColorToken::TextPrimary.color(theme)),
                                text(format!("共 {} 张图纸 · 点击一键续接上次进度", r.file_count))
                                    .size(11)
                                    .font(mono_font(theme, font::Weight::Normal))
                                    .color(ColorToken::TextSecondary.color(theme)),
                            ]
                            .spacing(2),
                            Space::new().width(Fill),
                            text("继续核对 →")
                                .size(11.5)
                                .font(ui_font(theme, font::Weight::Medium))
                                .color(ColorToken::Amber.color(theme)),
                        ]
                        .spacing(10)
                        .align_y(alignment::Vertical::Center),
                    )
                    .width(Fill)
                    .padding([10, 14])
                    .style(move |_| {
                        surface_style(theme, ColorToken::BgRaised, Some(ColorToken::Border), radius)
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
    let step_pill = |num: u8, label: &'static str, on_press: Option<AppMessage>| -> Element<'a, AppMessage> {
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
                    .color(fg.color(theme)),
                text(label)
                    .size(11.5)
                    .font(ui_font(
                        theme,
                        if is_current { font::Weight::Semibold } else { font::Weight::Medium },
                    ))
                    .color(if is_current || is_done {
                        fg.color(theme)
                    } else {
                        ColorToken::TextSecondary.color(theme)
                    }),
            ]
            .spacing(6)
            .align_y(alignment::Vertical::Center),
        )
        .padding([5, 10])
        .style(move |_| surface_style(theme, bg, Some(if is_current { ColorToken::Accent } else { ColorToken::Border }), radius));

        if let Some(msg) = on_press {
            button(chip).padding(0).style(bare_button).on_press(msg).into()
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
    .style(move |_| surface_style(theme, ColorToken::BgRaised, Some(ColorToken::Border), radius))
    .into()
}

fn results_view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let bc = &app.pid_shell.batch_convert;

    let total = bc.results.len();
    let exportable_count = bc.results.iter().filter(|r| r.is_exportable()).count();
    let review_count = bc.results.iter().filter(|r| r.needs_review()).count();
    let dup_count = bc.results.iter().filter(|r| r.duplicate_count > 0).count();
    let fallback_sheets = bc.results.iter().filter(|r| r.fallback_count > 0).count();
    let total_syms: usize = bc.results.iter().map(|r| r.symbol_count).sum();
    let dxf_n = bc.results.iter().filter(|r| r.format_tag == "DXF").count();
    let dwg_n = bc.results.iter().filter(|r| r.format_tag == "DWG").count();
    let pid_n = bc.results.iter().filter(|r| r.format_tag == "裸 .pid").count();

    let format_desc = if pid_n > 0 {
        format!("DXF {dxf_n} / DWG {dwg_n} / 裸 .pid {pid_n}")
    } else {
        format!("DXF {dxf_n} / DWG {dwg_n}")
    };

    let header = container(
        row![
            column![
                text("批量转换 · 批次结果")
                    .size(18)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.color(theme)),
                text(format!(
                    "批次 {}（共 {total} 张图纸：{format_desc}）",
                    if bc.batch_label.is_empty() { "当前批次" } else { &bc.batch_label }
                ))
                .size(12)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextSecondary.color(theme)),
            ]
            .spacing(4),
            Space::new().width(Fill),
            action_button(
                theme,
                "添加/替换图纸",
                Some(include_bytes!("../../../assets/icons/ui/plus.svg")),
                ButtonTone::Secondary,
                Some(send(Message::BackToImport)),
            ),
            action_button(
                theme,
                "属性表预览",
                Some(include_bytes!("../../../assets/icons/ui/preview.svg")),
                ButtonTone::Secondary,
                Some(send(Message::OpenPropsPreview)),
            ),
            action_button(
                theme,
                "批量导出 .pid + XML",
                Some(include_bytes!("../../../assets/icons/ui/file_export.svg")),
                ButtonTone::Primary,
                Some(send(Message::OpenBatchExport)),
            ),
        ]
        .spacing(10)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([16, 24])
    .style(move |_| panel_style(theme));

    let kpis = row![
        kpi_card(
            theme,
            "图纸总数",
            format!("{total}"),
            format!("共识别 {total_syms} 处设备/阀门/仪表"),
            ColorToken::TextPrimary,
        ),
        kpi_card(
            theme,
            "预检通过（可直接导出）",
            format!("{exportable_count}"),
            "标准合规就绪 · 0 重号阻断".to_owned(),
            ColorToken::Success,
        ),
        kpi_card(
            theme,
            "需人工复核（中/低置信）",
            format!("{review_count}"),
            format!("其中兜底映射 {fallback_sheets} 张图"),
            ColorToken::Amber,
        ),
        kpi_card(
            theme,
            "重号阻断",
            format!("{dup_count}"),
            if dup_count > 0 {
                "点击去核对可自动消重".to_owned()
            } else {
                "无重复位号冲突".to_owned()
            },
            if dup_count > 0 {
                ColorToken::Danger
            } else {
                ColorToken::TextPrimary
            },
        ),
    ]
    .spacing(14)
    .width(Fill);

    let facet_chip = |label: String, facet: BatchFacet, fg: ColorToken, bg: ColorToken| {
        let active = bc.facet == facet;
        button(badge(
            theme,
            label,
            if active { ColorToken::Accent } else { fg },
            if active { ColorToken::AccentSoft } else { bg },
            false,
        ))
        .padding(0)
        .style(bare_button)
        .on_press(send(Message::SetFacet(facet)))
    };

    let filter_bar = container(
        row![
            facet_chip(format!("全部 {total}"), BatchFacet::All, ColorToken::TextPrimary, ColorToken::BgRaised),
            facet_chip(format!("需复核 {review_count}"), BatchFacet::NeedsReview, ColorToken::Amber, ColorToken::AmberSoft),
            facet_chip(format!("有兜底映射 {fallback_sheets}"), BatchFacet::HasFallback, ColorToken::TextSecondary, ColorToken::BgRaised),
            facet_chip(format!("重号阻断 {dup_count}"), BatchFacet::HasDuplicate, ColorToken::Danger, ColorToken::DangerSoft),
            facet_chip(format!("可导出 {exportable_count}"), BatchFacet::Exportable, ColorToken::Success, ColorToken::SuccessSoft),
            Space::new().width(Fill),
            text_input("按文件名或图号搜索…", &bc.search_query)
                .width(Length::Fixed(240.0))
                .size(12)
                .font(ui_font(theme, font::Weight::Normal))
                .padding([5, 10])
                .style(move |g, s| input_style(theme, g, s))
                .on_input(|v| send(Message::SearchChanged(v))),
        ]
        .spacing(8)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([10, 14])
    .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border));

    let q = bc.search_query.trim().to_ascii_lowercase();
    let filtered: Vec<(usize, &BatchSheetRow)> = bc
        .results
        .iter()
        .enumerate()
        .filter(|(_, r)| match bc.facet {
            BatchFacet::All => true,
            BatchFacet::NeedsReview => r.needs_review(),
            BatchFacet::HasFallback => r.fallback_count > 0,
            BatchFacet::HasDuplicate => r.duplicate_count > 0,
            BatchFacet::Exportable => r.is_exportable(),
        })
        .filter(|(_, r)| {
            q.is_empty()
                || r.file_name.to_ascii_lowercase().contains(&q)
                || r.drawing_number.to_ascii_lowercase().contains(&q)
                || r.drawing_title.to_ascii_lowercase().contains(&q)
        })
        .collect();

    let tbl_header = container(
        row![
            text("文件名与图签信息").size(11.5).font(ui_font(theme, font::Weight::Semibold)).color(ColorToken::TextSecondary.color(theme)).width(Length::FillPortion(3)),
            text("识别符号").size(11.5).font(ui_font(theme, font::Weight::Semibold)).color(ColorToken::TextSecondary.color(theme)).width(Length::FillPortion(1)),
            text("高 / 中 / 低置信度").size(11.5).font(ui_font(theme, font::Weight::Semibold)).color(ColorToken::TextSecondary.color(theme)).width(Length::FillPortion(2)),
            text("兜底映射").size(11.5).font(ui_font(theme, font::Weight::Semibold)).color(ColorToken::TextSecondary.color(theme)).width(Length::FillPortion(1)),
            text("管段 / 管口").size(11.5).font(ui_font(theme, font::Weight::Semibold)).color(ColorToken::TextSecondary.color(theme)).width(Length::FillPortion(1)),
            text("预检状态").size(11.5).font(ui_font(theme, font::Weight::Semibold)).color(ColorToken::TextSecondary.color(theme)).width(Length::FillPortion(2)),
            text("操作").size(11.5).font(ui_font(theme, font::Weight::Semibold)).color(ColorToken::TextSecondary.color(theme)).width(Length::Fixed(160.0)),
        ]
        .spacing(12)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([10, 16])
    .style(move |_| surface_style(theme, ColorToken::BgRaised, Some(ColorToken::Border), 0.0));

    let mut rows_col = column![].width(Fill);
    for (vis_idx, (orig_idx, r)) in filtered.iter().enumerate() {
        let row_bg = if vis_idx % 2 == 0 {
            ColorToken::BgPanel
        } else {
            ColorToken::BgRaised
        };
        let status_badge = if let Some(ref err) = r.error {
            badge(theme, format!("读取失败: {err}"), ColorToken::Danger, ColorToken::DangerSoft, false)
        } else if r.duplicate_count > 0 {
            badge(theme, format!("重号阻断 · {}", r.duplicate_count), ColorToken::Danger, ColorToken::DangerSoft, false)
        } else if r.needs_review() {
            badge(theme, format!("待复核 {} 项", r.medium_count + r.low_count), ColorToken::Amber, ColorToken::AmberSoft, false)
        } else {
            badge(theme, "预检通过", ColorToken::Success, ColorToken::SuccessSoft, false)
        };
        let row_el = container(
            row![
                column![
                    row![
                        text(r.file_name.clone()).size(12).font(mono_font(theme, font::Weight::Semibold)).color(ColorToken::TextPrimary.color(theme)),
                        badge(theme, r.format_tag.clone(), ColorToken::TextSecondary, ColorToken::BgApp, true),
                    ].spacing(6).align_y(alignment::Vertical::Center),
                    text(if r.drawing_title.is_empty() {
                        format!("图号：{}", r.drawing_number)
                    } else {
                        format!("图号：{} · {}", r.drawing_number, r.drawing_title)
                    })
                    .size(11)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextMuted.color(theme)),
                ].spacing(2).width(Length::FillPortion(3)),
                text(format!("{}", r.symbol_count))
                    .size(12)
                    .font(mono_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.color(theme))
                    .width(Length::FillPortion(1)),
                text(format!("{} / {} / {}", r.high_count, r.medium_count, r.low_count))
                    .size(12)
                    .font(mono_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.color(theme))
                    .width(Length::FillPortion(2)),
                text(format!("{}", r.fallback_count))
                    .size(12)
                    .font(mono_font(theme, font::Weight::Normal))
                    .color(if r.fallback_count > 0 { ColorToken::Amber } else { ColorToken::TextSecondary }.color(theme))
                    .width(Length::FillPortion(1)),
                text(format!("{} / {}", r.pipe_runs, r.nozzle_count))
                    .size(12)
                    .font(mono_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.color(theme))
                    .width(Length::FillPortion(1)),
                container(status_badge).width(Length::FillPortion(2)),
                row![
                    action_button(
                        theme,
                        "去核对",
                        None,
                        ButtonTone::Secondary,
                        r.error.is_none().then(|| send(Message::OpenForReview(*orig_idx))),
                    ),
                    action_button(
                        theme,
                        "目录",
                        None,
                        ButtonTone::Subtle,
                        Some(send(Message::OpenSheetDir(*orig_idx))),
                    ),
                ].spacing(6).width(Length::Fixed(160.0)),
            ]
            .spacing(12)
            .align_y(alignment::Vertical::Center),
        )
        .width(Fill)
        .padding([10, 16])
        .style(move |_| surface_style(theme, row_bg, None, 0.0));
        rows_col = rows_col.push(row_el);
    }

    if filtered.is_empty() {
        rows_col = rows_col.push(
            container(
                text("当前筛选条件下无匹配图纸")
                    .size(12.5)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextMuted.color(theme)),
            )
            .width(Fill)
            .padding(24)
            .center_x(Fill),
        );
    }

    let table_card = container(
        column![tbl_header, scrollable(rows_col).height(Fill)]
            .width(Fill)
            .height(Fill),
    )
    .width(Fill)
    .height(Fill)
    .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border));

    let step_strip = workflow_stepper(theme, 2, true);
    let body = container(column![step_strip, kpis, filter_bar, table_card].spacing(14).height(Fill))
        .width(Fill)
        .height(Fill)
        .padding(20);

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
                    .color(ColorToken::TextPrimary.color(theme)),
                text(format!("来源：{}", modal.source_name))
                    .size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.color(theme)),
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
                    .color(ColorToken::Danger.color(theme)),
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
                    format!("设备/仪表 {} · 管线 {}", modal.matched_equipment, modal.matched_lines),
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
                text("位号 / 线号").size(11.5).font(ui_font(theme, font::Weight::Semibold)).color(ColorToken::TextSecondary.color(theme)).width(Length::Fixed(135.0)),
                text("属性字段").size(11.5).font(ui_font(theme, font::Weight::Semibold)).color(ColorToken::TextSecondary.color(theme)).width(Length::Fixed(120.0)),
                text("原值").size(11.5).font(ui_font(theme, font::Weight::Semibold)).color(ColorToken::TextSecondary.color(theme)).width(Length::Fixed(85.0)),
                text("新值（注入）").size(11.5).font(ui_font(theme, font::Weight::Semibold)).color(ColorToken::TextSecondary.color(theme)).width(Length::Fixed(115.0)),
                text("写入目标").size(11.5).font(ui_font(theme, font::Weight::Semibold)).color(ColorToken::TextSecondary.color(theme)).width(Fill),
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
                        text(d.key.clone()).size(11.5).font(mono_font(theme, font::Weight::Semibold)).color(ColorToken::TextPrimary.color(theme)).width(Length::Fixed(135.0)),
                        text(d.field.clone()).size(11.5).font(ui_font(theme, font::Weight::Normal)).color(ColorToken::TextSecondary.color(theme)).width(Length::Fixed(120.0)),
                        text(d.old_val.clone()).size(11.5).font(ui_font(theme, font::Weight::Normal)).color(ColorToken::TextMuted.color(theme)).width(Length::Fixed(85.0)),
                        text(d.new_val.clone()).size(11.5).font(mono_font(theme, font::Weight::Semibold)).color(ColorToken::Accent.color(theme)).width(Length::Fixed(115.0)),
                        text(d.target.clone()).size(11).font(mono_font(theme, font::Weight::Normal)).color(ColorToken::TextSecondary.color(theme)).width(Fill),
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
                    .color(ColorToken::Amber.color(theme)),
                )
                .width(Fill)
                .padding([9, 12])
                .style(move |_| surface_style(theme, ColorToken::AmberSoft, Some(ColorToken::Amber), radius)),
            );
        }
    }

    let footer = container(
        row![
            text("注：注入后仍保留单步 UNDO 回退能力，且不覆盖手工锁定字段")
                .size(11.5)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextMuted.color(theme))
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
            .color(ColorToken::TextPrimary.color(theme))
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
        .style(move |_| surface_style(theme, ColorToken::BgRaised, Some(ColorToken::Border), radius))
        .into()
}
