//! 03 P&ID 编辑器 — screen `editor`; in the design, frame `t4QrJ` with its
//! content in `Ga1Mo`. What the design draws there and where each piece
//! comes from is in `docs/plans/2026-11-11-pid-ui-overhaul-map.md`,
//! section 3.3.
//!
//! ```text
//! toolbar (44 high)       the design's tools that have a command, and 保存
//! palette │ tabs (32)   │ inspector
//! (56)    │ the drawing │ (300)
//! ```
//!
//! Every element is on something real, and what has nothing to stand on is
//! not drawn (`evidence/ct9/differences.txt` of the task lists each):
//!
//! * a **tool** runs a command line exactly as the command line would
//!   ([`Tool::line`]): `PIDPIPE`, `PIDPIPE run`, `PIDPIPE signal`,
//!   `PIDINSERT <category>`, `PIDCONNECTOR <kind>`; 选择 ends the command
//!   that is running, and 保存 is `QSAVE`;
//! * the **palette** is the symbol library (`OpenCADStudio::pid_symbols`):
//!   one square per symbol, drawn from the symbol's own geometry, and a
//!   press starts placing it as the docked palette's cell does
//!   (`PidPaletteMsg::Insert`);
//! * the **tabs** are the open drawings — the general interface's Start tab
//!   is not one of them — with 新建 and 打开 beside them;
//! * the **drawing** is the general interface's drawing area with its own
//!   overlays, its command line and its dialogs, and none of its bars
//!   (`OpenCADStudio::view_classic` leaves them out while the module is
//!   on), in a frame of its own ([`super::rebase`]);
//! * the **inspector** is what is selected ([`inspected`]): its tag, its
//!   type, the line it is on, the fields of its kind with the values its
//!   `PID_AUTHOR` record has, its scale and rotation, and for a fitting how
//!   many of its ports are joined. A value typed there is committed by the
//!   path `PIDSETPROP` and the Properties panel's `P&ID 属性` rows take
//!   (`OpenCADStudio::commit_pid_author_property`). A symbol a `.pid`
//!   import placed, and the lettering of a label of one, have no such
//!   record: they are shown by what the drawing file says of them
//!   ([`ImportedSymbol`], [`ImportedLabel`]), and none of it is typed over.
//!
//! The general interface's ribbon, quick access bar, tab bar, status bar
//! and Start page are not part of this screen; every general command is
//! still there on the command line at the foot of the drawing.

pub(in crate::app) mod drafting;
pub(in crate::app) mod flow;
pub(super) mod template;
use crate::app::pid_shell::appearance::InterfaceColor;
use std::cell::RefCell;
use std::collections::BTreeMap;

use iced::widget::{
    button, checkbox, column, container, opaque, row, scrollable, stack, text, text_input, Space,
};
use iced::{alignment, font, Background, Border, Color, Element, Fill, Length, Padding, Task};

use super::{chrome, Message as ShellMessage, PidScreen, ViewFn};
use crate::app::commands::pidverify::TAG_NAME;
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::io::pid_identity::{self, LabelOwner, SymbolIdentity, TagSource};
use crate::io::pid_view_filter::{switch_sheet_layer, PidViewSummary};
use crate::pid::persist::PidAuthor;
use crate::pid::propagate::{split_props, LINE_FIELDS};
use crate::pid::symbols::block_name;
use crate::pid::tag_engine::TagView;
use crate::pid::topology::{parse_handle, ConnectorKind, TopologyTable};
use crate::pid::type_lib::TypeLib;
use crate::ui::style::pid_fonts;
use crate::ui::style::pid_tokens::{ColorToken, NumberToken, PidTheme};
use crate::ui::window::pid_palette::{symbol_icon, PidPaletteMsg};
use crate::ui::wrap_bar::PosReport;

/// Height of the single top strip (the design's `v2E01` Editor Top Strip).
pub const TOOLBAR_HEIGHT: f32 = 38.0;
/// Width of the left dock drawer (the design's `v2E01` Left Dock Drawer).
pub const PALETTE_WIDTH: f32 = 244.0;
/// Width of the left dock drawer when collapsed.
pub const PALETTE_COLLAPSED_WIDTH: f32 = 0.0;
/// Width of the inspector (the design's `v2E01` Inspector).
pub const INSPECTOR_WIDTH: f32 = 292.0;
/// Document tabs are folded into the single 38px Editor Top Strip in v2.2.
pub const TABS_HEIGHT: f32 = 0.0;

/// What a part of the screen reports its rectangle under, followed by the
/// part's name (`ui::wrap_bar::window_bounds`, the automation channel's
/// `ui_bounds`).
pub const BOUNDS_PREFIX: &str = "PID_EDITOR:";

/// The id a part's rectangle is reported under.
pub fn part(name: &str) -> String {
    format!("{BOUNDS_PREFIX}{name}")
}

/// The row id of the tag in [`OpenCADStudio::commit_pid_author_property`].
const TAG_FIELD: &str = "pid_tag";
/// What a property row's id starts with there, followed by the key.
const PROPS_FIELD_PREFIX: &str = "pid_props_";

// ── Tools ────────────────────────────────────────────────────────────────

/// A tool of the toolbar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tool {
    /// 选择: no command; ends the one that is running.
    Select,
    /// 管线: a pipe line.
    Pipe,
    /// 分支: a run under a line.
    Branch,
    /// 信号线.
    Signal,
    /// A category of the symbol library, by its id: its first symbol.
    Place(String),
    /// 页间连接, of one kind.
    Connector(ConnectorKind),
}

/// The four kinds of connector, in the order the menu lists them.
pub const CONNECTOR_KINDS: [ConnectorKind; 4] = [
    ConnectorKind::PipeIn,
    ConnectorKind::PipeOut,
    ConnectorKind::SignalIn,
    ConnectorKind::SignalOut,
];

/// What the connector menu calls a kind.
pub fn connector_label(kind: ConnectorKind) -> &'static str {
    match kind {
        ConnectorKind::PipeIn => "管道流入",
        ConnectorKind::PipeOut => "管道流出",
        ConnectorKind::SignalIn => "信号线流入",
        ConnectorKind::SignalOut => "信号线流出",
    }
}

impl Tool {
    /// The command line the tool runs, as it would be typed; `None` for
    /// 选择, which is the Escape key.
    pub fn line(&self) -> Option<String> {
        Some(match self {
            Tool::Select => return None,
            Tool::Pipe => "PIDPIPE".to_owned(),
            Tool::Branch => "PIDPIPE run".to_owned(),
            Tool::Signal => "PIDPIPE signal".to_owned(),
            Tool::Place(category) => format!("PIDINSERT {category}"),
            Tool::Connector(kind) => format!("PIDCONNECTOR {}", kind.as_str()),
        })
    }

    /// The name its rectangle is reported under: `tool:<key>`.
    pub fn key(&self) -> String {
        match self {
            Tool::Select => "select".to_owned(),
            Tool::Pipe => "pipe".to_owned(),
            Tool::Branch => "branch".to_owned(),
            Tool::Signal => "signal".to_owned(),
            Tool::Place(category) => format!("place-{category}"),
            Tool::Connector(kind) => format!("connector-{}", kind.as_str()),
        }
    }
}

/// The symbol categories the toolbar has a tool for, `(id, label)`: the
/// library's, the three the design draws first and in its order.
pub(crate) fn place_tools(app: &OpenCADStudio) -> Vec<(String, String)> {
    const DESIGN_ORDER: [&str; 3] = ["equipment", "valve", "instrument"];
    let mut categories: Vec<(String, String)> = app
        .pid_symbols
        .categories()
        .iter()
        .filter(|category| !category.symbols.is_empty())
        .map(|category| (category.id.clone(), category.label.clone()))
        .collect();
    categories.sort_by_key(|(id, _)| {
        DESIGN_ORDER
            .iter()
            .position(|known| known == id)
            .unwrap_or(DESIGN_ORDER.len())
    });
    categories
}

// ── State and messages ───────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DockTab {
    #[default]
    Symbols,
    Layers,
    Outline,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InspectorTab {
    #[default]
    Properties,
    Recent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasOverlay {
    Flow,
    Isolation,
    Revision,
}

/// What the screen remembers between frames.
#[derive(Debug)]
pub struct State {
    pub(super) wide: bool,
    pub(super) wide_palette: bool,
    /// Whether the list of connector kinds is open under its tool.
    pub connector_menu: bool,
    /// Left 244px dock drawer state.
    pub dock_collapsed: bool,
    pub dock_tab: DockTab,
    pub symbol_query: String,
    pub symbol_category: Option<String>,
    /// Right inspector active tab.
    pub inspector_tab: InspectorTab,
    /// Active overlay badge on canvas top-right.
    pub active_overlay: Option<CanvasOverlay>,
    trace: Vec<flow::Step>,
    pub(super) trace_origin: Option<(u64, document::Handle)>,
    pub(in crate::app) context_open: bool,
    pub(super) connection_notice: Option<String>,
    pub(in crate::app) edit_error: Option<String>,
    /// E01b 新建标准图幅与参考底图弹窗状态。
    pub template_modal_open: bool,
    pub template_size: &'static str,
    pub template_dwg_no: String,
    pub template_dwg_title: String,
    pub template_with_underlay: bool,
    pub(super) reference: template::ReferenceDraft,
    /// The row of the inspector being typed in: the object, the row's id
    /// and the text so far. Enter commits it; it is dropped as soon as the
    /// object is no longer the one selected ([`selection_refreshed`]).
    editing: Option<(document::Handle, String, String)>,
    /// What the sheet says of the one object selected, where a `.pid`
    /// import placed it, with the drawing -- its tab's id -- and the entity
    /// it was looked up for. Finding it takes the whole of model space, and
    /// the inspector is drawn again at every message: so it is looked up
    /// the first time the inspector asks ([`imported`]) and kept here until
    /// the selection is refreshed ([`selection_refreshed`]).
    paired: RefCell<Option<((u64, document::Handle), Paired)>>,
    /// Whether the inline modification history panel is currently open inside
    /// the Inspector (#66).
    pub history_open: bool,
}

impl State {
    fn palette_open(&self) -> bool {
        if self.wide {
            self.wide_palette
        } else {
            !self.dock_collapsed
        }
    }

    /// Shared by layout, pointer rebasing and overlays; retain the normal dock preference.
    pub(super) fn insets(&self, height: f32) -> (f32, f32, f32) {
        let left = if self.palette_open() {
            PALETTE_WIDTH
        } else {
            PALETTE_COLLAPSED_WIDTH
        };
        if self.wide {
            (left, 0., (height * 0.2).clamp(118., 168.))
        } else {
            (left, INSPECTOR_WIDTH, 0.)
        }
    }

    pub(in crate::app) fn has_draft(&self) -> bool {
        self.editing.is_some()
    }
    pub(in crate::app) fn cancel_draft(&mut self) {
        self.editing = None;
        self.edit_error = None;
    }
    pub(super) fn drop_drawing_draft(&mut self) {
        self.editing = None;
        *self.paired.get_mut() = None;
        self.history_open = false;
        self.context_open = false;
        self.connection_notice = None;
        self.edit_error = None;
        self.template_modal_open = false;
        self.reference.ticket = self.reference.ticket.wrapping_add(1);
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            wide: false,
            wide_palette: false,
            connector_menu: false,
            dock_collapsed: false,
            dock_tab: DockTab::Symbols,
            symbol_query: String::new(),
            symbol_category: None,
            inspector_tab: InspectorTab::Properties,
            active_overlay: None,
            trace: Vec::new(),
            trace_origin: None,
            context_open: false,
            connection_notice: None,
            edit_error: None,
            template_modal_open: false,
            template_size: "A1",
            template_dwg_no: String::new(),
            template_dwg_title: String::new(),
            template_with_underlay: false,
            reference: Default::default(),
            editing: None,
            paired: RefCell::new(None),
            history_open: false,
        }
    }
}

