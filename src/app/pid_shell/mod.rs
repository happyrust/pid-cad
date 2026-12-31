//! 智能 P&ID 平台 v2.2 外壳与三工作区调度（基于 `docs/pid-platform/design/pid-studio-v2.pen`）。

pub mod asset_frames;
pub mod assets_studio;
pub mod batch_convert;
pub mod canvas;
pub mod chrome;
pub mod collab_ui;
pub mod command_palette;
pub mod export_modal;
pub(crate) mod rebase;
pub mod review;
pub mod sppid_files;
pub mod style;

#[cfg(not(target_arch = "wasm32"))]
pub mod backup;
#[cfg(target_arch = "wasm32")]
pub mod backup {
    use iced::Task;

    use super::super::{Message as AppMessage, OpenCADStudio};
    use super::ViewFn;

    pub const VIEW: Option<ViewFn> = None;

    #[derive(Default)]
    pub struct State {
        pub pending_open_in_review: bool,
    }

    #[derive(Clone, Debug)]
    pub enum Message {}

    pub fn update(_app: &mut OpenCADStudio, message: Message) -> Task<AppMessage> {
        match message {}
    }

    pub fn clean_path_input(raw: &str) -> &str {
        raw.trim()
    }
}
mod appearance;
#[cfg(not(target_arch = "wasm32"))]
pub mod backup_export_ui;
pub mod bom;
pub mod color_rules;
pub mod drawings;
pub mod editor;
pub(crate) mod local_settings;
pub mod mapping;
pub mod masterdata;
pub mod palette;
pub mod permissions;
pub mod project_index;
pub mod properties;
pub mod symbol_editor;
pub mod symbols;
pub mod tag_rules;
pub mod typelib;
pub mod validation;
mod view_switch;
pub mod workbench;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod pid_backup_export_ui;
#[cfg(test)]
mod pid_backup_in_shell;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod pid_backup_screen;
#[cfg(test)]
mod pid_editor_screen;
#[cfg(test)]
mod pid_editor_screen_canvas;
#[cfg(test)]
mod pid_fonts_loading;
#[cfg(test)]
mod pid_shell_chrome;
#[cfg(test)]
mod pid_shell_startup;
#[cfg(test)]
mod pid_v2_phase1_tests;

use iced::widget::stack;
use iced::{Element, Fill, Task};

use super::{Message as AppMessage, OpenCADStudio};
use crate::ui::style::pid_fonts;
use crate::ui::style::pid_tokens::PidTheme;

/// 启动默认落点：阶段一工作区「批量转换」（`S01`）。
pub const STARTUP_SCREEN: PidScreen = PidScreen::BatchConvert;

pub(crate) type ViewFn = for<'a> fn(&'a OpenCADStudio) -> Element<'a, AppMessage>;

/// v2.2 顶栏三工作区。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PidWorkspace {
    /// 智能转换（阶段一）。
    Convert,
    /// 绘图编辑（阶段二）。
    Edit,
    /// 标准与模板（共享资产工坊）。
    Assets,
}

impl PidWorkspace {
    pub const ALL: [PidWorkspace; 3] = [
        PidWorkspace::Convert,
        PidWorkspace::Edit,
        PidWorkspace::Assets,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            PidWorkspace::Convert => "智能转换",
            PidWorkspace::Edit => "绘图编辑",
            PidWorkspace::Assets => "标准与模板",
        }
    }
}

/// 兼容旧接口别名。
pub type NavGroup = PidWorkspace;

/// v2.2 设计的 10 个工作区界面（智能转换 3 项 + 绘图编辑 4 项 + 标准与模板 3 项）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PidScreen {
    /// S01/S01a/S01b/S02 批量转换.
    BatchConvert,
    /// S11 · 图例映射。
    LegendMapping,
    /// S03/S04 图纸核对.
    Review,
    /// S06/S07/S08 SPPID 文件.
    SppidFiles,
    /// E01/E01c P&ID 编辑器.
    Editor,
    /// E03 批量属性.
    Properties,
    /// E04 工程校审.
    Validation,
    /// E05 清册与移交.
    Deliverables,
    /// A01/A02 元件库与建库.
    AssetSymbols,
    /// A03 图框与标题栏.
    AssetFrames,
    /// A04 工程规则中心.
    AssetRules,
}

