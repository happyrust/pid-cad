//! 入口二：图纸核对（S03 识别复核与双分组属性 · S04 标题栏属性态）。
//!
//! 边界红线：本界面为「轻检视 + 复核微调」，严禁出现画管线、画分支、放阀门/仪表工具栏与符号调色板。

use crate::app::pid_shell::appearance::InterfaceColor;
use document::objects::XRecordEntry;
use document::Document;
use iced::widget::{
    button, column, container, pick_list, row, scrollable, stack, text, text_input, Space,
};
use iced::{alignment, font, Element, Fill, Length, Padding, Task};

use super::style::{
    action_button, badge, bare_button, card_style, icon_tinted, input_style, mono_font,
    panel_style, pid_tooltip, surface_style, ui_font, ButtonTone,
};
use super::{export_modal, Message as ShellMessage, PidScreen};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::io::pid_convert::{
    accept_author_handles, expand_author_member_handles, recognise_sppid_sheet,
    reject_author_handles, summarize_author_review, ConfidenceThresholds, TitleBlockInfo,
};
use crate::io::pid_view_filter::{switch_role, switch_sheet_layer, PidViewSummary};
use crate::pid::persist::PidAuthor;
use crate::pid::propagate::{overrides_of, split_props, LINE_FIELDS};
use crate::pid::tag_engine::TagView;
use crate::pid::topology::{ROLE_PIPE_SEGMENT, TYPE_PIPE_SEGMENT};
use crate::pid::type_lib::TypeLib;
use crate::ui::style::pid_tokens::{ColorToken, NumberToken, PidTheme};
use crate::ui::wrap_bar::PosReport;

pub const TOOLBAR_HEIGHT: f32 = 44.0;
pub const QUEUE_WIDTH: f32 = 240.0;
pub const QUEUE_COLLAPSED_WIDTH: f32 = 30.0;
pub const INSPECTOR_WIDTH: f32 = 292.0;

use crate::io::pid_convert::recognize::{title_block_fields, TITLEBLOCK_XRECORD_KEY};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReviewFacet {
    #[default]
    All,
    Duplicates,
    Low,
    Medium,
    High,
}

#[derive(Clone, Debug)]
pub struct QueueItem {
    pub handle: document::Handle,
    pub tag: String,
    pub type_code: String,
    pub sppid_class: String,
    pub tier: String,
    pub confidence: String,
    pub duplicated: bool,
    pub manual: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TitleBlockOverride {
    pub drawing_number: String,
    pub drawing_title: String,
    pub revision: String,
    pub unit_code: String,
    pub seed_template: String,
    pub main_pipe_spec: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PidClassChoice {
    code: &'static str,
    label: &'static str,
}

impl std::fmt::Display for PidClassChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label)
    }
}

const CLASS_CHOICES: [PidClassChoice; 5] = [
    PidClassChoice {
        code: "EQUIPMENT",
        label: "设备",
    },
    PidClassChoice {
        code: "VALVE",
        label: "阀门",
    },
    PidClassChoice {
        code: "INSTRUMENT",
        label: "仪表",
    },
    PidClassChoice {
        code: "FITTING",
        label: "管件",
    },
    PidClassChoice {
        code: "PIPE_LINE",
        label: "管线",
    },
];

#[derive(Debug)]
pub struct State {
    pub queue_collapsed: bool,
    pub facet: ReviewFacet,
    pub confidence_tint: bool,
    pub layer_menu_open: bool,
    pub evidence_expanded: bool,
    pub selected_queue_handle: Option<document::Handle>,
    pub last_reclass: Option<(String, String)>,
    editing: Option<(document::Handle, String, String)>,
    tb_editing: Option<(String, String)>,
}

impl State {
    pub(super) fn selection_changed(&mut self, selected: &[document::Handle]) {
        if selected.is_empty() {
            self.selected_queue_handle = None;
        } else {
            self.tb_editing = None;
        }
        if self
            .editing
            .as_ref()
            .is_some_and(|(h, ..)| selected != [*h])
        {
            self.editing = None;
        }
    }

    pub(super) fn drop_drawing_draft(&mut self) {
        self.editing = None;
        self.tb_editing = None;
        self.selected_queue_handle = None;
        self.last_reclass = None;
        self.layer_menu_open = false;
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            queue_collapsed: false,
            facet: ReviewFacet::All,
            confidence_tint: true,
            layer_menu_open: false,
            evidence_expanded: false,
            selected_queue_handle: None,
            last_reclass: None,
            editing: None,
            tb_editing: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    BackToBatch,
    GoToEdit,
    OpenExport,
    ToggleQueueCollapsed,
    SetFacet(ReviewFacet),
    ToggleConfidenceTint,
    ToggleLayerMenu(bool),
    ToggleLayer {
        name: String,
        on: bool,
    },
    ToggleRole {
        name: String,
        on: bool,
    },
    ToggleEvidence,
    SelectQueueItem(document::Handle),
    NextAnomaly,
    Undo,
    Redo,
    PrevAnomalySheet,
    NextAnomalySheet,
    AcceptSelected,
    RejectSelected,
    DedupAll,
    PromoteCurrent,
    FitCanvas,
    ChangeSelectedClass(String),
    ApplyClassToSameBlock,
    SaveAsSymbol,
    FieldInput {
        handle: document::Handle,
        field: String,
        text: String,
    },
    FieldSubmit,
    TitleBlockInput {
        field: String,
        text: String,
    },
    TitleBlockSubmit,
}

fn send(msg: Message) -> AppMessage {
    AppMessage::PidShell(ShellMessage::Review(msg))
}

pub(crate) fn read_title_block_from_doc(doc: &Document) -> TitleBlockInfo {
    let ov = read_title_block_override(doc);
    let mut info = recognise_sppid_sheet(
        doc,
        crate::io::pid_convert::default_legend_class_map(),
        ConfidenceThresholds::default(),
    )
    .title_block;
    if !ov.drawing_title.trim().is_empty() {
        info.drawing_title = Some(ov.drawing_title);
    }
    if !ov.revision.trim().is_empty() {
        info.revision = Some(ov.revision);
    }
    info
}

pub(crate) fn read_title_block_override(doc: &Document) -> TitleBlockOverride {
    let mut ov = TitleBlockOverride::default();
    for (k, v) in title_block_fields(doc) {
        match k {
            "drawing_number" => ov.drawing_number = v.to_owned(),
            "drawing_title" => ov.drawing_title = v.to_owned(),
            "revision" => ov.revision = v.to_owned(),
            "unit_code" => ov.unit_code = v.to_owned(),
            "seed_template" => ov.seed_template = v.to_owned(),
            "main_pipe_spec" => ov.main_pipe_spec = v.to_owned(),
            _ => {}
        }
    }
    ov
}

pub(crate) fn store_title_block_override(doc: &mut Document, ov: &TitleBlockOverride) {
    let owner = doc.header.model_space_block_handle;
    doc.ensure_xrecord(owner, TITLEBLOCK_XRECORD_KEY);
    if let Some(rec) = doc.xrecord_mut(owner, TITLEBLOCK_XRECORD_KEY) {
        rec.entries.clear();
        for (k, v) in [
            ("drawing_number", &ov.drawing_number),
            ("drawing_title", &ov.drawing_title),
            ("revision", &ov.revision),
            ("unit_code", &ov.unit_code),
            ("seed_template", &ov.seed_template),
            ("main_pipe_spec", &ov.main_pipe_spec),
        ] {
            if !v.trim().is_empty() {
                rec.entries
                    .push(XRecordEntry::string(1, format!("{k}={}", v.trim())));
            }
        }
    }
}

pub(crate) fn collect_queue(doc: &Document) -> Vec<QueueItem> {
    let mut items = Vec::new();
    for ent in doc.model_space_entities() {
        let h = ent.common().handle;
        let Some(auth) = PidAuthor::load(doc, h) else {
            continue;
        };
        if auth.topology == ROLE_PIPE_SEGMENT || auth.type_code == TYPE_PIPE_SEGMENT {
            continue;
        }
        let (pmap, _) = split_props(&auth.props);
        let tier = pmap
            .get("_confidence_tier")
            .cloned()
            .unwrap_or_else(|| "high".to_owned());
        let conf = pmap
            .get("_confidence")
            .cloned()
            .unwrap_or_else(|| "1.00".to_owned());
        let sppid_class = pmap
            .get("_sppid_class")
            .cloned()
            .unwrap_or_else(|| auth.type_code.clone());
        let tag = if auth.tag.trim().is_empty() {
            format!("（无位号 · 0x{:X}）", h.value())
        } else {
            auth.tag.clone()
        };
        items.push(QueueItem {
            handle: h,
            tag,
            type_code: auth.type_code,
            sppid_class,
            tier,
            confidence: conf,
            duplicated: auth.tag_status == "duplicated",
            manual: auth.tag_source == "manual",
        });
    }
    items.sort_by_key(|item| {
        let rank = if item.duplicated {
            0
        } else {
            match item.tier.as_str() {
                "low" => 1,
                "medium" => 2,
                "confirmed" => 4,
                _ => 3,
            }
        };
        (rank, item.tag.clone())
    });
    items
}

fn filter_queue<'a>(items: &'a [QueueItem], facet: ReviewFacet) -> Vec<&'a QueueItem> {
    items
        .iter()
        .filter(|it| match facet {
            ReviewFacet::All => true,
            ReviewFacet::Duplicates => it.duplicated,
            ReviewFacet::Low => it.tier == "low",
            ReviewFacet::Medium => it.tier == "medium",
            ReviewFacet::High => it.tier == "high" || it.tier == "confirmed",
        })
        .collect()
}