/// What the screen's widgets send.
#[derive(Debug, Clone)]
pub enum Message {
    /// A tool of the toolbar was pressed.
    Tool(Tool),
    /// A symbol of the palette was pressed: its block name.
    Symbol(String),
    /// Open or close the list of connector kinds.
    ConnectorMenu(bool),
    ToggleDock,
    SetDockTab(DockTab),
    SymbolQueryChanged(String),
    SelectSymbolCategory(Option<String>),
    ToggleLayerVisibility(String, bool),
    SelectOutlineHandle(document::Handle),
    SetInspectorTab(InspectorTab),
    ToggleOverlay(CanvasOverlay),
    OpenAssetSymbols,
    OpenTemplateModal,
    CloseTemplateModal,
    SetTemplateSize(&'static str),
    TemplateDwgNoChanged(String),
    TemplateDwgTitleChanged(String),
    ToggleTemplateUnderlay(bool),
    ManageTemplate,
    PickReference,
    ReferencePicked(u64, Option<std::path::PathBuf>),
    ReferenceValue(usize, String),
    TemplateRevisionChanged(String),
    ConfirmCreateFromTemplate,
    SaveSelectedAsSymbol(Option<String>),
    /// A row of the inspector was typed in.
    FieldInput {
        /// The object the row is of.
        handle: document::Handle,
        /// The row's id: `pid_tag`, or `pid_props_<key>`.
        field: String,
        /// The text so far.
        text: String,
    },
    /// Enter in the row being typed in.
    FieldSubmit,
    /// Dismiss one collaboration toast notification (#50).
    DismissToast(u64),
    /// Jump from a page connector to its paired peer drawing/line (#64).
    JumpConnector(document::Handle),
    FocusTrace(u64, document::Handle),
    TraceContext,
    ReturnFromTrace,
    /// Fill a placed connector's target drawing and ask the server to pair it (#92).
    SetConnectorTarget {
        handle: document::Handle,
        drawing: String,
    },
    /// Open inline modification history for `tag` (#66).
    OpenHistory(String),
    /// Close the inline modification history view (#66).
    CloseHistory,
    /// Re-query the server with the current user/time filters (#66).
    RefreshHistory,
    /// Update history user filter text (#66).
    HistoryFilterUser(String),
    /// Update history start-time filter text (#66).
    HistoryFilterFrom(String),
    /// Update history end-time filter text (#66).
    HistoryFilterTo(String),
    /// Update history client-side field filter (#66).
    HistoryFilterField(String),
    /// Update history client-side action filter (#66).
    HistoryFilterAction(String),
}

fn send(message: Message) -> AppMessage {
    AppMessage::PidShell(ShellMessage::Editor(message))
}

/// The function that draws the screen.
pub(crate) const VIEW: Option<ViewFn> = Some(view);

/// Take one of the screen's messages.
pub(crate) fn update(app: &mut OpenCADStudio, message: Message) -> Task<AppMessage> {
    match message {
        Message::Tool(tool) => {
            app.pid_shell.editor.connector_menu = false;
            match tool.line() {
                None => app.update(AppMessage::CommandEscape),
                Some(line) => app.update(AppMessage::Command(line)),
            }
        }
        Message::Symbol(block) => {
            app.pid_shell.editor.connector_menu = false;
            app.update(AppMessage::PidPalette(PidPaletteMsg::Insert(block)))
        }
        Message::ConnectorMenu(open) => {
            app.pid_shell.editor.connector_menu = open;
            Task::none()
        }
        Message::ToggleDock => {
            let ed = &mut app.pid_shell.editor;
            if ed.wide {
                ed.wide_palette = !ed.wide_palette;
            } else {
                ed.dock_collapsed = !ed.dock_collapsed;
            }
            if let Some((w, h)) = app.pid_shell.window() {
                return app.update(AppMessage::WindowResized(w, h));
            }
            Task::none()
        }
        Message::SetDockTab(tab) => {
            app.pid_shell.editor.dock_tab = tab;
            Task::none()
        }
        Message::SymbolQueryChanged(q) => {
            if let Some(tab) = app.tabs.get_mut(app.active_tab).filter(|t| !t.is_start) {
                tab.pid_filters.symbol_query = q.clone();
            }
            app.pid_shell.editor.symbol_query = q;
            Task::none()
        }
        Message::SelectSymbolCategory(cat) => {
            if let Some(tab) = app.tabs.get_mut(app.active_tab).filter(|t| !t.is_start) {
                tab.pid_filters.symbol_category = cat.clone();
            }
            app.pid_shell.editor.symbol_category = cat;
            Task::none()
        }
        Message::ToggleLayerVisibility(name, on) => {
            let i = app.active_tab;
            if i < app.tabs.len() && !app.tabs[i].is_start {
                if matches!(name.as_str(), template::REFERENCE | template::FRAME) {
                    if !writable(app) {
                        return Task::none();
                    }
                    if let Some(layer) = app.tabs[i].scene.document.layers.get_mut(&name) {
                        layer.flags.off = !on;
                        app.tabs[i].dirty = true;
                    }
                } else {
                    let _ = switch_sheet_layer(&mut app.tabs[i].scene.document, &name, on);
                }
                app.tabs[i].scene.bump_geometry();
                app.tabs[i]
                    .scene
                    .request_refresh(crate::scene::ViewportRefreshScope::All);
            }
            Task::none()
        }
        Message::SelectOutlineHandle(handle) => {
            let i = app.active_tab;
            if i < app.tabs.len() && !app.tabs[i].is_start {
                app.tabs[i].scene.deselect_all();
                app.tabs[i].scene.select_entities(&[handle]);
                let _ = app.tabs[i].scene.zoom_to_entities(&[handle]);
                app.refresh_properties();
            }
            Task::none()
        }
        Message::SetInspectorTab(tab) => {
            app.pid_shell.editor.inspector_tab = tab;
            Task::none()
        }
        Message::TraceContext => {
            app.pid_shell.editor.context_open = false;
            if app.pid_shell.editor.active_overlay == Some(CanvasOverlay::Flow) {
                app.pid_shell.editor.active_overlay = None;
            }
            update(app, Message::ToggleOverlay(CanvasOverlay::Flow))
        }
        Message::FocusTrace(tab, h) => {
            flow::focus(app, tab, h);
            Task::none()
        }
        Message::ReturnFromTrace => {
            if let Some((tab, h)) = app.pid_shell.editor.trace_origin.take() {
                flow::focus(app, tab, h);
            }
            app.pid_shell.editor.active_overlay = None;
            app.pid_shell.editor.trace.clear();
            Task::none()
        }
        Message::ToggleOverlay(ov) => {
            if ov == CanvasOverlay::Flow
                && app.pid_shell.editor.active_overlay != Some(ov)
                && has_drawing(app)
            {
                let tab = &app.tabs[app.active_tab];
                app.pid_shell.editor.trace_origin = tab
                    .scene
                    .selected_handles_in_order()
                    .first()
                    .map(|h| (tab.id, *h));
                app.pid_shell.editor.trace = flow::trace(app);
            } else {
                app.pid_shell.editor.trace.clear();
                app.pid_shell.editor.trace_origin = None;
            }
            app.pid_shell.editor.active_overlay = if app.pid_shell.editor.active_overlay == Some(ov)
            {
                None
            } else {
                Some(ov)
            };
            Task::none()
        }
        Message::OpenAssetSymbols => {
            super::assets_studio::open_new_symbol_editor(app, None);
            let _ = app.show_pid_screen(PidScreen::AssetSymbols);
            Task::none()
        }
        Message::OpenTemplateModal => {
            let defaults = app.pid_shell.asset_frames.applied_title();
            let ed = &mut app.pid_shell.editor;
            if let Some(size) = ["A0", "A1", "A2", "A3"]
                .into_iter()
                .find(|s| *s == defaults.seed_template)
            {
                ed.template_size = size;
            } else {
                ed.template_size = "A1";
            }
            ed.reference.reset(defaults.revision);
            ed.template_with_underlay = false;
            ed.template_dwg_no = defaults.drawing_number;
            ed.template_dwg_title = defaults.drawing_title;
            ed.template_modal_open = true;

            Task::none()
        }
        Message::CloseTemplateModal => {
            app.pid_shell.editor.template_modal_open = false;
            Task::none()
        }
        Message::SetTemplateSize(sz) => {
            app.pid_shell.editor.template_size = sz;
            Task::none()
        }
        Message::TemplateDwgNoChanged(v) => {
            app.pid_shell.editor.template_dwg_no = v;
            Task::none()
        }
        Message::TemplateDwgTitleChanged(v) => {
            app.pid_shell.editor.template_dwg_title = v;
            Task::none()
        }
        Message::ToggleTemplateUnderlay(on) => {
            let ed = &mut app.pid_shell.editor;
            ed.template_with_underlay = on;
            ed.reference.error = None;
            ed.reference.ticket = ed.reference.ticket.wrapping_add(1);
            Task::none()
        }
        Message::TemplateRevisionChanged(value) => {
            app.pid_shell.editor.reference.revision = value;
            Task::none()
        }
        Message::ReferenceValue(index, value) => {
            let draft = &mut app.pid_shell.editor.reference;
            if let Some(field) = draft.fields.get_mut(index) {
                *field = value;
                draft.error = None;
            }
            Task::none()
        }
        Message::ManageTemplate => {
            app.pid_shell.editor.template_modal_open = false;
            app.update(AppMessage::PidShell(ShellMessage::Show(
                PidScreen::AssetFrames,
            )))
        }
        Message::PickReference => template::pick(app),
        Message::ReferencePicked(ticket, path) => {
            let ed = &mut app.pid_shell.editor;
            if ed.template_modal_open && ed.reference.ticket == ticket {
                if let Some(path) = path {
                    ed.reference.fields[0] = path.to_string_lossy().into_owned();
                    ed.template_with_underlay = true;
                    ed.reference.error = None;
                } else {
                    ed.reference.error = Some("已取消选择，可重新选择底图或取消勾选。".into());
                }
            }
            Task::none()
        }
        Message::ConfirmCreateFromTemplate => template::create(app),
        Message::SaveSelectedAsSymbol(preset_name) => {
            super::assets_studio::open_new_symbol_editor(app, preset_name);
            let _ = app.show_pid_screen(PidScreen::AssetSymbols);
            Task::none()
        }
        Message::FieldInput {
            handle,
            field,
            text,
        } => {
            app.pid_shell.editor.edit_error = None;
            app.pid_shell.editor.editing = Some((handle, field, text));
            Task::none()
        }
        Message::FieldSubmit => {
            let Some((handle, field, text)) = app.pid_shell.editor.editing.take() else {
                return Task::none();
            };
            // A read-only session is told so on the command line, in the
            // words `PIDSETPROP` would be refused with.
            if app.refuse_if_readonly("PIDSETPROP") {
                return Task::none();
            }
            let i = app.active_tab;
            let tab = &app.tabs[i];
            if flow::standard(app, i) {
                if !tab.scene.selected_handles_in_order().contains(&handle)
                    || tab.scene.is_layer_locked(handle)
                {
                    app.pid_shell.editor.edit_error = Some("请选择当前图纸中可编辑的对象".into());
                    return Task::none();
                }
                if field == TAG_FIELD {
                    let doc = &tab.scene.document;
                    let Some(author) = PidAuthor::load(doc, handle) else {
                        return Task::none();
                    };
                    if text.trim().is_empty()
                        || crate::pid::tag_engine::check_unique(
                            &TypeLib::embedded(),
                            doc,
                            &author.type_code,
                            text.trim(),
                            Some(handle),
                        )
                        .is_err()
                    {
                        app.pid_shell.editor.edit_error = Some(
                            if text.trim().is_empty() {
                                "请填写位号"
                            } else {
                                "位号已被占用，未写入主数据"
                            }
                            .into(),
                        );
                        app.pid_shell.editor.editing = Some((handle, field, text));
                        return Task::none();
                    }
                }
            }
            let value = if field == TAG_FIELD {
                text.trim()
            } else {
                text.as_str()
            };
            if app.commit_pid_author_property(i, &[handle], &field, value) {
                app.pid_shell.editor.edit_error = None;
                app.refresh_properties();
            }
            Task::none()
        }
        Message::DismissToast(id) => {
            app.collab.toasts.dismiss(id);
            Task::none()
        }
        Message::JumpConnector(handle) => {
            let i = app.active_tab;
            if flow::standard(app, i) {
                if let Some((dest, h)) = flow::peer(app, i, handle) {
                    let id = app.tabs[dest].id;
                    app.pid_shell.editor.trace_origin = Some((app.tabs[i].id, handle));
                    flow::focus(app, id, h);
                } else {
                    app.pid_shell.editor.connection_notice =
                        Some("连接待核，请检查图号、版次、线号和方向".into());
                }
            } else {
                let _ = app.jump_to_connector_peer(i, Some(handle));
            }
            Task::none()
        }
        Message::SetConnectorTarget { handle, drawing } => {
            let i = app.active_tab;
            if flow::standard(app, i) {
                let message = match flow::bind(app, handle, &drawing) {
                    Ok(()) => {
                        app.pid_shell.editor.editing = None;
                        app.refresh_properties();
                        if drawing.trim().is_empty() {
                            "已断开，重新指定图号可恢复"
                        } else {
                            "已确认双向连接"
                        }
                    }
                    Err(reason) => reason,
                };
                app.pid_shell.editor.connection_notice = Some(message.to_owned());
                app.pid_shell.editor.trace.clear();
                return Task::none();
            }
            if let Err(err) = app.set_connector_target(i, handle, &drawing) {
                app.command_line.push_error(&err);
            }
            Task::none()
        }
        Message::OpenHistory(tag) => {
            app.pid_shell.editor.history_open = true;
            app.collab.history_target = Some(tag.clone());
            let filter = crate::app::collab::query::AuditFilter {
                object_ref: Some(tag.clone()),
                limit: Some(50),
                ..Default::default()
            };
            let t_hist = app.fetch_collab_history(&tag, filter);
            let t_writers = app.fetch_collab_field_writers(&tag);
            Task::batch([t_hist, t_writers])
        }
        Message::CloseHistory => {
            app.pid_shell.editor.history_open = false;
            Task::none()
        }
        Message::RefreshHistory => {
            let Some(tag) = app.collab.history_target.clone() else {
                return Task::none();
            };
            let f = &app.collab.history_filter;
            let filter = crate::app::collab::query::AuditFilter {
                object_ref: Some(tag.clone()),
                user_id: (!f.user_id.trim().is_empty()).then(|| f.user_id.trim().to_owned()),
                from: f.from_text.trim().parse::<i64>().ok(),
                to: f.to_text.trim().parse::<i64>().ok(),
                limit: Some(50),
            };
            app.fetch_collab_history(&tag, filter)
        }
        Message::HistoryFilterUser(s) => {
            app.collab.history_filter.user_id = s;
            Task::none()
        }
        Message::HistoryFilterFrom(s) => {
            app.collab.history_filter.from_text = s;
            Task::none()
        }
        Message::HistoryFilterTo(s) => {
            app.collab.history_filter.to_text = s;
            Task::none()
        }
        Message::HistoryFilterField(s) => {
            app.collab.history_filter.field_query = s;
            Task::none()
        }
        Message::HistoryFilterAction(s) => {
            app.collab.history_filter.action_kind = s;
            Task::none()
        }
    }
}

/// The command running in the showing drawing, as the command line that
/// starts it (`CadCommand::tool_line`): `None` while none runs, `Some(None)`
/// for one no tool of this screen stands for.
fn running(app: &OpenCADStudio) -> Option<Option<String>> {
    app.tabs[app.active_tab]
        .active_cmd
        .as_ref()
        .map(|command| command.tool_line())
}

/// The block the running command is placing, when it is a placement.
fn placing(app: &OpenCADStudio) -> Option<String> {
    let line = running(app).flatten()?;
    line.strip_prefix("PIDINSERT ")
        .or_else(|| line.strip_prefix("PIDFITTING "))
        .map(str::to_owned)
}

/// Whether `tool` is lit. That is read off the command that is running and
/// off nothing else, so it is the same whether the command was typed or a
/// tool was pressed: 选择 while no command runs; a line tool and a connector
/// kind while the running command is the very one the tool starts; a
/// category while a symbol of that category is being placed.
pub(crate) fn tool_is_lit(app: &OpenCADStudio, tool: &Tool) -> bool {
    match tool {
        Tool::Select => running(app).is_none(),
        Tool::Place(category) => placing(app).is_some_and(|block| {
            app.pid_symbols
                .categories()
                .iter()
                .filter(|listed| listed.id == *category)
                .flat_map(|listed| &listed.symbols)
                .any(|symbol| block_name(category, &symbol.id) == block)
        }),
        Tool::Pipe | Tool::Branch | Tool::Signal | Tool::Connector(_) => {
            running(app).flatten() == tool.line()
        }
    }
}

/// Whether the palette's square of `block` is lit: while that symbol is the
/// one being placed, however the placement was started.
pub(crate) fn symbol_is_lit(app: &OpenCADStudio, block: &str) -> bool {
    placing(app).as_deref() == Some(block)
}

/// The general interface has rebuilt what it knows of the selection
/// (`OpenCADStudio::refresh_properties`: the selection, or a property of
/// what is selected, changed). What the inspector kept of what the sheet
/// says of the selection is dropped, to be looked up anew when it next
/// asks; and a row being typed in outlives that only while its object is
/// still the one object selected.
pub(in crate::app) fn selection_refreshed(app: &mut OpenCADStudio) {
    *app.pid_shell.editor.paired.get_mut() = None;
    let Some(tab) = app.tabs.get(app.active_tab) else {
        return;
    };
    let selected = tab.scene.selected_handles_in_order();
    app.pid_shell.review.selection_changed(&selected);
    if app
        .pid_shell
        .editor
        .editing
        .as_ref()
        .is_some_and(|(h, ..)| selected.as_slice() != [*h])
    {
        app.pid_shell.editor.editing = None;
    }
}

/// Whether there is a drawing to draw on: the showing tab is one, and not
/// the general interface's Start tab.
pub(crate) fn has_drawing(app: &OpenCADStudio) -> bool {
    !app.tabs[app.active_tab].is_start
}

/// Whether the drawing may be written to from here: not a read-only file,
/// not a read-only session.
pub(super) fn writable(app: &OpenCADStudio) -> bool {
    !app.read_only && !app.collab.readonly
}

// ── What is selected ─────────────────────────────────────────────────────

/// What the inspector shows of the selection.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Inspected {
    /// Nothing is selected.
    Nothing,
    /// More than one object is: how many.
    Several(usize),
    /// One object without a `PID_AUTHOR` record that is neither of the two
    /// a `.pid` import placed below: what kind of entity it is.
    Plain(String),
    /// One P&ID object.
    Object(Object),
    /// One symbol a `.pid` import placed.
    Symbol(ImportedSymbol),
    /// One text a `.pid` import placed that is the lettering of a label.
    Label(ImportedLabel),
}