impl PidScreen {
    pub const ALL: [PidScreen; 11] = [
        PidScreen::BatchConvert,
        PidScreen::LegendMapping,
        PidScreen::Review,
        PidScreen::SppidFiles,
        PidScreen::Editor,
        PidScreen::Properties,
        PidScreen::Validation,
        PidScreen::Deliverables,
        PidScreen::AssetSymbols,
        PidScreen::AssetFrames,
        PidScreen::AssetRules,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            PidScreen::BatchConvert => "batch-convert",
            PidScreen::LegendMapping => "legend-mapping",
            PidScreen::Review => "review",
            PidScreen::SppidFiles => "sppid-files",
            PidScreen::Editor => "editor",
            PidScreen::Properties => "properties",
            PidScreen::Validation => "validation",
            PidScreen::Deliverables => "deliverables",
            PidScreen::AssetSymbols => "asset-symbols",
            PidScreen::AssetFrames => "asset-frames",
            PidScreen::AssetRules => "asset-rules",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            PidScreen::BatchConvert => "批量转换",
            PidScreen::LegendMapping => "图例映射",
            PidScreen::Review => "图纸核对",
            PidScreen::SppidFiles => "SPPID 文件",
            PidScreen::Editor => "P&ID 编辑器",
            PidScreen::Properties => "批量属性",
            PidScreen::Validation => "工程校审",
            PidScreen::Deliverables => "清册与移交",
            PidScreen::AssetSymbols => "元件库与建库",
            PidScreen::AssetFrames => "图框与标题栏",
            PidScreen::AssetRules => "工程规则",
        }
    }

    pub const fn workspace(self) -> PidWorkspace {
        match self {
            PidScreen::BatchConvert
            | PidScreen::LegendMapping
            | PidScreen::Review
            | PidScreen::SppidFiles => PidWorkspace::Convert,
            PidScreen::Editor
            | PidScreen::Properties
            | PidScreen::Validation
            | PidScreen::Deliverables => PidWorkspace::Edit,
            PidScreen::AssetSymbols | PidScreen::AssetFrames | PidScreen::AssetRules => {
                PidWorkspace::Assets
            }
        }
    }

    pub const fn group(self) -> NavGroup {
        self.workspace()
    }

    pub fn from_id(id: &str) -> Option<PidScreen> {
        if id.eq_ignore_ascii_case("backup") {
            return Some(PidScreen::SppidFiles);
        }
        PidScreen::ALL
            .into_iter()
            .find(|screen| screen.id().eq_ignore_ascii_case(id))
    }

    pub(crate) fn view_fn(self) -> Option<ViewFn> {
        match self {
            PidScreen::BatchConvert => Some(batch_convert::view),
            PidScreen::LegendMapping => Some(mapping::view),
            PidScreen::Review => Some(review::view),
            PidScreen::SppidFiles => Some(sppid_files::view),
            PidScreen::Editor => editor::VIEW,
            PidScreen::AssetSymbols => Some(assets_studio::view),
            PidScreen::Properties => properties::VIEW,
            PidScreen::Validation => validation::VIEW,
            PidScreen::Deliverables => bom::VIEW,
            PidScreen::AssetFrames => asset_frames::VIEW,
            PidScreen::AssetRules => tag_rules::VIEW,
        }
    }

    pub fn is_implemented(self) -> bool {
        self.view_fn().is_some()
    }

    /// 进入该界面时若尚无图纸，是否需要自动新建一张空白图。
    pub const fn needs_drawing(self) -> bool {
        matches!(self, PidScreen::Editor)
    }
}

pub fn nav() -> impl Iterator<Item = PidScreen> {
    PidScreen::ALL
        .into_iter()
        .filter(|screen| screen.is_implemented())
}