pub(crate) fn select_duplicate_facet_and_first(app: &mut OpenCADStudio) {
    set_facet(app, ReviewFacet::Duplicates);
    let tab = &app.tabs[app.active_tab];
    if tab.is_start {
        return;
    }
    let items = collect_queue(&tab.scene.document);
    if let Some(first) = items.iter().find(|it| it.duplicated) {
        select_and_focus_handle(app, first.handle);
    }
}

fn set_facet(app: &mut OpenCADStudio, facet: ReviewFacet) {
    if let Some(tab) = app.tabs.get_mut(app.active_tab).filter(|t| !t.is_start) {
        tab.pid_filters.review_facet = facet;
    }
    app.pid_shell.review.facet = facet;
}

pub(super) fn select_and_focus_handle(app: &mut OpenCADStudio, handle: document::Handle) {
    app.pid_shell.review.selected_queue_handle = Some(handle);
    let i = app.active_tab;
    if i >= app.tabs.len() || app.tabs[i].is_start {
        return;
    }
    let expanded = expand_author_member_handles(&app.tabs[i].scene.document, &[handle]);
    let targets = if expanded.is_empty() {
        vec![handle]
    } else {
        expanded
    };
    app.tabs[i].scene.deselect_all();
    app.tabs[i].scene.select_entities(&targets);
    let _ = app.tabs[i].scene.zoom_to_entities(&targets);
    app.refresh_properties();
}