/// One P&ID object, as its records have it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Object {
    /// The entity.
    pub handle: document::Handle,
    /// Its tag as it is shown: `？` for a duplicate.
    pub tag: String,
    /// Its type code (`PID_AUTHOR`'s `type`).
    pub type_code: String,
    /// The label of the library symbol it is an instance of.
    pub symbol: Option<String>,
    /// The line it is on, for a run, a segment and a fitting.
    pub line: Option<String>,
    /// The run it is on, for a segment and a fitting.
    pub run: Option<String>,
    /// Its fields, `(key, value)`: the ones its kind has, in their order,
    /// then whatever else its record carries, then an empty one for each
    /// other property a clicked rule-check result names (P&ID panel spec
    /// §3.6).
    pub fields: Vec<(String, String)>,
    /// Scale and rotation in degrees, for a block reference.
    pub placement: Option<(f64, f64)>,
    /// For a fitting: how many of its ports are joined to a segment, of
    /// how many.
    pub ports: Option<(usize, usize)>,
    /// Page connector metadata if the selected entity is a page connector (#63).
    pub connector: Option<Box<super::collab_ui::ConnectorInspectorInfo>>,
}

/// A symbol a `.pid` import placed, as its block reference states it and as
/// the sheet around it has it (plan 2026-11-20-pid-symbol-identity, SPEC
/// section 4.6). It is shown, and none of it is typed over.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ImportedSymbol {
    /// The entity.
    pub handle: document::Handle,
    /// Its tag, where it has one.
    pub tag: Option<String>,
    /// What kind of thing it is, as it is shown: the class its item is
    /// published as, by the name the inspector has for it ([`class_name`])
    /// or else as it is written; without a class, the kind SmartPlant holds
    /// the item as; and [`KIND_NOT_STATED`] where the drawing file states
    /// neither.
    pub kind: String,
    /// The name of its symbol, as the drawing spells it.
    pub symbol: Option<String>,
    /// Where its tag came from, as it is shown; `None` without a tag.
    pub tag_source: Option<String>,
    /// The drawing file's own name for its item, where the tag is another's
    /// and differs from it.
    pub name_in_file: Option<String>,
    /// What its labels read, in the order the sheet files them.
    pub labels: Vec<String>,
}

/// A text a `.pid` import placed that is the lettering of a label.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ImportedLabel {
    /// The entity.
    pub handle: document::Handle,
    /// What it reads.
    pub text: String,
    /// What its label hangs on, as it is shown: `属于` and its symbol's tag,
    /// or what the symbol is where it has no tag; that it is a line's, or
    /// another object's; or that its symbol is not on the sheet.
    pub of: String,
}

/// What the inspector shows in the title's place for a symbol with no tag.
const NO_TAG: &str = "（没有位号）";
/// What it shows as the kind of a symbol the drawing file states no item
/// for.
const KIND_NOT_STATED: &str = "图纸里没有写";
/// How many of a symbol's labels it lists before it counts the rest.
const LABELS_LISTED: usize = 6;

/// What the inspector calls the classes the items of a drawing file are
/// published as (SPEC section 2.2 lists them).
const CLASS_NAMES: [(&str, &str); 11] = [
    ("PIDPipingComponent", "管道元件"),
    ("PIDInstrument", "仪表"),
    ("PIDControlSystemFunction", "控制系统功能"),
    ("PIDInlineInstrument", "在线仪表"),
    ("PIDNote", "注释"),
    ("PIDNozzle", "管口"),
    ("PIDProcessEquipment", "工艺设备"),
    ("PIDMechanicalEquipment", "机械设备"),
    ("PIDProcessVessel", "容器"),
    ("PIDHeatTransferEquipment", "换热设备"),
    ("PIDPipingConnector", "管段"),
];

/// The inspector's name for a class a plant item is published as, where it
/// has one. A class it has none for is shown as it is written.
pub(crate) fn class_name(class: &str) -> Option<&'static str> {
    CLASS_NAMES
        .iter()
        .find(|(known, _)| *known == class)
        .map(|(_, name)| *name)
}

/// What kind of thing an imported symbol is, as far as its record states
/// it; see [`ImportedSymbol::kind`].
fn kind_stated<'a>(symbol: &SymbolIdentity<'a>) -> Option<&'a str> {
    match symbol.class {
        Some(class) => Some(class_name(class).unwrap_or(class)),
        None => symbol.item_type,
    }
}

/// Where a tag came from, as the inspector says it.
fn source_shown(source: TagSource<'_>) -> String {
    match source {
        TagSource::File => "图纸文件",
        TagSource::Database => "备份数据库",
        TagSource::Published => "_Data.xml",
        TagSource::Other(written) => written,
    }
    .to_owned()
}

/// What the label of a text hangs on, as the inspector says it.
fn owner_shown(owner: LabelOwner<'_>) -> String {
    match owner {
        LabelOwner::Symbol(reference) => {
            let symbol = pid_identity::symbol_identity(reference).unwrap_or_default();
            let named: Vec<&str> = match symbol.tag {
                Some(tag) => vec![tag],
                None => kind_stated(&symbol)
                    .into_iter()
                    .chain(symbol.symbol)
                    .collect(),
            };
            if named.is_empty() {
                "属于一个没有位号的图例".to_owned()
            } else {
                format!("属于 {}", named.join(" · "))
            }
        }
        LabelOwner::Missing => "所属的图例不在图上".to_owned(),
        LabelOwner::Line => "管线上的标注".to_owned(),
        LabelOwner::Other => "其他对象上的标注".to_owned(),
    }
}

/// What it takes the sheet around an imported entity to say of it.
#[derive(Debug, Clone, PartialEq)]
enum Paired {
    /// Of a symbol: what its labels read, in the order the sheet files
    /// them.
    Labels(Vec<String>),
    /// Of the lettering of a label: what the label hangs on, as it is
    /// shown.
    Owner(String),
}

/// Look through the sheet for what it says of `entity`, where its record
/// states what a `.pid` import states of a symbol or of the lettering of a
/// label; `None` for anything else.
fn look_up(document: &document::Document, entity: &document::EntityType) -> Option<Paired> {
    if let Some(symbol) = pid_identity::symbol_identity(entity) {
        let labels = symbol.graphic.map_or_else(Vec::new, |graphic| {
            pid_identity::labels_of(document, graphic)
                .into_iter()
                .filter_map(pid_identity::lettering)
                .map(|lettering| lettering.trim().to_owned())
                .collect()
        });
        return Some(Paired::Labels(labels));
    }
    pid_identity::label_owner(document, entity).map(|owner| Paired::Owner(owner_shown(owner)))
}

/// What the inspector shows of `entity`, in the drawing whose tab has the
/// id `drawing`, where a `.pid` import placed it as a symbol or as the
/// lettering of a label. What the entity's own record states is read now.
/// What the sheet says of it is looked up the first time this is asked of
/// the entity, and kept: until the selection is refreshed
/// ([`selection_refreshed`]), or this is asked of another entity or of
/// another drawing.
fn imported(
    app: &OpenCADStudio,
    drawing: u64,
    document: &document::Document,
    entity: &document::EntityType,
) -> Option<Inspected> {
    let handle = entity.common().handle;
    let of = (drawing, handle);
    let kept = &app.pid_shell.editor.paired;
    let found = kept
        .borrow()
        .as_ref()
        .filter(|(kept_of, _)| *kept_of == of)
        .map(|(_, paired)| paired.clone());
    let paired = match found {
        Some(paired) => paired,
        None => {
            let paired = look_up(document, entity)?;
            *kept.borrow_mut() = Some((of, paired.clone()));
            paired
        }
    };
    Some(match paired {
        Paired::Labels(labels) => {
            let symbol = pid_identity::symbol_identity(entity)?;
            Inspected::Symbol(ImportedSymbol {
                handle,
                tag: symbol.tag.map(str::to_owned),
                kind: kind_stated(&symbol).unwrap_or(KIND_NOT_STATED).to_owned(),
                symbol: symbol.symbol.map(str::to_owned),
                tag_source: symbol.tag_source.map(source_shown),
                name_in_file: symbol.name_in_file.map(str::to_owned),
                labels,
            })
        }
        Paired::Owner(of) => Inspected::Label(ImportedLabel {
            handle,
            text: pid_identity::lettering(entity)?.trim().to_owned(),
            of,
        }),
    })
}

/// The fields an object of `type_code` has by its kind: the five line
/// fields for a line and a run, the type library's groups for a type it
/// knows (the tag is not a field: it has its own row).
pub(crate) fn fields_of_kind(type_code: &str) -> Vec<String> {
    if matches!(type_code, "PIPE_LINE" | "PIPE_RUN") {
        return LINE_FIELDS
            .iter()
            .map(|field| (*field).to_owned())
            .collect();
    }
    TypeLib::embedded()
        .property_groups(type_code)
        .iter()
        .flat_map(|group| group.fields.iter().cloned())
        .filter(|field| field != "位号")
        .collect()
}

/// What is selected in the showing drawing, read from its records.
pub(crate) fn inspected(app: &OpenCADStudio) -> Inspected {
    let tab = &app.tabs[app.active_tab];
    if tab.is_start {
        return Inspected::Nothing;
    }
    let selected = tab.scene.selected_handles_in_order();
    let handle = match selected.as_slice() {
        [] => return Inspected::Nothing,
        [one] => *one,
        several => return Inspected::Several(several.len()),
    };
    let document = &tab.scene.document;
    let entity = document.get_entity(handle);
    let Some(author) = PidAuthor::load(document, handle) else {
        if let Some(shown) = entity.and_then(|entity| imported(app, tab.id, document, entity)) {
            return shown;
        }
        let kind = entity
            .map(|entity| crate::entities::traits::entity_type_name(entity).to_owned())
            .unwrap_or_default();
        return Inspected::Plain(kind);
    };
    let tag = TagView::new(
        author.tag.clone(),
        author.tag_source.clone(),
        author.tag_status.clone(),
    )
    .display;

    let insert = match entity {
        Some(document::EntityType::Insert(insert)) => Some(insert),
        _ => None,
    };
    let symbol = insert
        .and_then(|insert| app.pid_symbols.symbol(&insert.block_name))
        .map(|symbol| symbol.label.clone());
    let placement = insert.map(|insert| (insert.x_scale(), insert.rotation.to_degrees()));

    let topology = TopologyTable::load(document);
    let fitting = topology
        .fittings
        .iter()
        .find(|fitting| parse_handle(&fitting.handle) == Some(handle));
    let run = fitting
        .map(|fitting| fitting.run_tag.clone())
        .or_else(|| {
            topology
                .segment_by_handle(handle)
                .map(|segment| segment.run_tag.clone())
        })
        .filter(|run| !run.is_empty());
    let line = topology.line_tag_of_handle(handle).or_else(|| {
        let run = run.as_deref()?;
        topology
            .pipe_runs
            .iter()
            .find(|record| record.tag == run)
            .map(|record| record.line_tag.clone())
    });
    let ports = fitting.map(|fitting| {
        (
            fitting.ports.values().filter(|peer| peer.is_some()).count(),
            fitting.ports.len(),
        )
    });

    let connector =
        super::collab_ui::inspect_connector(app, document, handle, &author).map(Box::new);
    let (mut values, _): (BTreeMap<String, String>, _) = split_props(&author.props);
    let mut fields: Vec<(String, String)> = fields_of_kind(&author.type_code)
        .into_iter()
        .map(|key| {
            let value = values.remove(&key).unwrap_or_default();
            (key, value)
        })
        .collect();
    fields.extend(values);
    for name in app.pid_verify_highlighted(app.active_tab, handle) {
        if name != TAG_NAME && !fields.iter().any(|(key, _)| key == name) {
            fields.push((name.clone(), String::new()));
        }
    }

    Inspected::Object(Object {
        handle,
        tag,
        type_code: author.type_code,
        symbol,
        line,
        run,
        fields,
        placement,
        ports,
        connector,
    })
}

// ── Drawing ──────────────────────────────────────────────────────────────

fn ui(theme: PidTheme, weight: font::Weight) -> iced::Font {
    pid_fonts::ui(theme, weight)
}

fn mono(theme: PidTheme, weight: font::Weight) -> iced::Font {
    pid_fonts::mono(theme, weight)
}

/// A panel of the screen: the panel colour and the design's hairline, at
/// the strength it shows at (see `chrome`).
fn panel(theme: PidTheme) -> container::Style {
    container::Style {
        background: Some(Background::Color(ColorToken::BgPanel.ui(theme))),
        border: Border {
            color: ColorToken::Border.ui(theme).scale_alpha(0.5),
            width: 1.0,
            radius: 0.0.into(),
        },
        ..container::Style::default()
    }
}

fn filled(
    theme: PidTheme,
    fill: ColorToken,
    stroke: Option<ColorToken>,
    radius: f32,
) -> container::Style {
    container::Style {
        background: Some(Background::Color(fill.color(theme))),
        border: Border {
            color: stroke.map_or(Color::TRANSPARENT, |stroke| stroke.color(theme)),
            width: if stroke.is_some() { 1.0 } else { 0.0 },
            radius: radius.into(),
        },
        ..container::Style::default()
    }
}