#[derive(Default, Clone)]
pub(super) struct DrawingFilters {
    symbol_query: String,
    symbol_category: Option<String>,
    review_facet: review::ReviewFacet,
    outline_group: sppid_files::OutlineGroup,
    outline_query: String,
}

#[derive(Default)]
pub struct PidShell {
    /// Retiring a drawing also invalidates callbacks already queued by its widgets.
    input_generation: u64,
    current: Option<PidScreen>,
    pub theme: PidTheme,
    appearance: appearance::Appearance,
    window: Option<(f32, f32)>,
    pub last_convert_screen: Option<PidScreen>,
    pub last_edit_screen: Option<PidScreen>,
    pub last_assets_screen: Option<PidScreen>,
    /// 手动收起/展开左侧导航状态（默认 `None` 展开；仅在用户手动收起时为 `Some(false)`，切屏不重置）。
    pub nav_expanded_override: Option<bool>,
    pub asset_frames: asset_frames::State,
    pub assets_studio: assets_studio::State,
    pub batch_convert: batch_convert::State,
    pub mapping: mapping::State,
    pub review: review::State,
    pub sppid_files: sppid_files::State,
    pub export_modal: export_modal::State,
    pub command_palette: command_palette::State,
    pub editor: editor::State,
    pub backup: backup::State,
    pub workbench: workbench::State,
    pub drawings: drawings::State,
    pub palette: palette::State,
    pub properties: properties::State,
    pub project_index: project_index::State,
    pub typelib: typelib::State,
    pub symbols: symbols::State,
    pub symbol_editor: symbol_editor::State,
    pub tag_rules: tag_rules::State,
    pub color_rules: color_rules::State,
    pub masterdata: masterdata::State,
    pub validation: validation::State,
    pub bom: bom::State,
    pub permissions: permissions::State,
}

impl PidShell {
    fn retire_drawing_input(&mut self) {
        // The next draw registers the font action only if the new tab or page shows it.
        crate::ui::wrap_bar::forget_bounds("PID_CHROME:status:fonts");
        self.input_generation = self.input_generation.wrapping_add(1);
        self.editor.drop_drawing_draft();
        self.review.drop_drawing_draft();
        self.mapping.retire();
    }

    pub fn current(&self) -> Option<PidScreen> {
        self.current
    }

    pub fn use_rail(&self, _screen: PidScreen) -> bool {
        matches!(self.nav_expanded_override, Some(false))
    }

    pub fn nav_width_for(&self, screen: PidScreen) -> f32 {
        if self.use_rail(screen) {
            chrome::NAV_RAIL_WIDTH
        } else {
            chrome::NAV_WIDTH
        }
    }

    pub fn show(&mut self, screen: PidScreen) -> bool {
        if !screen.is_implemented() {
            return false;
        }
        pid_fonts::ensure_loaded();
        if self.current != Some(screen) {
            self.retire_drawing_input();
        }
        self.current = Some(screen);
        match screen.workspace() {
            PidWorkspace::Convert => self.last_convert_screen = Some(screen),
            PidWorkspace::Edit => self.last_edit_screen = Some(screen),
            PidWorkspace::Assets => self.last_assets_screen = Some(screen),
        }
        true
    }