pub(crate) fn update(app: &mut OpenCADStudio, message: Message) -> Task<AppMessage> {
    match message {
        Message::BackToBatch => {
            app.pid_shell.review.layer_menu_open = false;
            let _ = app.show_pid_screen(PidScreen::BatchConvert);
            Task::none()
        }
        Message::GoToEdit => {
            app.pid_shell.review.layer_menu_open = false;
            let _ = app.show_pid_screen(PidScreen::Editor);
            Task::none()
        }
        Message::OpenExport => {
            app.pid_shell.review.layer_menu_open = false;
            export_modal::open_for(app, export_modal::ExportScope::SingleTab(app.active_tab))
        }
        Message::Undo => app.update(AppMessage::Undo),
        Message::Redo => app.update(AppMessage::Redo),
        Message::PrevAnomalySheet | Message::NextAnomalySheet => {
            let list = batch_anomaly_indices(app);
            let cur_row = current_batch_row_index(app);
            if list.is_empty() || (list.len() == 1 && cur_row == list.first().copied()) {
                return Task::none();
            }
            let next_pos = match (
                cur_row.and_then(|r| list.iter().position(|&x| x == r)),
                matches!(message, Message::NextAnomalySheet),
            ) {
                (Some(p), true) => (p + 1) % list.len(),
                (Some(p), false) => (p + list.len() - 1) % list.len(),
                (None, _) => 0,
            };
            super::batch_convert::open_sheet_in_review(app, list[next_pos])
        }
        Message::ToggleQueueCollapsed => {
            app.pid_shell.review.queue_collapsed = !app.pid_shell.review.queue_collapsed;
            if let Some((w, h)) = app.pid_shell.window() {
                return app.update(AppMessage::WindowResized(w, h));
            }
            Task::none()
        }
        Message::SetFacet(f) => {
            set_facet(app, f);
            Task::none()
        }
        Message::ToggleConfidenceTint => {
            app.pid_shell.review.confidence_tint = !app.pid_shell.review.confidence_tint;
            Task::none()
        }
        Message::ToggleLayerMenu(open) => {
            app.pid_shell.review.layer_menu_open = open;
            Task::none()
        }
        Message::ToggleLayer { name, on } => {
            let i = app.active_tab;
            if i < app.tabs.len() && !app.tabs[i].is_start {
                let _ = switch_sheet_layer(&mut app.tabs[i].scene.document, &name, on);
                app.tabs[i].scene.bump_geometry();
                app.tabs[i]
                    .scene
                    .request_refresh(crate::scene::ViewportRefreshScope::All);
            }
            Task::none()
        }
        Message::ToggleRole { name, on } => {
            let i = app.active_tab;
            if i < app.tabs.len() && !app.tabs[i].is_start {
                let _ = switch_role(&mut app.tabs[i].scene.document, &name, on);
                app.tabs[i].scene.bump_geometry();
                app.tabs[i]
                    .scene
                    .request_refresh(crate::scene::ViewportRefreshScope::All);
            }
            Task::none()
        }
        Message::ToggleEvidence => {
            app.pid_shell.review.evidence_expanded = !app.pid_shell.review.evidence_expanded;
            Task::none()
        }
        Message::SelectQueueItem(handle) => {
            select_and_focus_handle(app, handle);
            Task::none()
        }
        Message::NextAnomaly => {
            let i = app.active_tab;
            if i >= app.tabs.len() || app.tabs[i].is_start {
                return Task::none();
            }
            let items = collect_queue(&app.tabs[i].scene.document);
            let anomalies: Vec<&QueueItem> = items
                .iter()
                .filter(|it| it.duplicated || it.tier == "low" || it.tier == "medium")
                .collect();
            let list: Vec<&QueueItem> = if anomalies.is_empty() {
                items.iter().collect()
            } else {
                anomalies
            };
            if list.is_empty() {
                app.command_line
                    .push_info("PIDREVIEW: 当前图纸无待复核对象。");
                return Task::none();
            }
            let cur = app.pid_shell.review.selected_queue_handle;
            let next_idx = cur
                .and_then(|ch| list.iter().position(|it| it.handle == ch))
                .map(|p| (p + 1) % list.len())
                .unwrap_or(0);
            let target = list[next_idx].handle;
            select_and_focus_handle(app, target);
            Task::none()
        }
        Message::AcceptSelected => {
            let i = app.active_tab;
            if i >= app.tabs.len() || app.tabs[i].is_start {
                return Task::none();
            }
            let selected = app.tabs[i].scene.selected_handles_in_order();
            let targets = if selected.is_empty() {
                app.pid_shell
                    .review
                    .selected_queue_handle
                    .into_iter()
                    .collect()
            } else {
                selected
            };
            if targets.is_empty() {
                app.command_line
                    .push_info("PIDREVIEW: 请先选择要采纳的对象。");
                return Task::none();
            }
            app.push_undo_snapshot(i, "PIDREVIEW_ACCEPT");
            let count = accept_author_handles(&mut app.tabs[i].scene.document, &targets);
            let changes: Vec<_> = targets
                .iter()
                .map(|&h| (h, crate::scene::ChangeKind::Modified))
                .collect();
            app.tabs[i].scene.bump_entities(&changes);
            app.tabs[i].dirty = true;
            app.refresh_properties();
            app.command_line
                .push_output(&format!("PIDREVIEW ACCEPT: 已采纳确认 {count} 个对象。"));
            update(app, Message::NextAnomaly)
        }
        Message::RejectSelected => {
            let i = app.active_tab;
            if i >= app.tabs.len() || app.tabs[i].is_start {
                return Task::none();
            }
            let selected = app.tabs[i].scene.selected_handles_in_order();
            let targets = if selected.is_empty() {
                app.pid_shell
                    .review
                    .selected_queue_handle
                    .into_iter()
                    .collect()
            } else {
                selected
            };
            if targets.is_empty() {
                app.command_line
                    .push_info("PIDREVIEW: 请先选择要驳回的对象。");
                return Task::none();
            }
            app.push_undo_snapshot(i, "PIDREVIEW_REJECT");
            let (removed, _) = reject_author_handles(&mut app.tabs[i].scene.document, &targets);
            if removed != 0 {
                crate::io::pid_convert::promote::mark_reviewed(&mut app.tabs[i].scene.document);
            }
            let changes: Vec<_> = targets
                .iter()
                .map(|&h| (h, crate::scene::ChangeKind::Modified))
                .collect();
            app.tabs[i].scene.bump_entities(&changes);
            app.tabs[i].scene.deselect_all();
            app.tabs[i].dirty = true;
            app.pid_shell.review.selected_queue_handle = None;
            app.refresh_properties();
            app.command_line
                .push_output(&format!("PIDREVIEW REJECT: 已驳回 {removed} 个对象语义。"));
            Task::none()
        }
        Message::DedupAll => {
            let i = app.active_tab;
            if i >= app.tabs.len() || app.tabs[i].is_start {
                return Task::none();
            }
            app.push_undo_snapshot(i, "PIDREVIEW_DEDUP");
            let owners = crate::io::pid_convert::promote::deduplicate_tag_owners(
                &mut app.tabs[i].scene.document,
            );
            let renamed = owners.len();
            let synced = crate::io::pid_convert::promote::sync_edited_canvas_tags(
                &mut app.tabs[i].scene.document,
                &owners,
            );
            if renamed > 0 || !synced.is_empty() {
                let changes: Vec<_> = synced
                    .iter()
                    .map(|&h| (h, crate::scene::ChangeKind::Modified))
                    .collect();
                if !changes.is_empty() {
                    app.tabs[i].scene.bump_entities(&changes);
                }
                app.tabs[i].scene.bump_geometry();
                app.tabs[i]
                    .scene
                    .request_refresh(crate::scene::ViewportRefreshScope::All);
                app.tabs[i].dirty = true;
            }
            app.refresh_properties();
            app.command_line.push_output(&format!(
                "PIDREVIEW DEDUP: 已消解 {renamed} 处重复位号冲突。"
            ));
            Task::none()
        }
        Message::PromoteCurrent => app.dispatch_command("PIDPROMOTE"),
        Message::FitCanvas => app.dispatch_command("ZOOM E"),
        Message::ChangeSelectedClass(new_code) => {
            let i = app.active_tab;
            if i >= app.tabs.len() || app.tabs[i].is_start {
                return Task::none();
            }
            let raw_targets = {
                let selected = app.tabs[i].scene.selected_handles_in_order();
                if selected.is_empty() {
                    app.pid_shell
                        .review
                        .selected_queue_handle
                        .into_iter()
                        .collect()
                } else {
                    selected
                }
            };
            let owner_handles = crate::io::pid_convert::resolve_owning_author_handles(
                &app.tabs[i].scene.document,
                &raw_targets,
            );
            let target_h = owner_handles
                .into_iter()
                .chain(raw_targets)
                .find(|&h| PidAuthor::load(&app.tabs[i].scene.document, h).is_some());
            let Some(h) = target_h else {
                return Task::none();
            };
            let Some(mut author) = PidAuthor::load(&app.tabs[i].scene.document, h) else {
                return Task::none();
            };
            let blk = source_block_key(&app.tabs[i].scene.document, h, &author);
            app.push_undo_snapshot(i, "PIDREVIEW_RECLASS");
            author.type_code = new_code.clone();
            author.tag_source = "manual".to_owned();
            author.store(&mut app.tabs[i].scene.document, h);
            app.tabs[i]
                .scene
                .bump_entities(&[(h, crate::scene::ChangeKind::Modified)]);
            app.tabs[i].dirty = true;
            app.pid_shell.review.last_reclass = blk.map(|b| (b, new_code.clone()));
            app.refresh_properties();
            Task::none()
        }
        Message::ApplyClassToSameBlock => {
            let Some((blk, new_code)) = app.pid_shell.review.last_reclass.take() else {
                return Task::none();
            };
            let i = app.active_tab;
            if i >= app.tabs.len() || app.tabs[i].is_start {
                return Task::none();
            }
            let matching: Vec<document::Handle> = app.tabs[i]
                .scene
                .document
                .entities()
                .filter_map(|e| {
                    let h = e.common().handle;
                    let a = PidAuthor::load(&app.tabs[i].scene.document, h)?;
                    let b = source_block_key(&app.tabs[i].scene.document, h, &a)?;
                    (b == blk && a.type_code != new_code).then_some(h)
                })
                .collect();
            if matching.is_empty() {
                return Task::none();
            }
            app.push_undo_snapshot(i, "PIDREVIEW_RECLASS_BATCH");
            let mut changes = Vec::with_capacity(matching.len());
            for h in matching {
                if let Some(mut a) = PidAuthor::load(&app.tabs[i].scene.document, h) {
                    a.type_code = new_code.clone();
                    a.tag_source = "manual".to_owned();
                    a.store(&mut app.tabs[i].scene.document, h);
                    changes.push((h, crate::scene::ChangeKind::Modified));
                }
            }
            app.tabs[i].scene.bump_entities(&changes);
            app.tabs[i].dirty = true;
            app.refresh_properties();
            app.command_line.push_output(&format!(
                "已将同类图块「{blk}」其余 {} 个对象批量修改为 {new_code}。",
                changes.len()
            ));
            Task::none()
        }
        Message::SaveAsSymbol => {
            let _ = app.show_pid_screen(PidScreen::AssetSymbols);
            app.command_line
                .push_info("已转入「标准与模板」元件库目录，可浏览或新建自定义符号。");
            Task::none()
        }
        Message::FieldInput {
            handle,
            field,
            text,
        } => {
            app.pid_shell.review.editing = Some((handle, field, text));
            Task::none()
        }
        Message::FieldSubmit => {
            let Some((handle, field, value)) = app.pid_shell.review.editing.take() else {
                return Task::none();
            };
            let i = app.active_tab;
            if app.commit_pid_author_property(i, &[handle], &field, &value) {
                app.refresh_properties();
            }
            Task::none()
        }
        Message::TitleBlockInput { field, text } => {
            app.pid_shell.review.tb_editing = Some((field, text));
            Task::none()
        }
        Message::TitleBlockSubmit => {
            let Some((field, value)) = app.pid_shell.review.tb_editing.take() else {
                return Task::none();
            };
            let i = app.active_tab;
            if i < app.tabs.len() && !app.tabs[i].is_start {
                let mut ov = read_title_block_override(&app.tabs[i].scene.document);
                match field.as_str() {
                    "drawing_number" => ov.drawing_number = value,
                    "drawing_title" => ov.drawing_title = value,
                    "revision" => ov.revision = value,
                    "unit_code" => ov.unit_code = value,
                    "seed_template" => ov.seed_template = value,
                    "main_pipe_spec" => ov.main_pipe_spec = value,
                    _ => return Task::none(),
                }
                app.push_undo_snapshot(i, "PID_TITLEBLOCK");
                store_title_block_override(&mut app.tabs[i].scene.document, &ov);
                app.tabs[i].dirty = true;
                app.command_line.push_info("已更新图纸标题栏元数据。");
            }
            Task::none()
        }
    }
}