/// A button that is only its content.
fn bare(_theme: &iced::Theme, _status: button::Status) -> button::Style {
    button::Style {
        background: None,
        border: Border::default(),
        shadow: iced::Shadow::default(),
        snap: false,
        ..button::Style::default()
    }
}

fn icon<'a>(
    bytes: &'static [u8],
    size: f32,
    theme: PidTheme,
    tint: ColorToken,
) -> Element<'a, AppMessage> {
    crate::ui::icons::tinted(bytes, size, move |_| tint.color(theme))
}

/// One tool of the toolbar: the design's `Tool` — an icon and a label, lit
/// in the accent while it is the one in use.
pub(super) fn tool_button<'a>(
    app: &'a OpenCADStudio,
    tool: Tool,
    label: String,
    art: &'static [u8],
    on_press: Option<AppMessage>,
    lit: bool,
) -> Element<'a, AppMessage> {
    let theme = app.pid_shell.theme;
    let ink = if lit {
        ColorToken::Accent
    } else if on_press.is_some() {
        ColorToken::TextSecondary
    } else {
        ColorToken::TextMuted
    };
    let face = container(
        row![
            icon(art, 14.0, theme, ink),
            text(label)
                .size(11.5)
                .font(ui(theme, font::Weight::Normal))
                .color(ink.color(theme)),
        ]
        .spacing(6)
        .align_y(alignment::Vertical::Center),
    )
    .padding([6, 8])
    .style(move |_| {
        if lit {
            filled(theme, ColorToken::AccentSoft, None, 3.0)
        } else {
            container::Style::default()
        }
    });
    let tip = if !has_drawing(app) {
        "打开或新建图纸后可使用绘图工具"
    } else if !writable(app) && !matches!(&tool, Tool::Select) {
        "当前图纸只读，取得编辑权限后可绘图"
    } else if app.dialog_is_up() {
        "请先完成或取消当前对话框"
    } else {
        match &tool {
            Tool::Select => "选择 · 选中或移动图纸对象",
            Tool::Pipe => "管线 · 绘制主管并建立管路",
            Tool::Branch => "分支 · 从已有管段引出支管",
            Tool::Signal => "信号线 · 绘制仪表控制信号",
            Tool::Connector(_) => "页间连接符 · 在同类型管线端点放置",
            Tool::Place(_) => "放置元件 · 选择落点后确认",
        }
    };
    let pressed = button(face).padding(0).style(bare).on_press_maybe(on_press);
    super::style::pid_tooltip(
        theme,
        PosReport::owned(part(&format!("tool:{}", tool.key())), pressed),
        tip,
        iced::widget::tooltip::Position::Top,
    )
}

/// A group of tools: the design's `Tool Group`.
fn tool_group<'a>(theme: PidTheme, tools: Vec<Element<'a, AppMessage>>) -> Element<'a, AppMessage> {
    container(row(tools).spacing(2).align_y(alignment::Vertical::Center))
        .padding(2)
        .style(move |_| {
            filled(
                theme,
                ColorToken::BgApp,
                None,
                NumberToken::RadiusSm.value(theme),
            )
        })
        .into()
}

fn top_strip(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let usable = has_drawing(app) && writable(app);
    let radius = NumberToken::RadiusSm.value(theme);

    let mut tabs = row![].spacing(6).align_y(alignment::Vertical::Center);
    if has_drawing(app) && template::missing_reference(&app.tabs[app.active_tab].scene.document) {
        tabs = tabs.push(
            text("参考底图丢失，请恢复原路径后重开")
                .size(11)
                .color(ColorToken::Danger.ui(theme)),
        );
    }
    if let Some(msg) = app.pid_shell.editor.edit_error.as_ref() {
        tabs = tabs.push(
            text(msg.clone())
                .size(11)
                .color(ColorToken::Danger.ui(theme)),
        );
    }
    let mut open_tabs_count = 0usize;
    for (index, tab) in app.tabs.iter().enumerate() {
        if tab.is_start {
            continue;
        }
        open_tabs_count += 1;
        let showing = index == app.active_tab;
        let ink = if showing {
            ColorToken::Accent
        } else {
            ColorToken::TextSecondary
        };
        let name = tab.tab_display_name();
        let mut label_str = chrome::short_label(&name, 18);
        if tab.dirty {
            label_str.push_str(" *");
        }
        let switch = PosReport::owned(
            part(&format!("tab:{}", tab.id)),
            button(
                text(label_str)
                    .size(11.5)
                    .font(mono(
                        theme,
                        if showing {
                            font::Weight::Semibold
                        } else {
                            font::Weight::Normal
                        },
                    ))
                    .color(ink.ui(theme)),
            )
            .padding([0, 2])
            .style(bare)
            .on_press(AppMessage::TabSwitch(index)),
        );
        let close = PosReport::owned(
            part(&format!("tab-close:{}", tab.id)),
            button(icon(
                include_bytes!("../../../assets/icons/ui/close.svg"),
                10.0,
                theme,
                if showing {
                    ColorToken::Accent
                } else {
                    ColorToken::TextMuted
                },
            ))
            .padding(2)
            .style(bare)
            .on_press(AppMessage::TabClose(tab.id)),
        );
        tabs = tabs.push(
            container(
                row![
                    super::style::pid_tooltip(
                        theme,
                        switch,
                        name,
                        iced::widget::tooltip::Position::Bottom
                    ),
                    close
                ]
                .spacing(4)
                .align_y(alignment::Vertical::Center),
            )
            .padding([4, 9])
            .style(move |_| {
                filled(
                    theme,
                    if showing {
                        ColorToken::AccentSoft
                    } else {
                        ColorToken::BgRaised
                    },
                    Some(if showing {
                        ColorToken::Accent
                    } else {
                        ColorToken::Border
                    }),
                    radius,
                )
            }),
        );
    }

    // Keep document tabs scrollable independently of save, export and workspace controls.
    let available = app.pid_shell.window().map_or(1600., |w| w.0)
        - app.pid_shell.nav_width_for(PidScreen::Editor);
    let compact = available < 1060.;
    let mut strip = row![]
        .spacing(if compact { 4 } else { 6 })
        .align_y(alignment::Vertical::Center);
    if !compact {
        strip = strip.push(
            text("P&ID 编辑器")
                .size(16)
                .font(ui(theme, font::Weight::Bold))
                .color(ColorToken::TextPrimary.ui(theme)),
        );
    }
    if open_tabs_count > 0 || app.pid_shell.editor.edit_error.is_some() {
        strip = strip.push(
            scrollable(tabs)
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::default().width(3).scroller_width(3),
                ))
                .width(Fill),
        );
    } else {
        strip = strip.push(Space::new().width(Fill));
    }

    let chip_btn = |id: &str, label: &'static str, art: &'static [u8], msg: AppMessage| {
        PosReport::owned(
            part(id),
            button(
                container(
                    row![
                        icon(art, 12.0, theme, ColorToken::TextSecondary),
                        text(label)
                            .size(11)
                            .font(ui(theme, font::Weight::Medium))
                            .color(ColorToken::TextSecondary.ui(theme)),
                    ]
                    .spacing(5)
                    .align_y(alignment::Vertical::Center),
                )
                .padding([3, 8])
                .style(move |_| {
                    filled(theme, ColorToken::BgPanel, Some(ColorToken::Border), radius)
                }),
            )
            .padding(0)
            .style(bare)
            .on_press(msg),
        )
    };

    strip = strip.push(super::view_switch::control(
        app,
        PidScreen::Editor,
        available,
    ));
    strip = strip.push(chip_btn(
        "new",
        "新建",
        include_bytes!("../../../assets/icons/ui/plus.svg"),
        send(Message::OpenTemplateModal),
    ));
    strip = strip.push(chip_btn(
        "open",
        "打开",
        include_bytes!("../../../assets/icons/ui/folder_open.svg"),
        AppMessage::OpenFile,
    ));
    if open_tabs_count > 0 && !compact {
        strip = strip.push(
            text(format!("已打开 {open_tabs_count} 图"))
                .size(10.5)
                .font(mono(theme, font::Weight::Normal))
                .color(ColorToken::TextMuted.ui(theme)),
        );
    }
    if !app.pid_shell.editor.palette_open() {
        strip = strip.push(
            button(
                container(
                    row![
                        icon(
                            include_bytes!("../../../assets/icons/ui/tri_right.svg"),
                            10.0,
                            theme,
                            ColorToken::TextSecondary,
                        ),
                        text(if app.pid_shell.editor.wide {
                            "元件库"
                        } else {
                            "元件面板"
                        })
                        .size(11)
                        .font(ui(theme, font::Weight::Medium))
                        .color(ColorToken::TextSecondary.ui(theme)),
                    ]
                    .spacing(4)
                    .align_y(alignment::Vertical::Center),
                )
                .padding([3, 8])
                .style(move |_| {
                    filled(
                        theme,
                        ColorToken::BgRaised,
                        Some(ColorToken::Border),
                        radius,
                    )
                }),
            )
            .padding(0)
            .style(bare)
            .on_press(send(Message::ToggleDock)),
        );
    }

    if let Some(online_group) = super::collab_ui::toolbar_online_group(app) {
        strip = strip.push(online_group);
    }

    let can_undo = app
        .tabs
        .get(app.active_tab)
        .is_some_and(|t| !t.is_start && !t.history.undo_stack.is_empty());
    let can_redo = app
        .tabs
        .get(app.active_tab)
        .is_some_and(|t| !t.is_start && !t.history.redo_stack.is_empty());

    let icon_ctrl = |art: &'static [u8], msg: Option<AppMessage>| {
        let tint = if msg.is_some() {
            ColorToken::TextSecondary
        } else {
            ColorToken::TextMuted
        };
        let box_el = container(icon(art, 13.0, theme, tint))
            .width(26)
            .height(26)
            .center_x(26)
            .center_y(26)
            .style(move |_| filled(theme, ColorToken::BgPanel, Some(ColorToken::Border), radius));
        button(box_el).padding(0).style(bare).on_press_maybe(msg)
    };

    for (art, available, action, hint, blocked) in [
        (
            include_bytes!("../../../assets/icons/ui/undo.svg").as_slice(),
            can_undo,
            AppMessage::Undo,
            "撤销 · 回退上一步绘制或修改（Ctrl+Z）",
            "暂无可撤销的操作",
        ),
        (
            include_bytes!("../../../assets/icons/ui/redo.svg").as_slice(),
            can_redo,
            AppMessage::Redo,
            "重做 · 恢复已撤销的操作（Ctrl+Y）",
            "暂无可重做的操作",
        ),
    ] {
        let tip = if !writable(app) {
            "只读图纸，请先获取编辑权限"
        } else if available {
            hint
        } else {
            blocked
        };
        strip = strip.push(super::style::pid_tooltip(
            theme,
            icon_ctrl(art, (available && writable(app)).then_some(action)),
            tip,
            iced::widget::tooltip::Position::Bottom,
        ));
    }

    if has_drawing(app) {
        let cmd_tint = if app.command_line_hidden {
            ColorToken::TextSecondary
        } else {
            ColorToken::Accent
        };
        let cmd_bg = if app.command_line_hidden {
            ColorToken::BgPanel
        } else {
            ColorToken::AccentSoft
        };
        let cmd_border = if app.command_line_hidden {
            ColorToken::Border
        } else {
            ColorToken::Accent
        };
        strip = strip.push(PosReport::owned(
            part("command-line"),
            button(
                container(
                    text(if app.command_line_hidden {
                        ">_"
                    } else {
                        "收起 >_"
                    })
                    .size(10.5)
                    .font(mono(theme, font::Weight::Semibold))
                    .color(cmd_tint.color(theme)),
                )
                .padding([4, 7])
                .style(move |_| filled(theme, cmd_bg, Some(cmd_border), radius)),
            )
            .padding(0)
            .style(bare)
            .on_press(AppMessage::Command("COMMANDLINETOGGLE".to_owned())),
        ));
    }

    strip = strip.push(
        container(Space::new())
            .width(1)
            .height(16)
            .style(move |_| filled(theme, ColorToken::Border, None, 0.0)),
    );

    let save_available =
        usable && (!flow::standard(app, app.active_tab) || app.tabs[app.active_tab].dirty);
    let save = PosReport::owned(
        part("save"),
        button(
            container(
                row![
                    icon(
                        include_bytes!("../../../assets/icons/ui/save.svg"),
                        13.0,
                        theme,
                        if save_available {
                            ColorToken::TextOnAccent
                        } else {
                            ColorToken::TextMuted
                        },
                    ),
                    text("保存")
                        .size(11.5)
                        .font(ui(theme, font::Weight::Medium))
                        .color(
                            if save_available {
                                ColorToken::TextOnAccent
                            } else {
                                ColorToken::TextMuted
                            }
                            .color(theme),
                        ),
                ]
                .spacing(5)
                .align_y(alignment::Vertical::Center),
            )
            .padding([4, 10])
            .style(move |_| {
                filled(
                    theme,
                    if save_available {
                        ColorToken::Accent
                    } else {
                        ColorToken::BgPanel
                    },
                    Some(ColorToken::Border),
                    radius,
                )
            }),
        )
        .padding(0)
        .style(bare)
        .on_press_maybe(save_available.then(|| AppMessage::Command("QSAVE".to_owned()))),
    );
    let save = super::style::pid_tooltip(
        theme,
        save,
        if !has_drawing(app) {
            "打开或新建图纸后可保存"
        } else if !writable(app) {
            "只读图纸，请获取编辑权限后保存"
        } else if !save_available {
            "图纸暂无未保存的修改"
        } else {
            "保存图纸 · 检查图纸与对象数据（Ctrl+S）"
        },
        iced::widget::tooltip::Position::Bottom,
    );
    let export_dual = PosReport::owned(
        part("export_dual"),
        button(
            container(
                row![
                    icon(
                        include_bytes!("../../../assets/icons/ui/file_export.svg"),
                        13.0,
                        theme,
                        ColorToken::TextPrimary,
                    ),
                    text("导出")
                        .size(11.5)
                        .font(ui(theme, font::Weight::Medium))
                        .color(ColorToken::TextPrimary.ui(theme)),
                ]
                .spacing(5)
                .align_y(alignment::Vertical::Center),
            )
            .padding([4, 10])
            .style(move |_| filled(theme, ColorToken::BgPanel, Some(ColorToken::Border), radius)),
        )
        .padding(0)
        .style(bare)
        .on_press_maybe(has_drawing(app).then(|| {
            AppMessage::PidShell(ShellMessage::OpenExport(
                super::export_modal::ExportScope::SingleTab(app.active_tab),
            ))
        })),
    );
    let export_dual = super::style::pid_tooltip(
        theme,
        export_dual,
        if has_drawing(app) {
            "导出 · 检查并生成图纸、数据和 PDF"
        } else {
            "打开或新建图纸后可导出"
        },
        iced::widget::tooltip::Position::Bottom,
    );

    let back_convert = PosReport::owned(
        part("back_convert"),
        button(
            container(
                text("← 智能转换")
                    .size(11.5)
                    .font(ui(theme, font::Weight::Medium))
                    .color(ColorToken::TextSecondary.ui(theme)),
            )
            .padding([4, 10])
            .style(move |_| filled(theme, ColorToken::BgPanel, Some(ColorToken::Border), radius)),
        )
        .padding(0)
        .style(bare)
        .on_press(AppMessage::PidShell(ShellMessage::SwitchWorkspace(
            super::PidWorkspace::Convert,
        ))),
    );

    strip = strip.push(save).push(export_dual).push(back_convert);
    container(strip)
        .width(Fill)
        .height(TOOLBAR_HEIGHT)
        .padding([0, 12])
        .align_y(alignment::Vertical::Center)
        .style(move |_| panel(theme))
        .into()
}