    pub fn editor_frame(&mut self, window: (f32, f32)) -> (f32, f32) {
        self.window = Some(window);
        let Some(screen) = self.current else {
            return window;
        };
        let nav_w = self.nav_width_for(screen);
        match screen {
            PidScreen::Editor => {
                let (left, right, bottom) = self.editor.insets(window.1);
                (
                    (window.0 - nav_w - left - right).max(1.0),
                    (window.1
                        - chrome::TITLE_BAR_HEIGHT
                        - chrome::STATUS_BAR_HEIGHT
                        - editor::TOOLBAR_HEIGHT
                        - editor::TABS_HEIGHT
                        - bottom)
                        .max(1.0),
                )
            }
            PidScreen::Review => self.review.canvas_size(
                window.0 - nav_w,
                window.1 - chrome::TITLE_BAR_HEIGHT - chrome::STATUS_BAR_HEIGHT,
            ),
            PidScreen::SppidFiles
                if self.sppid_files.mode == sppid_files::SppidMode::SingleOrPair =>
            {
                (
                    (window.0
                        - nav_w
                        - sppid_files::OUTLINE_WIDTH
                        - sppid_files::READONLY_INSPECTOR_WIDTH)
                        .max(1.0),
                    (window.1
                        - chrome::TITLE_BAR_HEIGHT
                        - chrome::STATUS_BAR_HEIGHT
                        - sppid_files::SOURCE_BAR_HEIGHT)
                        .max(1.0),
                )
            }
            _ => (
                (window.0 - nav_w).max(1.0),
                (window.1 - chrome::TITLE_BAR_HEIGHT - chrome::STATUS_BAR_HEIGHT).max(1.0),
            ),
        }
    }

    pub fn window(&self) -> Option<(f32, f32)> {
        self.window
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    DrawingInput {
        tab: u64,
        generation: u64,
        screen: PidScreen,
        action: Box<Message>,
    },
    Show(PidScreen),
    SwitchWorkspace(PidWorkspace),
    ToggleNavRail,
    ToggleTheme,
    SetPageView(PidScreen, bool),
    AssetFrames(asset_frames::Message),
    AssetsStudio(assets_studio::Message),
    BatchConvert(batch_convert::Message),
    Mapping(mapping::Message),
    Review(review::Message),
    SppidFiles(sppid_files::Message),
    ExportModal(export_modal::Message),
    CommandPalette(command_palette::Message),
    OpenExport(export_modal::ExportScope),
    Editor(editor::Message),
    Backup(backup::Message),
    Workbench(workbench::Message),
    Drawings(drawings::Message),
    Palette(palette::Message),
    Properties(properties::Message),
    ProjectScope(project_index::Scope),
    TypeLib(typelib::Message),
    Symbols(symbols::Message),
    SymbolEditor(symbol_editor::Message),
    TagRules(tag_rules::Message),
    ColorRules(color_rules::Message),
    MasterData(masterdata::Message),
    Validation(validation::Message),
    Bom(bom::Message),
    Permissions(permissions::Message),
}

pub const BOUNDS_PREFIX: &str = "PID_SHELL:";

pub fn bounds_id(screen: PidScreen) -> String {
    format!("{BOUNDS_PREFIX}{}", screen.id())
}

pub(in crate::app) fn view(app: &OpenCADStudio) -> Option<Element<'_, AppMessage>> {
    let screen = app.pid_shell.current()?;
    let draw = screen.view_fn()?;
    let tab_id = app.tabs.get(app.active_tab).map(|tab| tab.id);
    let generation = app.pid_shell.input_generation;
    let drawing = draw(app).map(move |msg| {
        let Some(tab) = tab_id else { return msg };
        let AppMessage::PidShell(action) = msg else {
            return msg;
        };
        if matches!(
            &action,
            Message::Editor(
                editor::Message::FieldInput { .. }
                    | editor::Message::FieldSubmit
                    | editor::Message::SelectOutlineHandle(_)
                    | editor::Message::SetConnectorTarget { .. }
                    | editor::Message::SymbolQueryChanged(_)
                    | editor::Message::SelectSymbolCategory(_)
            ) | Message::Mapping(_)
                | Message::SetPageView(..)
                | Message::Review(
                    review::Message::FieldInput { .. }
                        | review::Message::SelectQueueItem(_)
                        | review::Message::SetFacet(_)
                        | review::Message::ChangeSelectedClass(_)
                        | review::Message::AcceptSelected
                        | review::Message::RejectSelected
                        | review::Message::FieldSubmit
                        | review::Message::TitleBlockInput { .. }
                        | review::Message::TitleBlockSubmit
                )
                | Message::SppidFiles(
                    sppid_files::Message::PickXmlOverride
                        | sppid_files::Message::SetOutlineGroup(_)
                        | sppid_files::Message::OutlineQueryChanged(_)
                        | sppid_files::Message::SelectOutlineItem(_)
                )
        ) {
            return AppMessage::PidShell(Message::DrawingInput {
                tab,
                generation,
                screen,
                action: Box::new(action),
            });
        }
        AppMessage::PidShell(action)
    });
    let content = crate::ui::wrap_bar::PosReport::owned(bounds_id(screen), drawing);
    let mut layers: Vec<Element<'_, AppMessage>> = vec![chrome::frame(app, screen, content.into())];
    if let Some(modal) = export_modal::view(app) {
        layers.push(modal);
    }
    if let Some(props_modal) = batch_convert::props_preview_modal(app) {
        layers.push(props_modal);
    }
    if let Some(tpl_modal) = editor::template_modal_view(app) {
        layers.push(tpl_modal);
    }
    if let Some(palette) = command_palette::view(app) {
        layers.push(palette);
    }
    if layers.len() == 1 {
        Some(layers.pop().expect("shell base"))
    } else {
        Some(stack(layers).width(Fill).height(Fill).into())
    }
}