// ── 视图 ────────────────────────────────────────────────────────────────

pub(crate) fn view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let tab = &app.tabs[app.active_tab];
    if tab.is_start {
        return no_drawing_view(app, theme);
    }

    let doc = &tab.scene.document;
    let queue_items = collect_queue(doc);
    let rev_stats = summarize_author_review(doc);

    let toolbar = review_toolbar(app, theme, rev_stats.total_authored_symbols);
    let left_queue = review_queue_pane(app, theme, &queue_items);
    let canvas_area = review_canvas_pane(app, theme);
    let right_inspector = review_inspector_pane(app, theme);

    let split = row![left_queue, canvas_area, right_inspector]
        .width(Fill)
        .height(Fill);

    let mut content = column![toolbar, split].width(Fill).height(Fill);
    if app.pid_shell.review.layer_menu_open {
        let base: Element<'_, AppMessage> = content.into();
        let popover = layer_filter_popover(app, theme);
        content = column![stack![base, popover].width(Fill).height(Fill)];
    }

    PosReport::owned("PID_REVIEW:root".to_owned(), content).into()
}

fn no_drawing_view<'a>(_app: &'a OpenCADStudio, theme: PidTheme) -> Element<'a, AppMessage> {
    let card = container(
        column![
            text("当前尚未打开待核对图纸")
                .size(17)
                .font(ui_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextPrimary.ui(theme)),
            text("请在「批量转换」中拖入图纸并点击「去核对」，或打开本地 DWG / DXF / .pid 文件开始复核。")
                .size(12.5)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextSecondary.ui(theme)),
            row![
                action_button(
                    theme,
                    "前往批量转换",
                    Some(include_bytes!("../../../assets/icons/ui/import.svg")),
                    ButtonTone::Primary,
                    Some(send(Message::BackToBatch)),
                ),
                action_button(
                    theme,
                    "打开本地图纸",
                    Some(include_bytes!("../../../assets/icons/ui/folder_open.svg")),
                    ButtonTone::Secondary,
                    Some(AppMessage::OpenFile),
                ),
            ]
            .spacing(10),
        ]
        .spacing(14),
    )
    .width(Length::Fixed(520.0))
    .padding([28, 32])
    .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border));

    container(card)
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill)
        .into()
}

fn batch_anomaly_indices(app: &OpenCADStudio) -> Vec<usize> {
    let results = &app.pid_shell.batch_convert.results;
    let anomalies: Vec<usize> = results
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            let counts = super::batch_convert::review_counts(app, r);
            r.error.is_none()
                && (counts.pending() > 0 || counts.duplicates > 0 || r.fallback_count > 0)
        })
        .map(|(i, _)| i)
        .collect();
    if !anomalies.is_empty() {
        return anomalies;
    }
    results
        .iter()
        .enumerate()
        .filter(|(_, r)| r.error.is_none())
        .map(|(i, _)| i)
        .collect()
}

fn current_batch_row_index(app: &OpenCADStudio) -> Option<usize> {
    let cur_path = app.tabs.get(app.active_tab).and_then(|t| {
        app.pid_source(app.active_tab)
            .or_else(|| t.current_path.clone())
    })?;
    app.pid_shell
        .batch_convert
        .results
        .iter()
        .position(|r| r.path == cur_path)
}

fn review_toolbar<'a>(
    app: &'a OpenCADStudio,
    theme: PidTheme,
    sym_count: usize,
) -> Element<'a, AppMessage> {
    let tab = &app.tabs[app.active_tab];
    let fname = tab
        .current_path
        .as_ref()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or(&tab.tab_title)
        .to_owned();
    let tb = read_title_block_from_doc(&tab.scene.document);
    let title_hint = tb
        .drawing_title
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("智能图纸核对");
    let tint_on = app.pid_shell.review.confidence_tint;
    let layer_open = app.pid_shell.review.layer_menu_open;

    let sep = || {
        container(Space::new())
            .width(1)
            .height(18)
            .style(move |_| surface_style(theme, ColorToken::Border, None, 0.0))
    };

    let can_undo = !app.tabs[app.active_tab].history.undo_stack.is_empty();
    let can_redo = !app.tabs[app.active_tab].history.redo_stack.is_empty();
    let radius = NumberToken::RadiusSm.value(theme);

    let anomaly_sheets = batch_anomaly_indices(app);
    let sheet_pos =
        current_batch_row_index(app).and_then(|r| anomaly_sheets.iter().position(|&x| x == r));

    let icon_ctrl = |svg: &'static [u8],
                     msg: Option<AppMessage>,
                     tip: &'static str|
     -> Element<'a, AppMessage> {
        let fg = if msg.is_some() {
            ColorToken::TextPrimary
        } else {
            ColorToken::TextMuted
        };
        let box_el = container(icon_tinted(svg, 14.0, theme, fg))
            .width(28)
            .height(28)
            .center_x(28)
            .center_y(28)
            .style(move |_| {
                surface_style(
                    theme,
                    ColorToken::BgRaised,
                    Some(ColorToken::Border),
                    radius,
                )
            });
        let mut btn = button(box_el).padding(0).style(bare_button);
        if let Some(m) = msg {
            btn = btn.on_press(m);
        }
        pid_tooltip(theme, btn, tip, iced::widget::tooltip::Position::Bottom)
    };

    let width = app.pid_shell.window().map_or(1600., |w| w.0)
        - app.pid_shell.nav_width_for(PidScreen::Review);
    let sheet_pos = sheet_pos.filter(|_| anomaly_sheets.len() > 1);
    let available = width - if sheet_pos.is_some() { 166. } else { 0. };
    let compact = available < 1060.;
    let tight = available < 730.;
    // Only the document caption may shrink. Keep both the actions and the canvas origin stable.
    let caption = format!("{title_hint} · {sym_count} 符号");
    let limit = if tight {
        5
    } else if compact {
        12
    } else {
        18
    };
    let summary = |s: &str| super::chrome::short_label(&s.replace(['\r', '\n', '\t'], " "), limit);
    let info = pid_tooltip(
        theme,
        container(
            column![
                text(summary(&fname))
                    .size(11.5)
                    .font(mono_font(theme, font::Weight::Semibold))
                    .wrapping(text::Wrapping::None)
                    .color(ColorToken::Accent.ui(theme)),
                text(summary(&caption))
                    .size(11)
                    .font(ui_font(theme, font::Weight::Normal))
                    .wrapping(text::Wrapping::None)
                    .color(ColorToken::TextSecondary.ui(theme)),
            ]
            .spacing(1),
        )
        .width(Fill)
        .clip(true),
        format!("{fname} · {caption}"),
        iced::widget::tooltip::Position::Bottom,
    );
    let secondary = |full: &'static str, short: &'static str, msg: AppMessage| {
        let control = action_button(
            theme,
            if compact { short } else { full },
            None,
            ButtonTone::Secondary,
            Some(msg),
        );
        if compact {
            pid_tooltip(
                theme,
                control,
                full,
                iced::widget::tooltip::Position::Bottom,
            )
        } else {
            control
        }
    };
    let mut bar = row![
        secondary("← 返回清单", "清单", send(Message::BackToBatch)),
        sep(),
        info,
        sep(),
        icon_ctrl(
            include_bytes!("../../../assets/icons/ui/undo.svg"),
            can_undo.then(|| send(Message::Undo)),
            if can_undo {
                "撤销上一步复核调整（Ctrl+Z）"
            } else {
                "尚无可撤销的调整，请先修改图纸"
            },
        ),
        icon_ctrl(
            include_bytes!("../../../assets/icons/ui/redo.svg"),
            can_redo.then(|| send(Message::Redo)),
            if can_redo {
                "重做已撤销调整（Ctrl+Y）"
            } else {
                "请先撤销一次调整，再重做"
            },
        ),
        sep(),
        secondary(
            "图层过滤",
            "图层",
            send(Message::ToggleLayerMenu(!layer_open))
        ),
        secondary(
            if tint_on {
                "置信度着色：开"
            } else {
                "置信度着色：关"
            },
            if tint_on { "着色开" } else { "着色关" },
            send(Message::ToggleConfidenceTint),
        ),
        secondary(
            "图例映射",
            "映射",
            AppMessage::PidShell(ShellMessage::Mapping(super::mapping::Message::FromReview))
        ),
        secondary("下一异常 (N)", "下一异常", send(Message::NextAnomaly)),
    ]
    .spacing(if compact { 4 } else { 8 })
    .align_y(alignment::Vertical::Center);

    if !anomaly_sheets.is_empty() && (anomaly_sheets.len() > 1 || sheet_pos.is_none()) {
        bar = bar
            .push(sep())
            .push(icon_ctrl(
                include_bytes!("../../../assets/icons/ui/tri_left.svg"),
                Some(send(Message::PrevAnomalySheet)),
                "切换上一张待复核异常图",
            ))
            .push(pid_tooltip(
                theme,
                text(if let Some(pos) = sheet_pos {
                    if compact {
                        format!("{}/{}", pos + 1, anomaly_sheets.len())
                    } else {
                        format!("异常图 {}/{}", pos + 1, anomaly_sheets.len())
                    }
                } else {
                    format!("剩余 {} 张", anomaly_sheets.len())
                })
                .size(11.5)
                .font(mono_font(theme, font::Weight::Normal))
                .color(ColorToken::TextSecondary.ui(theme)),
                match sheet_pos {
                    Some(pos) => format!("第 {} 张异常图，共 {} 张", pos + 1, anomaly_sheets.len()),
                    None => format!("剩余 {} 张待复核异常图", anomaly_sheets.len()),
                },
                iced::widget::tooltip::Position::Bottom,
            ))
            .push(icon_ctrl(
                include_bytes!("../../../assets/icons/ui/tri_right.svg"),
                Some(send(Message::NextAnomalySheet)),
                "切换下一张待复核异常图",
            ));
    }

    bar = bar
        .push(PosReport::owned(
            "PID_REVIEW:export".into(),
            pid_tooltip(
                theme,
                action_button(
                    theme,
                    if compact {
                        "导出"
                    } else {
                        "导出 .pid + XML"
                    },
                    Some(include_bytes!("../../../assets/icons/ui/file_export.svg")),
                    ButtonTone::Primary,
                    Some(send(Message::OpenExport)),
                ),
                "校验并导出当前图纸的 .pid 和 XML",
                iced::widget::tooltip::Position::Bottom,
            ),
        ))
        .push(PosReport::owned(
            "PID_REVIEW:edit".into(),
            secondary("去绘图编辑 →", "编辑", send(Message::GoToEdit)),
        ));

    container(bar)
        .width(Fill)
        .height(TOOLBAR_HEIGHT)
        .padding([0, if compact { 8 } else { 14 }])
        .align_y(alignment::Vertical::Center)
        .style(move |_| panel_style(theme))
        .into()
}