fn floating_toolbar<'a>(app: &'a OpenCADStudio) -> Element<'a, AppMessage> {
    let theme = app.pid_shell.theme;
    let radius = NumberToken::RadiusMd.value(theme);
    let sm_radius = NumberToken::RadiusSm.value(theme);
    let interactive = !app.dialog_is_up();
    let usable = has_drawing(app) && writable(app) && interactive;
    let press = |tool: &Tool| usable.then(|| send(Message::Tool(tool.clone())));
    let tool = |tool: Tool, label: &str, art: &'static [u8]| {
        let lit = has_drawing(app) && tool_is_lit(app, &tool);
        let on_press = press(&tool);
        tool_button(app, tool, label.to_owned(), art, on_press, lit)
    };

    let select = {
        let lit = has_drawing(app) && tool_is_lit(app, &Tool::Select);
        let on_press = (has_drawing(app) && interactive).then(|| send(Message::Tool(Tool::Select)));
        tool_button(
            app,
            Tool::Select,
            "选择".to_owned(),
            include_bytes!("../../../assets/icons/ui/pick_point.svg"),
            on_press,
            lit,
        )
    };

    let sep = || {
        container(Space::new())
            .width(1)
            .height(16)
            .style(move |_| filled(theme, ColorToken::Border, None, 0.0))
    };

    let open = app.pid_shell.editor.connector_menu && usable;
    let conn_lit = has_drawing(app)
        && (open
            || CONNECTOR_KINDS
                .iter()
                .any(|kind| tool_is_lit(app, &Tool::Connector(*kind))));
    let conn_ink = if conn_lit {
        ColorToken::Accent
    } else if usable {
        ColorToken::TextSecondary
    } else {
        ColorToken::TextMuted
    };
    let conn_btn = PosReport::owned(
        part("tool:connector"),
        button(
            container(
                row![
                    icon(
                        include_bytes!("../../../assets/icons/ui/arrow_long_right.svg"),
                        14.0,
                        theme,
                        conn_ink,
                    ),
                    text("连接符")
                        .size(11.5)
                        .font(ui(theme, font::Weight::Normal))
                        .color(conn_ink.color(theme)),
                    icon(
                        if app.pid_shell.editor.wide {
                            include_bytes!("../../../assets/icons/ui/tri_down.svg")
                        } else {
                            include_bytes!("../../../assets/icons/ui/tri_up.svg")
                        },
                        8.0,
                        theme,
                        conn_ink,
                    ),
                ]
                .spacing(5)
                .align_y(alignment::Vertical::Center),
            )
            .padding([6, 8])
            .style(move |_| {
                if conn_lit {
                    filled(theme, ColorToken::AccentSoft, None, sm_radius)
                } else {
                    container::Style::default()
                }
            }),
        )
        .padding(0)
        .style(bare)
        .on_press_maybe(usable.then(|| send(Message::ConnectorMenu(!open)))),
    );

    let mut capsule_items: Vec<Element<'a, AppMessage>> = vec![
        select,
        sep().into(),
        tool(Tool::Pipe, "管线", include_bytes!("../../../assets/icons/line.svg")),
        tool(
            Tool::Branch,
            "分支",
            include_bytes!("../../../assets/icons/polyline.svg"),
        ),
        tool(
            Tool::Signal,
            "信号线",
            include_bytes!("../../../assets/icons/ui/bolt.svg"),
        ),
        sep().into(),
    ];
    for (id, label) in place_tools(app) {
        capsule_items.push(tool(
            Tool::Place(id),
            &label,
            include_bytes!("../../../assets/icons/pid_palette.svg"),
        ));
    }
    capsule_items.push(conn_btn.into());

    let capsule = container(
        row(capsule_items)
            .spacing(4)
            .align_y(alignment::Vertical::Center)
            .wrap()
            .align_x(alignment::Horizontal::Center),
    )
    .padding([4, 8])
    .style(move |_| filled(theme, ColorToken::BgPanel, Some(ColorToken::BorderStrong), radius));

    if open {
        let mut kinds = column![].spacing(2);
        for kind in CONNECTOR_KINDS {
            let t = Tool::Connector(kind);
            kinds = kinds.push(PosReport::owned(
                part(&format!("tool:{}", t.key())),
                button(
                    container(
                        text(connector_label(kind))
                            .size(11.5)
                            .font(ui(theme, font::Weight::Normal))
                            .color(ColorToken::TextPrimary.ui(theme)),
                    )
                    .width(Fill)
                    .padding([5, 10]),
                )
                .width(Length::Fixed(132.0))
                .padding(0)
                .style(move |_, status| button::Style {
                    background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                        .then(|| Background::Color(ColorToken::BgHover.ui(theme))),
                    border: Border {
                        radius: 3.0.into(),
                        ..Border::default()
                    },
                    snap: false,
                    ..button::Style::default()
                })
                .on_press(send(Message::Tool(t))),
            ));
        }
        let popover = container(kinds).padding(4).style(move |_| {
            filled(
                theme,
                ColorToken::BgRaised,
                Some(ColorToken::BorderStrong),
                sm_radius,
            )
        });
        (if app.pid_shell.editor.wide {
            column![capsule, popover]
        } else {
            column![popover, capsule]
        })
        .spacing(6)
        .align_x(alignment::Horizontal::Right)
        .into()
    } else {
        capsule.into()
    }
}

pub(in crate::app) fn canvas_overlays<'a>(app: &'a OpenCADStudio) -> Vec<Element<'a, AppMessage>> {
    let theme = app.pid_shell.theme;
    let radius = NumberToken::RadiusSm.value(theme);
    let interactive = !app.dialog_is_up();
    let active_ov = app.pid_shell.editor.active_overlay;

    let (window_width, window_height) = app.pid_shell.window().unwrap_or((1600., 1000.));
    let (dock, inspector, _) = app.pid_shell.editor.insets(window_height);
    let width = window_width - app.pid_shell.nav_width_for(PidScreen::Editor) - dock - inspector;
    let compact = width < 249.;
    let ov_pill = |ov: CanvasOverlay, label: &'static str, short: &'static str| {
        let active = active_ov == Some(ov);
        let control = button(
            container(
                text(if compact { short } else { label })
                    .wrapping(text::Wrapping::None)
                    .size(11)
                    .font(ui(
                        theme,
                        if active {
                            font::Weight::Semibold
                        } else {
                            font::Weight::Normal
                        },
                    ))
                    .color(
                        if active {
                            ColorToken::Accent
                        } else {
                            ColorToken::TextSecondary
                        }
                        .ui(theme),
                    ),
            )
            .padding([5, if compact { 6 } else { 7 }])
            .style(move |_| {
                if active {
                    filled(
                        theme,
                        ColorToken::AccentSoft,
                        Some(ColorToken::Accent),
                        radius,
                    )
                } else {
                    container::Style::default()
                }
            }),
        )
        .padding(0)
        .style(bare)
        .on_press_maybe(interactive.then(|| send(Message::ToggleOverlay(ov))));
        PosReport::owned(
            part(&format!("overlay:{ov:?}")),
            super::style::pid_tooltip(
                theme,
                control,
                format!("叠加层 · {label}"),
                iced::widget::tooltip::Position::Bottom,
            ),
        )
    };

    let mut options = row![].spacing(4).align_y(alignment::Vertical::Center);
    if width >= 292. {
        options = options.push(
            text("叠加层")
                .size(11)
                .font(ui(theme, font::Weight::Medium))
                .color(ColorToken::TextMuted.ui(theme)),
        );
    }
    let overlay_strip = container(
        options
            .push(ov_pill(CanvasOverlay::Flow, "工艺流路", "流路"))
            .push(ov_pill(CanvasOverlay::Isolation, "隔离标注", "隔离"))
            .push(ov_pill(CanvasOverlay::Revision, "版次比对", "比对")),
    )
    .padding([4, 8])
    .style(move |_| filled(theme, ColorToken::BgPanel, Some(ColorToken::Border), radius));

    let wide = app.pid_shell.editor.wide;
    let top_right = container(opaque(overlay_strip))
        .width(Fill)
        .height(Fill)
        .padding(14)
        .align_x(alignment::Horizontal::Right)
        .align_y(if wide && width < 950. {
            alignment::Vertical::Bottom
        } else {
            alignment::Vertical::Top
        });

    let tools = container(opaque(floating_toolbar(app)))
        .width(Fill)
        .height(Fill)
        .padding(14)
        .align_x(if wide {
            alignment::Horizontal::Left
        } else {
            alignment::Horizontal::Center
        })
        .align_y(if wide {
            alignment::Vertical::Top
        } else {
            alignment::Vertical::Bottom
        });

    let mut out: Vec<Element<'a, AppMessage>> = drafting::overlay(app).into_iter().collect();
    out.extend([top_right.into(), tools.into()]);
    if app.pid_shell.editor.context_open {
        out.push(
            container(button(text("追踪工艺流路").size(12)).on_press(send(Message::TraceContext)))
                .center_x(Fill)
                .center_y(Fill)
                .into(),
        );
    }
    if active_ov == Some(CanvasOverlay::Flow) {
        out.push(flow_trace_drawer(app));
    }
    out
}

/// E01c：按需从底部滑出的 72px 工艺流路追踪抽屉（默认收起，仅开启 Flow 叠加层时渲染）。
fn flow_trace_drawer<'a>(app: &'a OpenCADStudio) -> Element<'a, AppMessage> {
    let theme = app.pid_shell.theme;
    let md_radius = NumberToken::RadiusMd.value(theme);
    let interactive = !app.dialog_is_up();

    let mut nodes_row = row![text("工艺流路追踪")
        .size(11.5)
        .font(ui(theme, font::Weight::Semibold))
        .color(ColorToken::Accent.ui(theme)),]
    .spacing(8)
    .align_y(alignment::Vertical::Center);

    for (idx, step) in app.pid_shell.editor.trace.iter().enumerate() {
        if idx > 0 {
            nodes_row = nodes_row.push(text(" · ").size(11));
        }
        nodes_row = nodes_row.push(
            button(text(step.label.clone()).size(11))
                .style(bare)
                .on_press_maybe(
                    interactive.then_some(send(Message::FocusTrace(step.tab, step.handle))),
                ),
        );
    }
    if app.pid_shell.editor.trace_origin.is_some() {
        nodes_row = nodes_row
            .push(button(text("返回起点").size(11)).on_press(send(Message::ReturnFromTrace)));
    }
    if app.pid_shell.editor.trace.is_empty() {
        nodes_row = nodes_row.push(
            text("当前图纸暂无可追踪的工艺连接节点")
                .size(11.5)
                .font(ui(theme, font::Weight::Normal))
                .color(ColorToken::TextMuted.ui(theme)),
        );
    }

    let drawer = container(
        row![
            scrollable(nodes_row)
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::default(),
                ))
                .width(Fill),
            super::style::pid_tooltip(
                theme,
                button(icon(
                    include_bytes!("../../../assets/icons/ui/close.svg"),
                    12.0,
                    theme,
                    ColorToken::TextSecondary,
                ))
                .padding(4)
                .style(bare)
                .on_press_maybe(interactive.then(|| send(Message::ToggleOverlay(CanvasOverlay::Flow)))),
                "收起工艺流路追踪抽屉（Esc）",
                iced::widget::tooltip::Position::Top,
            ),
        ]
        .spacing(12)
        .align_y(alignment::Vertical::Center),
    )
    .width(Length::Fixed(760.0))
    .height(Length::Fixed(52.0))
    .padding([0, 14])
    .align_y(alignment::Vertical::Center)
    .style(move |_| filled(theme, ColorToken::BgPanel, Some(ColorToken::BorderStrong), md_radius));

    container(opaque(drawer))
        .width(Fill)
        .height(Fill)
        .padding(Padding {
            top: 0.0,
            right: 24.0,
            bottom: 64.0,
            left: 24.0,
        })
        .align_x(alignment::Horizontal::Center)
        .align_y(alignment::Vertical::Bottom)
        .into()
}