impl OpenCADStudio {
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn open_first_screen(
        &mut self,
        cfg: &crate::cli::GuiConfig,
    ) -> Task<AppMessage> {
        if cfg.classic {
            if cfg.new || !cfg.script_lines.is_empty() {
                return Task::done(AppMessage::TabNew);
            }
            if !cfg.files.is_empty() {
                return Task::batch(
                    cfg.files
                        .iter()
                        .cloned()
                        .map(|path| Task::done(AppMessage::OpenExternal(path))),
                );
            }
            return Task::none();
        }

        let target = if !cfg.files.is_empty() {
            PidScreen::Editor
        } else if cfg.new || !cfg.script_lines.is_empty() {
            PidScreen::Editor
        } else {
            STARTUP_SCREEN
        };

        self.restore_pid_appearance();
        let on = self.pid_shell.show(target);
        if on {
            self.command_line_hidden = true;
            self.use_pid_canvas();
        }
        if !cfg.files.is_empty() {
            return Task::batch(
                cfg.files
                    .iter()
                    .cloned()
                    .map(|path| Task::done(AppMessage::OpenExternal(path))),
            );
        }
        if on && (target.needs_drawing() || cfg.new || !cfg.script_lines.is_empty()) {
            return self.update(AppMessage::TabNew);
        }
        Task::none()
    }

    pub(super) fn pid_active_drawing_changed(&mut self) {
        let sh = &mut self.pid_shell;
        sh.retire_drawing_input();
        let tab = self.tabs.get(self.active_tab).filter(|t| !t.is_start);
        let filters = tab.map(|t| t.pid_filters.clone()).unwrap_or_default();
        sh.review.facet = filters.review_facet;
        sh.editor.symbol_query = filters.symbol_query;
        sh.editor.symbol_category = filters.symbol_category;
        let browser = &mut sh.sppid_files;
        browser.single.outline_group = filters.outline_group;
        browser.single.outline_query = filters.outline_query;
        if browser.mode == sppid_files::SppidMode::SingleOrPair {
            self.sync_sppid_drawing();
        }
        review::sync_original(self);
    }