fn layer_filter_popover<'a>(app: &'a OpenCADStudio, theme: PidTheme) -> Element<'a, AppMessage> {
    let summary = PidViewSummary::of(&app.tabs[app.active_tab].scene.document);
    let radius = NumberToken::RadiusMd.value(theme);
    let mut rows_col = column![row![
        text("图纸图层与导入角色过滤")
            .size(12.5)
            .font(ui_font(theme, font::Weight::Semibold))
            .color(ColorToken::TextPrimary.ui(theme)),
        Space::new().width(Fill),
        button(
            text("关闭")
                .size(11.5)
                .font(ui_font(theme, font::Weight::Medium))
                .color(ColorToken::Accent.ui(theme)),
        )
        .padding(0)
        .style(bare_button)
        .on_press(send(Message::ToggleLayerMenu(false))),
    ]
    .align_y(alignment::Vertical::Center),]
    .spacing(8);

    if summary.is_empty() {
        rows_col = rows_col.push(
            text("当前图纸暂未携带 SPPID 分层记录，所有可见图层已显示。")
                .size(11.5)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextMuted.ui(theme)),
        );
    } else {
        for layer in summary.layers.iter().take(12) {
            let name = layer.name.clone();
            let next = !layer.on;
            rows_col = rows_col.push(
                button(
                    row![
                        text(if layer.on { "●" } else { "○" }).size(12).color(
                            if layer.on {
                                ColorToken::Success
                            } else {
                                ColorToken::TextMuted
                            }
                            .color(theme)
                        ),
                        text(format!("{} ({})", layer.name, layer.entities))
                            .size(11.5)
                            .font(ui_font(theme, font::Weight::Normal))
                            .color(ColorToken::TextPrimary.ui(theme)),
                    ]
                    .spacing(6),
                )
                .padding([4, 8])
                .width(Fill)
                .style(bare_button)
                .on_press(send(Message::ToggleLayer { name, on: next })),
            );
        }
        for role in summary.roles.iter().take(8) {
            let name = role.name.clone();
            let next = !role.on;
            rows_col = rows_col.push(
                button(
                    row![
                        text(if role.on { "●" } else { "○" }).size(12).color(
                            if role.on {
                                ColorToken::Accent
                            } else {
                                ColorToken::TextMuted
                            }
                            .color(theme)
                        ),
                        text(format!("角色 {} ({})", role.name, role.entities))
                            .size(11.5)
                            .font(ui_font(theme, font::Weight::Normal))
                            .color(ColorToken::TextSecondary.ui(theme)),
                    ]
                    .spacing(6),
                )
                .padding([4, 8])
                .width(Fill)
                .style(bare_button)
                .on_press(send(Message::ToggleRole { name, on: next })),
            );
        }
    }

    container(
        container(scrollable(rows_col).height(Length::Fixed(360.0)))
            .width(Length::Fixed(290.0))
            .padding(14)
            .style(move |_| {
                surface_style(
                    theme,
                    ColorToken::BgPanel,
                    Some(ColorToken::BorderStrong),
                    radius,
                )
            }),
    )
    .width(Fill)
    .height(Fill)
    .padding(Padding {
        top: TOOLBAR_HEIGHT + 4.0,
        right: 0.0,
        bottom: 0.0,
        left: 340.0,
    })
    .into()
}