/// E01b 新建标准图纸与只读参考底图弹窗。
pub(crate) fn template_modal_view(app: &OpenCADStudio) -> Option<Element<'_, AppMessage>> {
    let ed = &app.pid_shell.editor;
    if !ed.template_modal_open {
        return None;
    }
    let theme = app.pid_shell.theme;
    let radius = NumberToken::RadiusSm.value(theme);
    let md_radius = NumberToken::RadiusMd.value(theme);

    let mut size_row = row![].spacing(8);
    for sz in ["A0", "A1", "A2", "A3"] {
        let active = ed.template_size == sz;
        size_row = size_row.push(
            button(
                container(
                    text(sz)
                        .size(12)
                        .font(mono(
                            theme,
                            if active {
                                font::Weight::Bold
                            } else {
                                font::Weight::Normal
                            },
                        ))
                        .color(if active {
                            ColorToken::Accent
                        } else {
                            ColorToken::TextPrimary
                        }
                        .color(theme)),
                )
                .padding([6, 14])
                .style(move |_| {
                    filled(
                        theme,
                        if active {
                            ColorToken::AccentSoft
                        } else {
                            ColorToken::BgRaised
                        },
                        Some(if active {
                            ColorToken::Accent
                        } else {
                            ColorToken::Border
                        }),
                        radius,
                    )
                }),
            )
            .padding(0)
            .style(bare)
            .on_press(send(Message::SetTemplateSize(sz))),
        );
    }

    let card = container(
        column![
            row![
                text("新建标准图纸与参考底图")
                    .size(15)
                    .font(ui(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.ui(theme)),
                Space::new().width(Fill),
                button(icon(
                    include_bytes!("../../../assets/icons/ui/close.svg"),
                    13.0,
                    theme,
                    ColorToken::TextSecondary,
                ))
                .padding(4)
                .style(bare)
                .on_press(send(Message::CloseTemplateModal)),
            ]
            .align_y(alignment::Vertical::Center),
            row![
                text("选择标准图幅 · 横向 · 毫米")
                    .size(12)
                    .font(ui(theme, font::Weight::Medium))
                    .color(ColorToken::TextSecondary.ui(theme)),
                Space::new().width(Fill),
                button(text("管理图框模板 →").size(12))
                    .style(bare)
                    .on_press(send(Message::ManageTemplate))
            ]
            .align_y(alignment::Vertical::Center),
            size_row,
            text("图纸图号与名称（可选，后续可在图签内补充）")
                .size(12)
                .font(ui(theme, font::Weight::Medium))
                .color(ColorToken::TextSecondary.ui(theme)),
            text_input("图号，例如 PID-1001-01", &ed.template_dwg_no)
                .size(12.5)
                .font(ui(theme, font::Weight::Normal))
                .padding([8, 10])
                .style(move |g, s| super::style::input_style(theme, g, s))
                .on_input(|v| send(Message::TemplateDwgNoChanged(v))),
            text_input("图名，例如 急冷油循环系统", &ed.template_dwg_title)
                .size(12.5)
                .font(ui(theme, font::Weight::Normal))
                .padding([8, 10])
                .style(move |g, s| super::style::input_style(theme, g, s))
                .on_input(|v| send(Message::TemplateDwgTitleChanged(v))),
            text_input("版次", &ed.reference.revision)
                .size(12)
                .padding([6, 10])
                .style(move |g, s| super::style::input_style(theme, g, s))
                .on_input(|v| send(Message::TemplateRevisionChanged(v))),
            checkbox(ed.template_with_underlay)
                .label("挂载只读参考底图图层（不纳入工程位号识别）")
                .size(14)
                .text_size(12)
                .font(ui(theme, font::Weight::Normal))
                .on_toggle(|v| send(Message::ToggleTemplateUnderlay(v))),
            template::fields(ed, theme),
            row![
                Space::new().width(Fill),
                super::style::action_button(
                    theme,
                    "取消",
                    None,
                    super::style::ButtonTone::Secondary,
                    Some(send(Message::CloseTemplateModal)),
                ),
                super::style::action_button(
                    theme,
                    "创建图纸并进入画布",
                    Some(include_bytes!("../../../assets/icons/ui/check.svg")),
                    super::style::ButtonTone::Primary,
                    Some(send(Message::ConfirmCreateFromTemplate)),
                ),
            ]
            .spacing(10)
            .align_y(alignment::Vertical::Center),
        ]
        .spacing(12),
    )
    .width(Length::Fixed(500.0))
    .padding(20)
    .style(move |_| {
        super::style::surface_style(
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
                .style(bare)
                .on_press(send(Message::CloseTemplateModal)),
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
    .style(move |_| super::style::modal_backdrop_style(theme));

    Some(PosReport::owned("PID_EDITOR:template_modal".to_owned(), opaque(overlay)).into())
}

/// Left 244px dock drawer: 元件库 / 图纸图层 / 大纲 + 底部图层快捷条。
fn palette(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let ed = &app.pid_shell.editor;
    let radius = NumberToken::RadiusSm.value(theme);
    let usable = has_drawing(app) && writable(app);

    let dock_tab_btn = |t: DockTab, label: &'static str| {
        let active = ed.dock_tab == t;
        button(
            container(
                text(label)
                    .size(11.5)
                    .font(ui(
                        theme,
                        if active {
                            font::Weight::Semibold
                        } else {
                            font::Weight::Normal
                        },
                    ))
                    .color(
                        if active {
                            ColorToken::Accent
                        } else {
                            ColorToken::TextSecondary
                        }
                        .color(theme),
                    ),
            )
            .padding([4, 8])
            .style(move |_| {
                if active {
                    filled(theme, ColorToken::AccentSoft, None, radius)
                } else {
                    container::Style::default()
                }
            }),
        )
        .padding(0)
        .style(bare)
        .on_press(send(Message::SetDockTab(t)))
    };

    let dock_header = container(
        row![
            dock_tab_btn(DockTab::Symbols, "元件库"),
            dock_tab_btn(DockTab::Layers, "图层"),
            dock_tab_btn(DockTab::Outline, "大纲"),
            Space::new().width(Fill),
            button(
                container(icon(
                    include_bytes!("../../../assets/icons/ui/tri_left.svg"),
                    11.0,
                    theme,
                    ColorToken::TextSecondary,
                ))
                .width(22)
                .height(22)
                .center_x(22)
                .center_y(22),
            )
            .padding(0)
            .style(bare)
            .on_press(send(Message::ToggleDock)),
        ]
        .spacing(4)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([8, 10])
    .style(move |_| filled(theme, ColorToken::BgPanel, Some(ColorToken::Border), 0.0));

    let body: Element<'_, AppMessage> = match ed.dock_tab {
        DockTab::Symbols => {
            let search = text_input("搜索元件…", &ed.symbol_query)
                .size(11.5)
                .font(ui(theme, font::Weight::Normal))
                .padding([5, 8])
                .on_input(|v| send(Message::SymbolQueryChanged(v)));

            let cat_pill = |id: Option<String>, label: String| {
                let active = ed.symbol_category == id;
                button(
                    container(
                        text(label)
                            .size(10.5)
                            .font(ui(
                                theme,
                                if active {
                                    font::Weight::Semibold
                                } else {
                                    font::Weight::Normal
                                },
                            ))
                            .color(
                                if active {
                                    ColorToken::Accent
                                } else {
                                    ColorToken::TextSecondary
                                }
                                .color(theme),
                            ),
                    )
                    .padding([3, 7])
                    .style(move |_| {
                        filled(
                            theme,
                            if active {
                                ColorToken::AccentSoft
                            } else {
                                ColorToken::BgRaised
                            },
                            Some(if active {
                                ColorToken::Accent
                            } else {
                                ColorToken::Border
                            }),
                            radius,
                        )
                    }),
                )
                .padding(0)
                .style(bare)
                .on_press(send(Message::SelectSymbolCategory(id)))
            };

            let mut cat_row = row![cat_pill(None, "全部".to_owned())].spacing(4);
            for cat in app.pid_symbols.categories() {
                cat_row = cat_row.push(cat_pill(Some(cat.id.clone()), cat.label.clone()));
            }

            let q = ed.symbol_query.trim().to_ascii_lowercase();
            let mut matched = Vec::new();
            for cat in app.pid_symbols.categories() {
                if let Some(ref sel_cat) = ed.symbol_category {
                    if &cat.id != sel_cat {
                        continue;
                    }
                }
                for sym in &cat.symbols {
                    let block = block_name(&cat.id, &sym.id);
                    if q.is_empty()
                        || sym.label.to_ascii_lowercase().contains(&q)
                        || sym.id.to_ascii_lowercase().contains(&q)
                        || block.to_ascii_lowercase().contains(&q)
                        || cat.label.to_ascii_lowercase().contains(&q)
                        || app.pid_symbols.matches_alias(&block, &q)
                    {
                        matched.push((cat, sym, block));
                    }
                }
            }

            let mut grid_col = column![].spacing(8);
            for pair in matched.chunks(2) {
                let mut pair_row = row![].spacing(8);
                for (cat, sym, block) in pair {
                    let lit = has_drawing(app) && symbol_is_lit(app, block);
                    let ink = if lit {
                        ColorToken::Accent
                    } else if usable {
                        ColorToken::TextPrimary
                    } else {
                        ColorToken::TextMuted
                    };
                    let icon_ink = if lit {
                        ColorToken::Accent
                    } else if usable {
                        ColorToken::LineProcess
                    } else {
                        ColorToken::TextMuted
                    };
                    let card_sub = if sym.ports.is_empty() {
                        cat.label.clone()
                    } else {
                        format!("{} · {} 口", cat.label, sym.ports.len())
                    };
                    let card = container(
                        column![
                            symbol_icon(&sym.geometry, 28.0, icon_ink.color(theme)),
                            text(sym.label.clone())
                                .size(11)
                                .font(ui(theme, font::Weight::Medium))
                                .color(ink.color(theme)),
                            text(card_sub)
                                .size(9.5)
                                .font(ui(theme, font::Weight::Normal))
                                .color(ColorToken::TextMuted.ui(theme)),
                        ]
                        .spacing(3)
                        .align_x(alignment::Horizontal::Center),
                    )
                    .width(Fill)
                    .padding([8, 4])
                    .align_x(alignment::Horizontal::Center)
                    .style(move |_| {
                        if lit {
                            filled(theme, ColorToken::AccentSoft, Some(ColorToken::Accent), radius)
                        } else {
                            filled(theme, ColorToken::BgRaised, Some(ColorToken::Border), radius)
                        }
                    });
                    let pressed = button(card)
                        .width(Fill)
                        .padding(0)
                        .style(bare)
                        .on_press_maybe(usable.then(|| send(Message::Symbol(block.clone()))));
                    pair_row = pair_row.push(PosReport::owned(
                        part(&format!("symbol:{block}")),
                        iced::widget::tooltip(
                            pressed,
                            container(
                                text(format!("{} · {}", cat.label, sym.label))
                                    .size(11)
                                    .font(ui(theme, font::Weight::Normal))
                                    .color(ColorToken::TextPrimary.ui(theme)),
                            )
                            .padding([4, 8])
                            .style(move |_| {
                                filled(
                                    theme,
                                    ColorToken::BgRaised,
                                    Some(ColorToken::BorderStrong),
                                    radius,
                                )
                            }),
                            iced::widget::tooltip::Position::Right,
                        )
                        .gap(6),
                    ));
                }
                if pair.len() == 1 {
                    pair_row = pair_row.push(Space::new().width(Fill));
                }
                grid_col = grid_col.push(pair_row);
            }

            let new_custom_btn = button(
                container(
                    text("+ 新建自定义符号 →")
                        .size(11)
                        .font(ui(theme, font::Weight::Medium))
                        .color(ColorToken::Accent.ui(theme)),
                )
                .width(Fill)
                .padding([6, 10])
                .align_x(alignment::Horizontal::Center)
                .style(move |_| {
                    filled(
                        theme,
                        ColorToken::AccentSoft,
                        Some(ColorToken::Border),
                        radius,
                    )
                }),
            )
            .width(Fill)
            .padding(0)
            .style(bare)
            .on_press(send(Message::OpenAssetSymbols));

            let mut bottom_layers = column![].spacing(4);
            let mut has_layers = false;
            if has_drawing(app) {
                let summary = PidViewSummary::of(&app.tabs[app.active_tab].scene.document);
                if !summary.layers.is_empty() {
                    has_layers = true;
                    bottom_layers = bottom_layers.push(
                        text(format!("图层 ({})", summary.layers.len()))
                            .size(11)
                            .font(ui(theme, font::Weight::Semibold))
                            .color(ColorToken::TextSecondary.ui(theme)),
                    );
                    for layer in summary.layers.iter().take(4) {
                        let lname = layer.name.clone();
                        let next = !layer.on;
                        let tint = if layer.on {
                            ColorToken::Accent
                        } else {
                            ColorToken::TextMuted
                        };
                        bottom_layers = bottom_layers.push(
                            button(
                                row![
                                    icon(
                                        if layer.on {
                                            include_bytes!("../../../assets/icons/ui/eye.svg")
                                        } else {
                                            include_bytes!("../../../assets/icons/ui/eye_off.svg")
                                        },
                                        12.0,
                                        theme,
                                        tint,
                                    ),
                                    text(format!("{} ({})", layer.name, layer.entities))
                                        .size(11)
                                        .font(ui(theme, font::Weight::Normal))
                                        .color(if layer.on {
                                            ColorToken::TextPrimary
                                        } else {
                                            ColorToken::TextMuted
                                        }.color(theme)),
                                ]
                                .spacing(6)
                                .align_y(alignment::Vertical::Center),
                            )
                            .width(Fill)
                            .padding([3, 4])
                            .style(bare)
                            .on_press(send(Message::ToggleLayerVisibility(lname, next))),
                        );
                    }
                }
            }

            let mut content_col = column![
                container(column![search, scrollable(cat_row).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::default())).width(Fill)].spacing(8)).padding(10),
                scrollable(container(grid_col).padding([4, 10])).height(Fill),
                container(new_custom_btn).padding([8, 10]),
            ]
            .height(Fill);

            if has_layers {
                content_col = content_col
                    .push(hairline(theme))
                    .push(container(bottom_layers).padding([8, 10]));
            }
            content_col.into()
        }
        DockTab::Layers => {
            if !has_drawing(app) {
                note(theme, "打开或新建图纸后可管理图层".to_owned())
            } else {
                let summary = PidViewSummary::of(&app.tabs[app.active_tab].scene.document);
                let mut rows = column![].spacing(4).padding(10);
                let doc = &app.tabs[app.active_tab].scene.document;
                for (name, label) in [
                    (template::REFERENCE, "参考底图 · 只读"),
                    (template::FRAME, "图框 · 只读"),
                ] {
                    if let Some(layer) = doc.layers.get(name) {
                        let on = !layer.flags.off;
                        rows = rows.push(
                            checkbox(on)
                                .label(label)
                                .size(14)
                                .text_size(12)
                                .on_toggle_maybe(writable(app).then_some(move |v| {
                                    send(Message::ToggleLayerVisibility(name.into(), v))
                                })),
                        );
                    }
                }
                for layer in &summary.layers {
                    let lname = layer.name.clone();
                    let next = !layer.on;
                    let tint = if layer.on {
                        ColorToken::Accent
                    } else {
                        ColorToken::TextMuted
                    };
                    rows = rows.push(
                        button(
                            container(
                                row![
                                    icon(
                                        if layer.on {
                                            include_bytes!("../../../assets/icons/ui/eye.svg")
                                        } else {
                                            include_bytes!("../../../assets/icons/ui/eye_off.svg")
                                        },
                                        13.0,
                                        theme,
                                        tint,
                                    ),
                                    text(layer.name.clone())
                                        .size(11.5)
                                        .font(ui(theme, font::Weight::Medium))
                                        .color(ColorToken::TextPrimary.ui(theme)),
                                    Space::new().width(Fill),
                                    text(format!("{}", layer.entities))
                                        .size(11)
                                        .font(mono(theme, font::Weight::Normal))
                                        .color(ColorToken::TextMuted.ui(theme)),
                                ]
                                .spacing(8)
                                .align_y(alignment::Vertical::Center),
                            )
                            .width(Fill)
                            .padding([6, 8])
                            .style(move |_| filled(theme, ColorToken::BgRaised, Some(ColorToken::Border), radius)),
                        )
                        .width(Fill)
                        .padding(0)
                        .style(bare)
                        .on_press(send(Message::ToggleLayerVisibility(lname, next))),
                    );
                }
                scrollable(rows).height(Fill).into()
            }
        }
        DockTab::Outline => {
            if !has_drawing(app) {
                note(theme, "打开或新建图纸后显示对象大纲".to_owned())
            } else {
                let doc = &app.tabs[app.active_tab].scene.document;
                let mut rows = column![].spacing(4).padding(10);
                let mut count = 0usize;
                for ent in doc.model_space_entities() {
                    let h = ent.common().handle;
                    let Some(author) = PidAuthor::load(doc, h) else {
                        continue;
                    };
                    count += 1;
                    let tag = if author.tag.trim().is_empty() {
                        format!("0x{:X}", h.value())
                    } else {
                        author.tag.clone()
                    };
                    let kind = class_name(&author.type_code)
                        .map(str::to_owned)
                        .unwrap_or_else(|| author.type_code.clone());
                    rows = rows.push(
                        button(
                            container(
                                row![
                                    text(tag)
                                        .size(11.5)
                                        .font(mono(theme, font::Weight::Semibold))
                                        .color(ColorToken::TextPrimary.ui(theme)),
                                    Space::new().width(Fill),
                                    text(kind)
                                        .size(10.5)
                                        .font(ui(theme, font::Weight::Normal))
                                        .color(ColorToken::TextSecondary.ui(theme)),
                                ]
                                .spacing(6)
                                .align_y(alignment::Vertical::Center),
                            )
                            .width(Fill)
                            .padding([6, 8])
                            .style(move |_| filled(theme, ColorToken::BgRaised, Some(ColorToken::Border), radius)),
                        )
                        .width(Fill)
                        .padding(0)
                        .style(bare)
                        .on_press(send(Message::SelectOutlineHandle(h))),
                    );
                    if count >= 120 {
                        break;
                    }
                }
                if count == 0 {
                    note(theme, "当前图纸暂无 P&ID 对象".to_owned())
                } else {
                    scrollable(rows).height(Fill).into()
                }
            }
        }
    };

    container(column![dock_header, body].height(Fill))
        .width(PALETTE_WIDTH)
        .height(Fill)
        .style(move |_| panel(theme))
        .into()
}