    pub(in crate::app) fn on_pid_shell(&mut self, message: Message) -> Task<AppMessage> {
        match message {
            Message::DrawingInput {
                tab,
                generation,
                screen,
                action,
            } => {
                if self
                    .tabs
                    .get(self.active_tab)
                    .filter(|t| !t.is_start || matches!(action.as_ref(), Message::Mapping(_)))
                    .map(|t| t.id)
                    != Some(tab)
                    || self.pid_shell.input_generation != generation
                    || self.pid_shell.current() != Some(screen)
                {
                    return Task::none();
                }
                self.on_pid_shell(*action)
            }
            Message::Show(screen) => {
                if self.show_pid_screen(screen) {
                    if screen == PidScreen::Editor
                        && self.tabs.get(self.active_tab).is_some_and(|t| t.is_start)
                    {
                        return self.update(AppMessage::TabNew);
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    if screen == PidScreen::SppidFiles
                        && matches!(
                            self.pid_backup_browser.load,
                            crate::ui::window::pid_backup_browser::LoadState::Ready(_)
                        )
                    {
                        return backup::ensure_selected_drawing_items_loaded(self);
                    }
                }
                Task::none()
            }
            Message::SwitchWorkspace(ws) => {
                let target = match ws {
                    PidWorkspace::Convert => self
                        .pid_shell
                        .last_convert_screen
                        .unwrap_or(PidScreen::BatchConvert),
                    PidWorkspace::Edit => self
                        .pid_shell
                        .last_edit_screen
                        .unwrap_or(PidScreen::Editor),
                    PidWorkspace::Assets => self
                        .pid_shell
                        .last_assets_screen
                        .unwrap_or(PidScreen::AssetSymbols),
                };
                self.on_pid_shell(Message::Show(target))
            }
            Message::SetPageView(screen, second) => view_switch::change(self, screen, second),
            Message::ToggleNavRail => {
                if let Some(screen) = self.pid_shell.current() {
                    let currently_rail = self.pid_shell.use_rail(screen);
                    self.pid_shell.nav_expanded_override = Some(currently_rail);
                    crate::ui::wrap_bar::forget_bounds(BOUNDS_PREFIX);
                    if let Some((width, height)) = self.pid_shell.window() {
                        return self.update(AppMessage::WindowResized(width, height));
                    }
                }
                Task::none()
            }
            Message::AssetFrames(m) => asset_frames::update(self, m),
            Message::AssetsStudio(m) => assets_studio::update(self, m),
            Message::ToggleTheme => {
                let next = match self.pid_shell.theme {
                    PidTheme::Light => PidTheme::Dark,
                    PidTheme::Dark => PidTheme::Light,
                };
                self.apply_pid_appearance(next);
                #[cfg(not(target_arch = "wasm32"))]
                self.pid_shell.appearance.remember(next);
                mapping::refresh_canvas_colours(self);
                self.pid_shell
                    .review
                    .refresh_original_colour(canvas::colour(next));
                Task::none()
            }
            Message::BatchConvert(m) => batch_convert::update(self, m),
            Message::Mapping(m) => mapping::update(self, m),
            Message::Review(m) => review::update(self, m),
            Message::SppidFiles(m) => sppid_files::update(self, m),
            Message::ExportModal(m) => export_modal::update(self, m),
            Message::CommandPalette(m) => command_palette::update(self, m),
            Message::OpenExport(scope) => export_modal::open_for(self, scope),
            Message::Editor(m) => editor::update(self, m),
            Message::Backup(m) => backup::update(self, m),
            Message::Workbench(m) => workbench::update(self, m),
            Message::Drawings(m) => drawings::update(self, m),
            Message::Palette(m) => palette::update(self, m),
            Message::Properties(m) => properties::update(self, m),
            Message::ProjectScope(scope) => { project_index::set_scope(self, scope); Task::none() },
            Message::TypeLib(m) => typelib::update(self, m),
            Message::Symbols(m) => symbols::update(self, m),
            Message::SymbolEditor(m) => symbol_editor::update(self, m),
            Message::TagRules(m) => tag_rules::update(self, m),
            Message::ColorRules(m) => color_rules::update(self, m),
            Message::MasterData(m) => masterdata::update(self, m),
            Message::Validation(m) => validation::update(self, m),
            Message::Bom(m) => bom::update(self, m),
            Message::Permissions(m) => permissions::update(self, m),
        }
    }

    fn apply_pid_appearance(&mut self, theme: PidTheme) {
        self.pid_shell.theme = theme;
        self.active_theme = match theme {
            PidTheme::Light => iced::Theme::Light,
            PidTheme::Dark => iced::Theme::Dark,
        };
    }

    fn restore_pid_appearance(&mut self) {
        if let Some(theme) = self.pid_shell.appearance.preferred() {
            self.apply_pid_appearance(theme);
        }
    }

    pub(in crate::app) fn show_pid_screen(&mut self, screen: PidScreen) -> bool {
        let entering = self.pid_shell.current().is_none();
        if !self.pid_shell.show(screen) {
            self.command_line.push_error(&format!(
                "界面「{}」（{}）属于阶段二功能，当前第一阶段版本暂未启用。",
                screen.title(),
                screen.id()
            ));
            return false;
        }
        if entering {
            self.restore_pid_appearance();
            self.command_line_hidden = true;
        }
        crate::ui::wrap_bar::forget_bounds(BOUNDS_PREFIX);
        self.use_pid_canvas();
        if screen == PidScreen::Editor && self.tabs.get(self.active_tab).is_some_and(|t| t.is_start)
        {
            let _ = self.update(AppMessage::TabNew);
        }
        if screen == PidScreen::LegendMapping {
            mapping::entered(self);
        }
        if screen == PidScreen::Review {
            mapping::on_review(self);
            review::sync_original(self);
        }
        if screen == PidScreen::Validation {
            validation::run_check_now(self);
        }
        if let Some((width, height)) = self.pid_shell.window() {
            let _ = self.update(AppMessage::WindowResized(width, height));
        }
        true
    }

    pub(in crate::app) fn dispatch_pidscreen(
        &mut self,
        cmd: &str,
        _i: usize,
    ) -> Option<Task<AppMessage>> {
        let mut words = cmd.split_whitespace();
        if !words.next()?.eq_ignore_ascii_case("PIDSCREEN") {
            return None;
        }
        let showable = nav().map(PidScreen::id).collect::<Vec<_>>().join("、");
        match (words.next(), words.next()) {
            (None, _) => {
                let showing = match self.pid_shell.current() {
                    Some(screen) => format!("当前界面 {}（{}）", screen.title(), screen.id()),
                    None => "当前是通用界面，没有进入 P&ID 模块".to_owned(),
                };
                self.command_line
                    .push_info(&format!("PIDSCREEN: {showing}。可切换到：{showable}。"));
            }
            (Some(id), None) => match PidScreen::from_id(id) {
                Some(screen) => {
                    if self.show_pid_screen(screen) {
                        self.command_line.push_info(&format!(
                            "PIDSCREEN: 当前界面 {}（{}）。",
                            screen.title(),
                            screen.id()
                        ));
                        #[cfg(not(target_arch = "wasm32"))]
                        if screen == PidScreen::SppidFiles
                            && matches!(
                                self.pid_backup_browser.load,
                                crate::ui::window::pid_backup_browser::LoadState::Ready(_)
                            )
                        {
                            return Some(backup::ensure_selected_drawing_items_loaded(self));
                        }
                    }
                }
                None => self.command_line.push_error(&format!(
                    "PIDSCREEN: 没有叫 \"{id}\" 的界面。可切换到：{showable}。"
                )),
            },
            (Some(id), Some(layout)) if words.next().is_none() => {
                // A layout change belongs to the open page. Do not re-enter the page:
                // doing so can reapply a batch review or retire pending drawing input.
                let choice = match (id, layout) {
                    ("editor", "standard") => Some((PidScreen::Editor, false)),
                    ("editor", "wide") => Some((PidScreen::Editor, true)),
                    ("review", "list") => Some((PidScreen::Review, false)),
                    ("review", "compare") => Some((PidScreen::Review, true)),
                    _ => None,
                };
                if let Some((screen, second)) = choice {
                    if self.pid_shell.current() == Some(screen) {
                        return Some(self.on_pid_shell(Message::SetPageView(screen, second)));
                    }
                }
                self.command_line
                    .push_error("PIDSCREEN: 只接受一个界面名，当前绘图或核对页可附加对应视图名。");
            }
            (Some(_), Some(_)) => self
                .command_line
                .push_error("PIDSCREEN: 只接受一个界面名，例如 PIDSCREEN editor。"),
        }
        Some(Task::none())
    }
}