fn review_queue_pane<'a>(
    app: &'a OpenCADStudio,
    theme: PidTheme,
    items: &[QueueItem],
) -> Element<'a, AppMessage> {
    if app.pid_shell.review.queue_collapsed {
        return container(
            button(
                column![
                    text("›")
                        .size(14)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(ColorToken::TextSecondary.ui(theme)),
                    text("队")
                        .size(11)
                        .font(ui_font(theme, font::Weight::Medium))
                        .color(ColorToken::TextMuted.ui(theme)),
                    text("列")
                        .size(11)
                        .font(ui_font(theme, font::Weight::Medium))
                        .color(ColorToken::TextMuted.ui(theme)),
                ]
                .spacing(4)
                .align_x(alignment::Horizontal::Center),
            )
            .width(Fill)
            .height(Fill)
            .padding([12, 4])
            .style(bare_button)
            .on_press(send(Message::ToggleQueueCollapsed)),
        )
        .width(QUEUE_COLLAPSED_WIDTH)
        .height(Fill)
        .style(move |_| panel_style(theme))
        .into();
    }

    let dup_n = items.iter().filter(|i| i.duplicated).count();
    let low_n = items.iter().filter(|i| i.tier == "low").count();
    let med_n = items.iter().filter(|i| i.tier == "medium").count();
    let all_n = items.len();

    let cur_facet = app.pid_shell.review.facet;
    let filtered = filter_queue(items, cur_facet);
    let selected_h = app.tabs[app.active_tab]
        .scene
        .selected_handles_in_order()
        .first()
        .copied()
        .or(app.pid_shell.review.selected_queue_handle);
    let cur_pos = selected_h
        .and_then(|h| filtered.iter().position(|it| it.handle == h))
        .map(|i| i + 1)
        .unwrap_or(0);

    let facet_btn = |label: String, f: ReviewFacet, fg: ColorToken, bg: ColorToken| {
        let active = cur_facet == f;
        button(badge(
            theme,
            label,
            if active { ColorToken::Accent } else { fg },
            if active { ColorToken::AccentSoft } else { bg },
            false,
        ))
        .padding(0)
        .style(bare_button)
        .on_press(send(Message::SetFacet(f)))
    };

    let q_header = container(
        column![
            row![
                text("复核队列")
                    .size(12.5)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.ui(theme)),
                Space::new().width(Fill),
                text(format!("{cur_pos} / {}", filtered.len()))
                    .size(11.5)
                    .font(mono_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextMuted.ui(theme)),
                button(
                    text("‹")
                        .size(14)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(ColorToken::TextSecondary.ui(theme)),
                )
                .padding([0, 4])
                .style(bare_button)
                .on_press(send(Message::ToggleQueueCollapsed)),
            ]
            .spacing(6)
            .align_y(alignment::Vertical::Center),
            row![
                facet_btn(
                    format!("全部 {all_n}"),
                    ReviewFacet::All,
                    ColorToken::TextPrimary,
                    ColorToken::BgRaised
                ),
                facet_btn(
                    format!("重号 {dup_n}"),
                    ReviewFacet::Duplicates,
                    ColorToken::Danger,
                    ColorToken::DangerSoft
                ),
                facet_btn(
                    format!("低 {low_n}"),
                    ReviewFacet::Low,
                    ColorToken::TextSecondary,
                    ColorToken::BgRaised
                ),
                facet_btn(
                    format!("中 {med_n}"),
                    ReviewFacet::Medium,
                    ColorToken::TextSecondary,
                    ColorToken::BgRaised
                ),
            ]
            .spacing(4),
        ]
        .spacing(8),
    )
    .width(Fill)
    .padding([12, 12])
    .style(move |_| surface_style(theme, ColorToken::BgPanel, Some(ColorToken::Border), 0.0));

    let radius = NumberToken::RadiusSm.value(theme);
    let mut list_col = column![].spacing(6).padding(10);
    if items.is_empty() {
        list_col = list_col.push(
            container(
                column![
                    text("当前图纸暂无待复核对象")
                        .size(12)
                        .font(ui_font(theme, font::Weight::Medium))
                        .color(ColorToken::TextSecondary.ui(theme)),
                    action_button(
                        theme,
                        "智能识别生成对象",
                        None,
                        ButtonTone::Secondary,
                        Some(send(Message::PromoteCurrent)),
                    ),
                ]
                .spacing(10),
            )
            .padding(10),
        );
    } else if filtered.is_empty() {
        list_col = list_col.push(
            text("当前分面下暂无条目")
                .size(12)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextMuted.ui(theme)),
        );
    } else {
        for it in filtered {
            let is_sel = selected_h == Some(it.handle);
            let (b_label, b_fg, b_bg) = if it.duplicated {
                (
                    "重号冲突".to_owned(),
                    ColorToken::Danger,
                    ColorToken::DangerSoft,
                )
            } else {
                match it.tier.as_str() {
                    "low" => (
                        format!("低 {}", it.confidence),
                        ColorToken::Danger,
                        ColorToken::DangerSoft,
                    ),
                    "medium" => (
                        format!("中 {}", it.confidence),
                        ColorToken::Amber,
                        ColorToken::AmberSoft,
                    ),
                    "confirmed" => (
                        "已确认".to_owned(),
                        ColorToken::Success,
                        ColorToken::SuccessSoft,
                    ),
                    _ => (
                        format!("高 {}", it.confidence),
                        ColorToken::Success,
                        ColorToken::SuccessSoft,
                    ),
                }
            };
            let card = button(
                container(
                    column![
                        row![
                            text(it.tag.clone())
                                .size(12)
                                .font(mono_font(theme, font::Weight::Semibold))
                                .color(
                                    if it.duplicated {
                                        ColorToken::Danger
                                    } else {
                                        ColorToken::TextPrimary
                                    }
                                    .color(theme)
                                ),
                            Space::new().width(Fill),
                            badge(theme, b_label, b_fg, b_bg, false),
                        ]
                        .align_y(alignment::Vertical::Center),
                        text(format!("{} · {}", it.type_code, it.sppid_class))
                            .size(11)
                            .font(ui_font(theme, font::Weight::Normal))
                            .color(ColorToken::TextSecondary.ui(theme)),
                    ]
                    .spacing(4),
                )
                .width(Fill)
                .padding([9, 10])
                .style(move |_| {
                    surface_style(
                        theme,
                        if is_sel {
                            ColorToken::AccentSoft
                        } else {
                            ColorToken::BgPanel
                        },
                        Some(if is_sel {
                            ColorToken::Accent
                        } else {
                            ColorToken::Border
                        }),
                        radius,
                    )
                }),
            )
            .width(Fill)
            .padding(0)
            .style(bare_button)
            .on_press(send(Message::SelectQueueItem(it.handle)));
            list_col = list_col.push(pid_tooltip(
                theme,
                card,
                "定位 · 在画布高亮当前对象",
                iced::widget::tooltip::Position::Right,
            ));
        }
    }

    let footer = container(
        row![
            text("A 采纳 · R 驳回 · D 消重 · N 下一条")
                .size(10.5)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextMuted.ui(theme)),
            Space::new().width(Fill),
            button(
                text("消重")
                    .size(10.5)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::Accent.ui(theme)),
            )
            .padding([2, 4])
            .style(bare_button)
            .on_press_maybe((dup_n > 0).then(|| send(Message::DedupAll))),
        ]
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([8, 12])
    .style(move |_| surface_style(theme, ColorToken::BgRaised, Some(ColorToken::Border), 0.0));

    container(column![q_header, scrollable(list_col).height(Fill), footer].height(Fill))
        .width(QUEUE_WIDTH)
        .height(Fill)
        .style(move |_| panel_style(theme))
        .into()
}

fn review_canvas_pane<'a>(app: &'a OpenCADStudio, _theme: PidTheme) -> Element<'a, AppMessage> {
    super::rebase::Rebase::new(app.view_classic()).into()
}

fn source_block_key(doc: &Document, h: document::Handle, author: &PidAuthor) -> Option<String> {
    let (values, _) = split_props(&author.props);
    if let Some(src) = values.get("_source").filter(|s| !s.trim().is_empty()) {
        return Some(src.clone());
    }
    if let Some(document::EntityType::Insert(ins)) = doc.get_entity(h) {
        if !ins.block_name.trim().is_empty() {
            return Some(ins.block_name.clone());
        }
    }
    None
}