/// Document tabs live in `top_strip`; keep `tabs` omitted as an extra bar.

/// What stands where the drawing would while no drawing is open — in the
/// place of the general interface's Start page, which this screen does not
/// show. `OpenCADStudio::view_classic` draws it there.
pub(in crate::app) fn no_drawing(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let action = |name: &str,
                  label: &'static str,
                  message: AppMessage,
                  fill: ColorToken,
                  stroke: Option<ColorToken>,
                  ink: ColorToken| {
        PosReport::owned(
            part(name),
            button(
                container(
                    text(label)
                        .size(12)
                        .font(ui(theme, font::Weight::Medium))
                        .color(ink.color(theme)),
                )
                .padding([7, 14])
                .style(move |_| filled(theme, fill, stroke, NumberToken::RadiusSm.value(theme))),
            )
            .padding(0)
            .style(bare)
            .on_press(message),
        )
    };
    let empty_center = container(
        column![
            text("没有打开的图纸")
                .size(14)
                .font(ui(theme, font::Weight::Semibold))
                .color(ColorToken::TextPrimary.ui(theme)),
            text("新建一张，或打开已有的图纸文件。")
                .size(12)
                .font(ui(theme, font::Weight::Normal))
                .color(ColorToken::TextMuted.ui(theme)),
            row![
                action(
                    "empty-new",
                    "新建图纸",
                    send(Message::OpenTemplateModal),
                    ColorToken::Accent,
                    None,
                    ColorToken::TextOnAccent
                ),
                action(
                    "empty-open",
                    "打开图纸",
                    AppMessage::OpenFile,
                    ColorToken::BgRaised,
                    Some(ColorToken::BorderStrong),
                    ColorToken::TextPrimary
                ),
            ]
            .spacing(8),
        ]
        .spacing(10)
        .align_x(alignment::Horizontal::Center),
    )
    .width(Fill)
    .height(Fill)
    .center_x(Fill)
    .center_y(Fill)
    .style(move |_| container::Style {
        background: Some(Background::Color(ColorToken::BgCanvas.color(theme))),
        ..container::Style::default()
    });

    let disabled_pill = container(opaque(floating_toolbar(app)))
        .width(Fill)
        .height(Fill)
        .padding(14)
        .align_x(alignment::Horizontal::Center)
        .align_y(alignment::Vertical::Bottom);

    stack![empty_center, disabled_pill]
        .width(Fill)
        .height(Fill)
        .into()
}

/// 收口至底栏右侧的紧凑缩放控件（Wave 1：消除画布内双重缩放入口），保留 `zoom:out/in/fit` 边界键。
pub(in crate::app) fn zoom_control(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let step = |name: &str, art: &'static [u8], line: &str, tip: &'static str| {
        PosReport::owned(
            part(name),
            super::style::pid_tooltip(
                theme,
                button(icon(art, 12.0, theme, ColorToken::TextSecondary))
                    .padding([1, 2])
                    .style(bare)
                    .on_press(AppMessage::Command(line.to_owned())),
                tip,
                iced::widget::tooltip::Position::Top,
            ),
        )
    };
    row![
        step(
            "zoom:out",
            include_bytes!("../../../assets/icons/ui/minus.svg"),
            "ZOOM OUT",
            "缩小画布视图"
        ),
        step(
            "zoom:in",
            include_bytes!("../../../assets/icons/ui/plus.svg"),
            "ZOOM IN",
            "放大画布视图"
        ),
        step(
            "zoom:fit",
            include_bytes!("../../../assets/icons/zoom_ext.svg"),
            "ZOOM EXTENTS",
            "适应画布显示（Ctrl+0）"
        ),
    ]
    .spacing(6)
    .align_y(alignment::Vertical::Center)
    .into()
}

/// One row of the inspector: a label over a box. `field` is the row's id
/// when the value can be typed over. The box is on the warning colours
/// while a clicked rule-check result names the row (P&ID panel spec §3.6).
#[allow(clippy::too_many_arguments)]
fn field<'a>(
    app: &'a OpenCADStudio,
    handle: document::Handle,
    label: String,
    value: String,
    field: Option<String>,
    required: bool,
    editable: bool,
    writer_caption: Option<String>,
) -> Element<'a, AppMessage> {
    let theme = app.pid_shell.theme;
    let mut heading = row![text(label.clone())
        .size(11)
        .font(ui(theme, font::Weight::Normal))
        .color(ColorToken::TextSecondary.ui(theme))]
    .spacing(4)
    .align_y(alignment::Vertical::Center);
    if required {
        heading = heading.push(
            text("*")
                .size(11)
                .font(ui(theme, font::Weight::Normal))
                .color(ColorToken::Danger.ui(theme)),
        );
    }
    if let Some(caption) = writer_caption {
        heading = heading.push(Space::new().width(Fill));
        heading = heading.push(PosReport::owned(
            part(&format!("field-writer-{label}")),
            text(caption)
                .size(10)
                .font(mono(theme, font::Weight::Normal))
                .color(ColorToken::TextMuted.ui(theme)),
        ));
    }
    let lit = field
        .as_deref()
        .is_some_and(|id| app.pid_verify_row_highlighted(app.active_tab, id));
    let (ground, edge) = if lit {
        (ColorToken::AmberSoft, ColorToken::Amber)
    } else {
        (ColorToken::BgInput, ColorToken::BorderControl)
    };
    let boxed = |inside: Element<'a, AppMessage>| {
        container(inside)
            .width(Fill)
            .padding([7, 10])
            .style(move |_| {
                filled(
                    theme,
                    ground,
                    Some(edge),
                    NumberToken::RadiusSm.value(theme),
                )
            })
    };
    let body: Element<'a, AppMessage> = match field.filter(|_| editable) {
        Some(field) => {
            let typed = app
                .pid_shell
                .editor
                .editing
                .as_ref()
                .filter(|(of, row, _)| *of == handle && *row == field)
                .map(|(_, _, text)| text.clone());
            let row_id = field.clone();
            let input = text_input("", &typed.unwrap_or(value))
                .id(field_id(handle, &field))
                .size(12)
                .font(mono(theme, font::Weight::Normal))
                .padding(0)
                .style(move |general: &iced::Theme, status| text_input::Style {
                    // The box round it is the row's; the field is flat.
                    background: Background::Color(Color::TRANSPARENT),
                    border: Border::default(),
                    value: ColorToken::TextPrimary.ui(theme),
                    selection: ColorToken::AccentSoft.ui(theme),
                    ..text_input::default(general, status)
                })
                .on_input(move |text| {
                    send(Message::FieldInput {
                        handle,
                        field: row_id.clone(),
                        text,
                    })
                })
                .on_submit(send(Message::FieldSubmit));
            PosReport::owned(part(&format!("field:{field}")), boxed(input.into())).into()
        }
        None => boxed(
            text(value)
                .size(12)
                .font(mono(theme, font::Weight::Normal))
                .color(ColorToken::TextPrimary.ui(theme))
                .into(),
        )
        .into(),
    };
    column![heading, body].spacing(6).width(Fill).into()
}

/// A line of the inspector's last block: a name and what it is.
fn key_value<'a>(theme: PidTheme, key: &'static str, value: String) -> Element<'a, AppMessage> {
    row![
        text(key)
            .size(12)
            .font(ui(theme, font::Weight::Normal))
            .color(ColorToken::TextSecondary.ui(theme)),
        Space::new().width(Fill),
        text(value)
            .size(12)
            .font(mono(theme, font::Weight::Normal))
            .color(ColorToken::TextPrimary.ui(theme)),
    ]
    .width(Fill)
    .into()
}

/// What the inspector says when it has no object to show.
fn note<'a>(theme: PidTheme, line: String) -> Element<'a, AppMessage> {
    container(
        text(line)
            .size(12)
            .font(ui(theme, font::Weight::Normal))
            .color(ColorToken::TextMuted.ui(theme)),
    )
    .padding(16)
    .into()
}

/// The first line of what the inspector shows of what a `.pid` import
/// placed: the mark an object's tag has, and `line`.
fn headline<'a>(theme: PidTheme, line: String, ink: ColorToken) -> Element<'a, AppMessage> {
    row![
        icon(
            include_bytes!("../../../assets/icons/pid_palette.svg"),
            16.0,
            theme,
            ColorToken::Accent
        ),
        text(line)
            .size(15)
            .font(mono(theme, font::Weight::Semibold))
            .color(ink.color(theme)),
    ]
    .spacing(8)
    .align_y(alignment::Vertical::Center)
    .into()
}

/// The hairline between two blocks of the inspector.
fn hairline<'a>(theme: PidTheme) -> Element<'a, AppMessage> {
    container(Space::new())
        .width(Fill)
        .height(1)
        .style(move |_| container::Style {
            background: Some(Background::Color(
                ColorToken::Border.ui(theme).scale_alpha(0.5),
            )),
            ..container::Style::default()
        })
        .into()
}

/// What the inspector shows of a symbol a `.pid` import placed: its tag,
/// what the drawing file says it is, and what its labels read. Every row
/// is read and none is typed over.
fn imported_symbol<'a>(app: &'a OpenCADStudio, symbol: ImportedSymbol) -> Element<'a, AppMessage> {
    let theme = app.pid_shell.theme;
    let handle = symbol.handle;
    let (title, ink) = match symbol.tag {
        Some(tag) => (tag, ColorToken::TextPrimary),
        None => (NO_TAG.to_owned(), ColorToken::TextMuted),
    };
    let stated = |label: &str, value: String| {
        field(app, handle, label.to_owned(), value, None, false, false, None)
    };
    let mut fields = column![stated("类型", symbol.kind)].spacing(14);
    for (label, value) in [
        ("符号", symbol.symbol),
        ("位号来源", symbol.tag_source),
        ("图纸文件里的名字", symbol.name_in_file),
    ] {
        if let Some(value) = value {
            fields = fields.push(stated(label, value));
        }
    }

    let count = symbol.labels.len();
    let mut labels = column![row![
        text("标注")
            .size(11)
            .font(ui(theme, font::Weight::Semibold))
            .color(ColorToken::TextMuted.ui(theme)),
        Space::new().width(Fill),
        text(format!("{count} 条"))
            .size(12)
            .font(mono(theme, font::Weight::Normal))
            .color(ColorToken::TextSecondary.ui(theme)),
    ]
    .width(Fill)]
    .spacing(10);
    for label in symbol.labels.into_iter().take(LABELS_LISTED) {
        labels = labels.push(
            text(label)
                .size(12)
                .font(mono(theme, font::Weight::Normal))
                .color(ColorToken::TextPrimary.ui(theme)),
        );
    }
    if count > LABELS_LISTED {
        labels = labels.push(
            text(format!("另有 {} 条", count - LABELS_LISTED))
                .size(12)
                .font(ui(theme, font::Weight::Normal))
                .color(ColorToken::TextMuted.ui(theme)),
        );
    }

    scrollable(column![
        container(headline(theme, title, ink))
            .width(Fill)
            .padding(16),
        hairline(theme),
        container(fields).width(Fill).padding(16),
        hairline(theme),
        container(labels).width(Fill).padding(16),
    ])
    .height(Fill)
    .into()
}

/// What the inspector shows of the lettering of a label a `.pid` import
/// placed: what it reads, and what its label hangs on.
fn imported_label<'a>(theme: PidTheme, label: ImportedLabel) -> Element<'a, AppMessage> {
    container(
        column![
            headline(theme, label.text, ColorToken::TextPrimary),
            text(label.of)
                .size(12)
                .font(ui(theme, font::Weight::Normal))
                .color(ColorToken::TextSecondary.ui(theme)),
        ]
        .spacing(8),
    )
    .width(Fill)
    .padding(16)
    .into()
}

fn field_id(handle: document::Handle, field: &str) -> iced::widget::Id {
    iced::widget::Id::from(format!("pid-editor:{}:{field}", handle.value()))
}