fn review_inspector_pane<'a>(app: &'a OpenCADStudio, theme: PidTheme) -> Element<'a, AppMessage> {
    let tab = &app.tabs[app.active_tab];
    let doc = &tab.scene.document;
    let selected = tab.scene.selected_handles_in_order();

    let resolved_handle = match selected.as_slice() {
        [] => None,
        &[h] if PidAuthor::load(doc, h).is_some() => Some(h),
        [_] => crate::io::pid_convert::resolve_owning_author_handles(doc, &selected)
            .into_iter()
            .next(),
        // A queue selection highlights all strokes of one object. Never use
        // a stale queue selection to edit an unrelated multi-selection.
        _ => app.pid_shell.review.selected_queue_handle.filter(|&owner| {
            let members = expand_author_member_handles(doc, &[owner]);
            members.len() == selected.len() && members.iter().all(|h| selected.contains(h))
        }),
    };

    let inner: Element<'a, AppMessage> = match resolved_handle {
        Some(h) => object_inspector(app, theme, doc, h),
        None => title_block_inspector(app, theme, doc),
    };

    container(scrollable(inner).height(Fill))
        .width(INSPECTOR_WIDTH)
        .height(Fill)
        .style(move |_| panel_style(theme))
        .into()
}

fn object_inspector<'a>(
    app: &'a OpenCADStudio,
    theme: PidTheme,
    doc: &Document,
    handle: document::Handle,
) -> Element<'a, AppMessage> {
    let Some(author) = PidAuthor::load(doc, handle) else {
        return title_block_inspector(app, theme, doc);
    };
    let tag_display = TagView::new(
        author.tag.clone(),
        author.tag_source.clone(),
        author.tag_status.clone(),
    )
    .display;
    let (mut values, _) = split_props(&author.props);
    let overridden = overrides_of(doc, handle);
    let tier = values
        .get("_confidence_tier")
        .cloned()
        .unwrap_or_else(|| "high".to_owned());
    let conf = values
        .get("_confidence")
        .cloned()
        .unwrap_or_else(|| "1.00".to_owned());
    let duplicated = author.tag_status == "duplicated";

    let (b_label, b_fg, b_bg) = if duplicated {
        (
            "重号冲突".to_owned(),
            ColorToken::Danger,
            ColorToken::DangerSoft,
        )
    } else {
        match tier.as_str() {
            "low" => (
                format!("低 {conf}"),
                ColorToken::Danger,
                ColorToken::DangerSoft,
            ),
            "medium" => (
                format!("中 {conf}"),
                ColorToken::Amber,
                ColorToken::AmberSoft,
            ),
            "confirmed" => (
                "已确认".to_owned(),
                ColorToken::Success,
                ColorToken::SuccessSoft,
            ),
            _ => (
                format!("高 {conf}"),
                ColorToken::Success,
                ColorToken::SuccessSoft,
            ),
        }
    };

    let summary_sec = container(
        column![
            row![
                text(tag_display.clone())
                    .size(16)
                    .font(mono_font(theme, font::Weight::Bold))
                    .color(ColorToken::TextPrimary.ui(theme)),
                Space::new().width(Fill),
                badge(theme, b_label, b_fg, b_bg, false),
            ]
            .align_y(alignment::Vertical::Center),
            text(format!("{} · 已纳入拓扑", author.type_code))
                .size(11.5)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextSecondary.ui(theme)),
            row![
                pid_tooltip(
                    theme,
                    action_button(
                        theme,
                        "采纳确认 (A)",
                        None,
                        ButtonTone::Secondary,
                        Some(send(Message::AcceptSelected)),
                    ),
                    "采纳确认 · 保留当前识别结果（A）",
                    iced::widget::tooltip::Position::Bottom,
                ),
                pid_tooltip(
                    theme,
                    action_button(
                        theme,
                        "驳回 (R)",
                        None,
                        ButtonTone::Secondary,
                        Some(send(Message::RejectSelected)),
                    ),
                    "驳回 · 还原为原始图形（R）",
                    iced::widget::tooltip::Position::Bottom,
                ),
                action_button(
                    theme,
                    "另存为符号",
                    None,
                    ButtonTone::Secondary,
                    Some(send(Message::SaveAsSymbol)),
                ),
            ]
            .spacing(6),
        ]
        .spacing(8),
    )
    .width(Fill)
    .padding([12, 14])
    .style(move |_| surface_style(theme, ColorToken::BgPanel, Some(ColorToken::Border), 0.0));

    let kind_fields: Vec<String> = if matches!(author.type_code.as_str(), "PIPE_LINE" | "PIPE_RUN")
    {
        LINE_FIELDS.iter().map(|s| (*s).to_owned()).collect()
    } else {
        TypeLib::embedded()
            .property_groups(&author.type_code)
            .iter()
            .flat_map(|g| g.fields.iter().cloned())
            .filter(|f| f != "位号")
            .collect()
    };

    let mut ordered_props: Vec<(String, String)> = Vec::new();
    for k in kind_fields {
        let v = values.remove(&k).unwrap_or_default();
        ordered_props.push((k, v));
    }
    for (k, v) in &values {
        if !k.starts_with('_') {
            ordered_props.push((k.clone(), v.clone()));
        }
    }

    let current_class = CLASS_CHOICES
        .iter()
        .find(|c| c.code.eq_ignore_ascii_case(&author.type_code))
        .copied();
    let class_row = row![
        text("对象类别")
            .size(11.5)
            .font(ui_font(theme, font::Weight::Medium))
            .color(ColorToken::TextSecondary.ui(theme))
            .width(Length::Fixed(64.0)),
        pick_list(current_class, CLASS_CHOICES, |c| c.to_string())
            .text_size(12)
            .width(Fill)
            .on_select(|picked| send(Message::ChangeSelectedClass(picked.code.to_owned()))),
    ]
    .spacing(8)
    .align_y(alignment::Vertical::Center);

    let same_block_banner =
        app.pid_shell
            .review
            .last_reclass
            .as_ref()
            .and_then(|(blk, new_code)| {
                let cur_blk = source_block_key(doc, handle, &author)?;
                if &cur_blk != blk || &author.type_code != new_code {
                    return None;
                }
                let same_n = doc
                    .entities()
                    .filter(|e| {
                        let h = e.common().handle;
                        PidAuthor::load(doc, h).is_some_and(|a| {
                            a.type_code != *new_code
                                && source_block_key(doc, h, &a).as_deref() == Some(blk.as_str())
                        })
                    })
                    .count();
                (same_n > 0).then(|| (same_n, new_code.clone()))
            });

    let mut g1 = column![
        text("P&ID 属性")
            .size(11.5)
            .font(ui_font(theme, font::Weight::Semibold))
            .color(ColorToken::TextSecondary.ui(theme)),
        class_row,
    ]
    .spacing(9);

    if let Some((same_n, _)) = same_block_banner {
        let radius = NumberToken::RadiusSm.value(theme);
        g1 = g1.push(
            container(
                row![
                    text(format!("同图另有 {same_n} 处相同图块"))
                        .size(11)
                        .font(ui_font(theme, font::Weight::Medium))
                        .color(ColorToken::Accent.ui(theme))
                        .width(Fill),
                    action_button(
                        theme,
                        "应用到同类块",
                        None,
                        ButtonTone::Secondary,
                        Some(send(Message::ApplyClassToSameBlock)),
                    ),
                ]
                .spacing(6)
                .align_y(alignment::Vertical::Center),
            )
            .width(Fill)
            .padding([6, 8])
            .style(move |_| {
                surface_style(
                    theme,
                    ColorToken::AccentSoft,
                    Some(ColorToken::Accent),
                    radius,
                )
            }),
        );
    }

    g1 = g1.push(prop_edit_row(
        app,
        theme,
        handle,
        "位号".to_owned(),
        "pid_tag".to_owned(),
        author.tag.clone(),
        author.tag_source == "manual",
    ));

    for (k, v) in ordered_props {
        let is_ov = overridden.contains(&k);
        g1 = g1.push(prop_edit_row(
            app,
            theme,
            handle,
            k.clone(),
            format!("pid_props_{k}"),
            v,
            is_ov,
        ));
    }
    g1 = g1.push(
        text("修改位号回车后同步刷新图面标注（支持撤销）")
            .size(10.5)
            .font(ui_font(theme, font::Weight::Normal))
            .color(ColorToken::TextMuted.ui(theme)),
    );

    let g1_box = container(g1)
        .width(Fill)
        .padding([12, 14])
        .style(move |_| surface_style(theme, ColorToken::BgPanel, Some(ColorToken::Border), 0.0));

    let ev_expanded = app.pid_shell.review.evidence_expanded;
    let mut g2 = column![button(
        row![
            text("识别来源与依据（只读）")
                .size(11.5)
                .font(ui_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextSecondary.ui(theme)),
            Space::new().width(Fill),
            text(if ev_expanded { "▾" } else { "▸" })
                .size(12)
                .color(ColorToken::TextMuted.ui(theme)),
        ]
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding(0)
    .style(bare_button)
    .on_press(send(Message::ToggleEvidence)),]
    .spacing(8);

    if ev_expanded {
        let ev_rows = [
            (
                "原图块名",
                values
                    .get("_source")
                    .cloned()
                    .unwrap_or_else(|| "-".to_owned()),
            ),
            ("实体句柄", format!("0x{:X}", handle.value())),
            (
                "SPPID 类",
                values
                    .get("_sppid_class")
                    .cloned()
                    .unwrap_or_else(|| author.type_code.clone()),
            ),
            (
                "映射变体",
                values
                    .get("_variant_id")
                    .cloned()
                    .unwrap_or_else(|| "-".to_owned()),
            ),
            (
                "对象标识",
                values
                    .get("_graphic_oid")
                    .cloned()
                    .unwrap_or_else(|| "-".to_owned()),
            ),
            ("识别分值", conf),
        ];
        for (lbl, val) in ev_rows {
            g2 = g2.push(
                row![
                    text(lbl)
                        .size(11.5)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.ui(theme))
                        .width(Length::Fixed(84.0)),
                    container(
                        text(val)
                            .size(11.5)
                            .font(mono_font(theme, font::Weight::Normal))
                            .color(ColorToken::TextSecondary.ui(theme)),
                    )
                    .width(Fill)
                    .padding([5, 8])
                    .style(move |_| surface_style(
                        theme,
                        ColorToken::BgRaised,
                        Some(ColorToken::Border),
                        NumberToken::RadiusSm.value(theme),
                    )),
                ]
                .spacing(8)
                .align_y(alignment::Vertical::Center),
            );
        }
    }

    let g2_box = container(g2).width(Fill).padding([12, 14]);
    column![summary_sec, g1_box, g2_box].width(Fill).into()
}