pub(super) fn draft_focus(app: &OpenCADStudio) -> Option<iced::widget::Id> {
    let ed = &app.pid_shell.editor;
    let (handle, field, _) = ed.editing.as_ref()?;
    (ed.inspector_tab == InspectorTab::Properties && !ed.history_open && writable(app))
        .then(|| field_id(*handle, field))
}

fn inspector(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let wide = app.pid_shell.editor.wide;
    let width = if wide {
        Fill
    } else {
        Length::Fixed(INSPECTOR_WIDTH)
    };
    let theme = app.pid_shell.theme;
    let radius = NumberToken::RadiusSm.value(theme);
    if app.pid_shell.editor.history_open {
        return container(super::collab_ui::history_panel(app))
            .width(width)
            .height(Fill)
            .style(move |_| panel(theme))
            .into();
    }

    let cur_tab = app.pid_shell.editor.inspector_tab;
    let insp_tab_btn = |t: InspectorTab, label: &'static str| {
        let active = cur_tab == t;
        button(
            container(
                text(label)
                    .size(11.5)
                    .font(ui(
                        theme,
                        if active {
                            font::Weight::Semibold
                        } else {
                            font::Weight::Normal
                        },
                    ))
                    .color(
                        if active {
                            ColorToken::Accent
                        } else {
                            ColorToken::TextSecondary
                        }
                        .color(theme),
                    ),
            )
            .padding([4, 9])
            .style(move |_| {
                if active {
                    filled(theme, ColorToken::AccentSoft, None, radius)
                } else {
                    container::Style::default()
                }
            }),
        )
        .padding(0)
        .style(bare)
        .on_press(send(Message::SetInspectorTab(t)))
    };

    let tab_bar = container(
        row![
            insp_tab_btn(InspectorTab::Properties, "对象属性"),
            insp_tab_btn(InspectorTab::Recent, "最近操作"),
        ]
        .spacing(6)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([8, 12])
    .style(move |_| filled(theme, ColorToken::BgPanel, Some(ColorToken::Border), 0.0));

    if cur_tab == InspectorTab::Recent {
        let mut hist_col = column![text("当前图纸撤销队列")
            .size(11.5)
            .font(ui(theme, font::Weight::Semibold))
            .color(ColorToken::TextSecondary.ui(theme)),]
        .spacing(8)
        .padding(14);
        if !has_drawing(app) {
            hist_col = hist_col.push(
                text("暂无打开图纸")
                    .size(12)
                    .font(ui(theme, font::Weight::Normal))
                    .color(ColorToken::TextMuted.ui(theme)),
            );
        } else {
            let undo_stack = &app.tabs[app.active_tab].history.undo_stack;
            if undo_stack.is_empty() {
                hist_col = hist_col.push(
                    text("暂无历史操作记录")
                        .size(12)
                        .font(ui(theme, font::Weight::Normal))
                        .color(ColorToken::TextMuted.ui(theme)),
                );
            } else {
                for (step_idx, entry) in undo_stack.iter().rev().take(15).enumerate() {
                    hist_col = hist_col.push(
                        container(
                            row![
                                text(format!("#{}", undo_stack.len() - step_idx))
                                    .size(11)
                                    .font(mono(theme, font::Weight::Semibold))
                                    .color(ColorToken::Accent.ui(theme)),
                                text(match entry.label().to_string().as_str() {
                                    "PIDPROP" => "编辑对象属性".to_string(),
                                    "PIDPIPE" => "绘制管线或分支".to_string(),
                                    "PIDFITTING" => "插入管件".to_string(),
                                    "PIDCONNECTOR" => "放置页间连接符".to_string(),
                                    "PIDINSERT" => "放置元件".to_string(),
                                    label => label.to_owned(),
                                })
                                .size(11.5)
                                .font(ui(theme, font::Weight::Normal))
                                .color(ColorToken::TextPrimary.ui(theme)),
                            ]
                            .spacing(8)
                            .align_y(alignment::Vertical::Center),
                        )
                        .width(Fill)
                        .padding([6, 10])
                        .style(move |_| filled(theme, ColorToken::BgRaised, Some(ColorToken::Border), radius)),
                    );
                }
            }
        }
        return container(column![tab_bar, scrollable(hist_col).height(Fill)].height(Fill))
            .width(width)
            .height(Fill)
            .style(move |_| panel(theme))
            .into();
    }

    let inspected_now = inspected(app);
    let selected_tag: Option<String> = match &inspected_now {
        Inspected::Object(obj) => Some(obj.tag.clone()),
        _ => None,
    };
    let body: Element<'_, AppMessage> = match inspected_now {
        Inspected::Nothing => container(
            column![
                text("没有选中对象")
                    .size(12.5)
                    .font(ui(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.ui(theme)),
                text("点击画布中的设备、阀门或管线，即可编辑位号、工艺参数与查看拓扑连接。")
                    .size(11.5)
                    .font(ui(theme, font::Weight::Normal))
                    .color(ColorToken::TextMuted.ui(theme)),
            ]
            .spacing(6),
        )
        .padding(16)
        .into(),
        Inspected::Several(count) => note(theme, format!("选中了 {count} 个对象")),
        Inspected::Plain(kind) => note(theme, format!("{kind} · 不是 P&ID 对象")),
        Inspected::Symbol(symbol) => imported_symbol(app, symbol),
        Inspected::Label(label) => imported_label(theme, label),
        Inspected::Object(object) => {
            let remote_claim = super::collab_ui::remote_claim_on_tag(app, &object.tag);
            let row_editable = writable(app) && remote_claim.is_none();
            let mut title = row![
                icon(
                    include_bytes!("../../../assets/icons/pid_palette.svg"),
                    16.0,
                    theme,
                    ColorToken::Accent
                ),
                text(object.tag.clone())
                    .size(15)
                    .font(mono(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.ui(theme)),
                Space::new().width(Fill),
            ]
            .spacing(8)
            .align_y(alignment::Vertical::Center);
            if app.collab.wanted() && !object.tag.is_empty() && object.tag != "？" {
                title = title.push(PosReport::owned(
                    part("inspector-history-btn"),
                    button(
                        container(
                            text("修改历史")
                                .size(10.5)
                                .font(ui(theme, font::Weight::Medium))
                                .color(ColorToken::Accent.ui(theme)),
                        )
                        .padding([2, 6])
                        .style(move |_| {
                            filled(theme, ColorToken::AccentSoft, Some(ColorToken::Accent), 3.0)
                        }),
                    )
                    .padding(0)
                    .style(bare)
                    .on_press(send(Message::OpenHistory(object.tag.clone()))),
                ));
            }
            // The design's badge, for the one kind whose joins are recorded.
            if let Some((joined, total)) = object.ports {
                if total > 0 && joined == total {
                    title = title.push(
                        container(
                            row![
                                container(Space::new()).width(5).height(5).style(move |_| {
                                    filled(theme, ColorToken::Success, None, 2.5)
                                }),
                                text("已连接")
                                    .size(11)
                                    .font(ui(theme, font::Weight::Medium))
                                    .color(ColorToken::Success.ui(theme)),
                            ]
                            .spacing(5)
                            .align_y(alignment::Vertical::Center),
                        )
                        .padding([2, 8])
                        .style(move |_| filled(theme, ColorToken::SuccessSoft, None, 10.0)),
                    );
                }
            }
            let kind = match &object.symbol {
                Some(symbol) => format!("{} / {symbol}", object.type_code),
                None => object.type_code.clone(),
            };
            let mut head = column![
                title,
                text(kind)
                    .size(11)
                    .font(ui(theme, font::Weight::Normal))
                    .color(ColorToken::TextMuted.ui(theme)),
            ]
            .spacing(8);
            if let Some(line) = &object.line {
                head = head.push(
                    text(format!("所在管线 {line}"))
                        .size(11)
                        .font(mono(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.ui(theme)),
                );
            }
            if let Some((holder, exp)) = &remote_claim {
                head = head.push(super::collab_ui::inspector_remote_claim_notice(
                    theme, holder, *exp,
                ));
            }

            let mut fields = vec![field(
                app,
                object.handle,
                "位号".to_owned(),
                object.tag.clone(),
                Some(TAG_FIELD.to_owned()),
                true,
                row_editable,
                super::collab_ui::field_writer_caption(app, &object.tag, "tag"),
            )];
            for (key, value) in &object.fields {
                fields.push(field(
                    app,
                    object.handle,
                    key.clone(),
                    value.clone(),
                    Some(format!("{PROPS_FIELD_PREFIX}{key}")),
                    false,
                    row_editable,
                    super::collab_ui::field_writer_caption(app, &object.tag, key),
                ));
            }
            if let Some((scale, rotation)) = object.placement {
                fields.push(
                    row![
                        field(
                            app,
                            object.handle,
                            "缩放比例".to_owned(),
                            format!("{scale:.2}"),
                            None,
                            false,
                            false,
                            None,
                        ),
                        field(
                            app,
                            object.handle,
                            "旋转".to_owned(),
                            format!("{rotation:.0}°"),
                            None,
                            false,
                            false,
                            None,
                        ),
                    ]
                    .spacing(10)
                    .into(),
                );
            }

            let mut blocks = if wide {
                let fields = row(fields.into_iter().map(|f| container(f).width(162).into()))
                    .spacing(12)
                    .wrap();
                column![row![
                    container(head).width(200).padding([10, 14]),
                    container(fields).width(Fill).padding([10, 12]),
                ]
                .width(Fill)]
            } else {
                column![
                    container(head).width(Fill).padding(16),
                    hairline(theme),
                    container(column(fields).spacing(14))
                        .width(Fill)
                        .padding(16),
                ]
            };
            if let Some(msg) = &app.pid_shell.editor.edit_error {
                blocks = blocks.push(
                    container(
                        text(msg.clone())
                            .size(12)
                            .color(ColorToken::Danger.ui(theme)),
                    )
                    .padding(8),
                );
            }
            if let Some(connector) = &object.connector {
                blocks = blocks.push(hairline(theme));
                if flow::standard(app, app.active_tab) {
                    if let Some(msg) = &app.pid_shell.editor.connection_notice {
                        blocks = blocks.push(note(theme, msg.clone()));
                    }
                    if writable(app) {
                        blocks = blocks.push(button(text("断开页间连接").size(12)).on_press(send(
                            Message::SetConnectorTarget {
                                handle: connector.handle,
                                drawing: String::new(),
                            },
                        )));
                    }
                    if app.pid_shell.editor.trace_origin.is_some() {
                        blocks = blocks.push(
                            button(text("返回原图").size(12))
                                .on_press(send(Message::ReturnFromTrace)),
                        );
                    }
                }
                let draft = app
                    .pid_shell
                    .editor
                    .editing
                    .as_ref()
                    .filter(|(handle, field, _)| {
                        *handle == connector.handle && field == "connector_target"
                    })
                    .map(|(_, _, text)| text.clone())
                    .or_else(|| connector.target_drawing.clone())
                    .unwrap_or_default();
                blocks = blocks.push(super::collab_ui::connector_inspector_section(
                    theme, connector, draft,
                ));
            }
            // 拓扑: only what the topology table records.
            let mut topology = column![text("拓扑")
                .size(11)
                .font(ui(theme, font::Weight::Semibold))
                .color(ColorToken::TextMuted.ui(theme))]
            .spacing(10);
            let mut recorded = false;
            if let Some(run) = &object.run {
                topology = topology.push(key_value(theme, "所在管路", run.clone()));
                recorded = true;
            }
            if let Some((joined, total)) = object.ports {
                topology = topology.push(key_value(
                    theme,
                    "连接点",
                    format!("{joined} / {total} 已吸附"),
                ));
                recorded = true;
            }
            if recorded {
                blocks = blocks.push(hairline(theme));
                blocks = blocks.push(container(topology).width(Fill).padding(16));
            }
            let ctx_row = row![
                super::style::action_button(
                    theme,
                    "追踪工艺流路",
                    None,
                    super::style::ButtonTone::Secondary,
                    Some(send(Message::ToggleOverlay(CanvasOverlay::Flow))),
                ),
                super::style::action_button(
                    theme,
                    "另存为符号",
                    None,
                    super::style::ButtonTone::Secondary,
                    row_editable.then(|| {
                        let name = if object.tag.trim().is_empty() {
                            None
                        } else {
                            Some(object.tag.clone())
                        };
                        send(Message::SaveSelectedAsSymbol(name))
                    }),
                ),
            ]
            .spacing(8);
            blocks = blocks.push(hairline(theme));
            blocks = blocks.push(
                container(
                    column![
                        text("对象上下文操作")
                            .size(11)
                            .font(ui(theme, font::Weight::Semibold))
                            .color(ColorToken::TextMuted.ui(theme)),
                        ctx_row,
                    ]
                    .spacing(8),
                )
                .width(Fill)
                .padding(16),
            );
            scrollable(blocks)
                .id(super::view_switch::PROPERTIES)
                .height(Fill)
                .into()
        }
    };
    let panel_body: Element<'_, AppMessage> =
        match super::collab_ui::inspector_collab_section(app, selected_tag.as_deref()) {
            Some(collab_section) => column![
                container(body).width(Fill).height(Length::FillPortion(3)),
                hairline(theme),
                collab_section,
            ]
            .width(Fill)
            .height(Fill)
            .into(),
            None => body,
        };
    container(column![tab_bar, panel_body].height(Fill))
        .width(width)
        .height(Fill)
        .style(move |_| panel(theme))
        .into()
}

/// Draw the editor.
pub(crate) fn view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let drawing = PosReport::owned(
        part("drawing"),
        super::rebase::Rebase::new(app.view_classic()),
    );
    let mut center = column![];
    if let Some(banner) = super::collab_ui::readonly_banner(app) {
        center = center.push(chrome::shielded(app, banner));
    }
    center = center.push(drawing);

    let ed = &app.pid_shell.editor;
    let (left, _, bottom) = ed.insets(app.pid_shell.window().map_or(1000., |w| w.1));
    let mut body_row = row![];
    if left > 0. {
        body_row = body_row.push(PosReport::owned(
            part("palette"),
            chrome::shielded(app, palette(app)),
        ));
    }
    body_row = body_row.push(center.width(Fill).height(Fill));
    let properties = PosReport::owned(part("inspector"), chrome::shielded(app, inspector(app)));
    let top = PosReport::owned(part("toolbar"), chrome::shielded(app, top_strip(app)));
    let body = if ed.wide {
        column![
            top,
            body_row.width(Fill).height(Fill),
            container(properties).height(bottom).width(Fill)
        ]
    } else {
        column![top, body_row.push(properties).width(Fill).height(Fill)]
    };
    body.width(Fill).height(Fill).into()
}