fn prop_edit_row<'a>(
    app: &'a OpenCADStudio,
    theme: PidTheme,
    handle: document::Handle,
    label: String,
    field_id: String,
    value: String,
    is_override: bool,
) -> Element<'a, AppMessage> {
    let typed = app
        .pid_shell
        .review
        .editing
        .as_ref()
        .filter(|(h, f, _)| *h == handle && *f == field_id)
        .map(|(_, _, t)| t.clone());
    let fid = field_id.clone();

    let mut lbl_row = row![].spacing(4).align_y(alignment::Vertical::Center);
    if is_override {
        lbl_row = lbl_row.push(
            container(Space::new())
                .width(3)
                .height(14)
                .style(move |_| surface_style(theme, ColorToken::Accent, None, 1.5)),
        );
    }
    lbl_row = lbl_row.push(
        text(label)
            .size(11.5)
            .font(ui_font(theme, font::Weight::Normal))
            .color(
                if is_override {
                    ColorToken::Accent
                } else {
                    ColorToken::TextSecondary
                }
                .color(theme),
            ),
    );

    let mut input_row = row![text_input("", &typed.unwrap_or(value))
        .size(11.5)
        .font(mono_font(theme, font::Weight::Normal))
        .padding([5, 8])
        .style(move |g, s| input_style(theme, g, s))
        .on_input(move |t| send(Message::FieldInput {
            handle,
            field: fid.clone(),
            text: t,
        }))
        .on_submit(send(Message::FieldSubmit)),]
    .spacing(4)
    .width(Fill)
    .align_y(alignment::Vertical::Center);

    if is_override {
        input_row = input_row.push(pid_tooltip(
            theme,
            badge(
                theme,
                "人工",
                ColorToken::Accent,
                ColorToken::AccentSoft,
                false,
            ),
            "已人工修改 · 再次识别时保留该值",
            iced::widget::tooltip::Position::Left,
        ));
    }

    row![container(lbl_row).width(Length::Fixed(84.0)), input_row]
        .spacing(8)
        .align_y(alignment::Vertical::Center)
        .into()
}

fn title_block_inspector<'a>(
    app: &'a OpenCADStudio,
    theme: PidTheme,
    doc: &Document,
) -> Element<'a, AppMessage> {
    let tb = read_title_block_from_doc(doc);
    let ov = read_title_block_override(doc);
    let rev = summarize_author_review(doc);

    let tb_row = |label: &'static str, field_key: &'static str, current: String| {
        let val = app
            .pid_shell
            .review
            .tb_editing
            .as_ref()
            .filter(|(f, _)| f == field_key)
            .map(|(_, t)| t.clone())
            .unwrap_or(current);
        row![
            text(label)
                .size(11.5)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextSecondary.ui(theme))
                .width(Length::Fixed(84.0)),
            text_input("点击编辑…", &val)
                .size(11.5)
                .font(mono_font(theme, font::Weight::Normal))
                .padding([5, 8])
                .style(move |g, s| input_style(theme, g, s))
                .on_input(move |t| send(Message::TitleBlockInput {
                    field: field_key.to_owned(),
                    text: t,
                }))
                .on_submit(send(Message::TitleBlockSubmit)),
        ]
        .spacing(8)
        .align_y(alignment::Vertical::Center)
    };

    let header = container(
        column![
            badge(
                theme,
                "未选中对象 · 图签信息",
                ColorToken::Accent,
                ColorToken::AccentSoft,
                false
            ),
            text("图纸图签信息")
                .size(14)
                .font(ui_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextPrimary.ui(theme)),
            text("保存后同步写入导出清册（回车提交）")
                .size(11)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextSecondary.ui(theme)),
        ]
        .spacing(6),
    )
    .width(Fill)
    .padding([14, 14])
    .style(move |_| surface_style(theme, ColorToken::BgPanel, Some(ColorToken::Border), 0.0));

    let fields = container(
        column![
            tb_row(
                "图号",
                "drawing_number",
                tb.drawing_number.unwrap_or_default()
            ),
            tb_row(
                "图名",
                "drawing_title",
                tb.drawing_title.unwrap_or_default()
            ),
            tb_row("版次", "revision", tb.revision.unwrap_or_default()),
            tb_row("工段代号", "unit_code", ov.unit_code),
            tb_row("种子模板", "seed_template", ov.seed_template),
            tb_row("主管道等级", "main_pipe_spec", ov.main_pipe_spec),
        ]
        .spacing(10),
    )
    .width(Fill)
    .padding([14, 14]);

    let (st_fg, st_bg, st_msg) = if rev.duplicated_tags > 0 {
        (
            ColorToken::Danger,
            ColorToken::DangerSoft,
            format!(
                "当前存在 {} 处重号冲突，导出已被 gate_save 阻断",
                rev.duplicated_tags
            ),
        )
    } else {
        (
            ColorToken::Success,
            ColorToken::SuccessSoft,
            format!(
                "0 处重号 · 已升格 {} 个对象 · 可安全导出",
                rev.total_authored_symbols
            ),
        )
    };

    let info_card = container(
        container(
            text(st_msg)
                .size(11.5)
                .font(ui_font(theme, font::Weight::Medium))
                .color(st_fg.color(theme)),
        )
        .width(Fill)
        .padding([10, 12])
        .style(move |_| card_style(theme, st_bg, st_fg)),
    )
    .width(Fill)
    .padding([0, 14]);

    column![header, fields, info_card].width(Fill).into()
}
