//! 入口三：SPPID 文件（S06 统一导入空态 · S07 单图/成对浏览态 · S08 备份包浏览态）。

use crate::app::pid_shell::appearance::InterfaceColor;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use iced::widget::{button, column, container, row, scrollable, stack, text, text_input, Space};
use iced::{alignment, font, Element, Fill, Length, Task};

use super::style::{
    action_button, badge, bare_button, card_style, icon_tinted, input_style, mono_font,
    panel_style, surface_style, ui_font, ButtonTone,
};
use super::{backup, Message as ShellMessage, PidScreen};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::io::pid_identity;
use crate::pid::persist::PidAuthor;
use crate::ui::style::pid_tokens::{ColorToken, NumberToken};
use crate::ui::wrap_bar::PosReport;

pub const SOURCE_BAR_HEIGHT: f32 = 44.0;
pub const OUTLINE_WIDTH: f32 = 240.0;
pub const READONLY_INSPECTOR_WIDTH: f32 = 292.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineGroup {
    All,
    Equipment,
    Piping,
    Valve,
    Instrument,
}

#[derive(Clone, Debug)]
pub struct OutlineItem {
    pub handle: document::Handle,
    pub tag: String,
    pub kind_label: String,
    pub group: OutlineGroup,
    pub sppid_class: String,
    pub symbol_name: String,
    pub tag_source: String,
    pub item_uid: String,
    pub xml_props: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct RecentSppidEntry {
    pub path: PathBuf,
    pub title: String,
    pub mode_badge: String,
    pub is_backup: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SppidMode {
    #[default]
    Empty,
    SingleOrPair,
    BackupPackage,
}

#[derive(Debug, Default)]
pub struct SingleBrowseState {
    pub pid_path: Option<PathBuf>,
    pub xml_path: Option<PathBuf>,
    pub open_files: Vec<PathBuf>,
    pub outline_group: OutlineGroup,
    pub outline_query: String,
}

impl Default for OutlineGroup {
    fn default() -> Self {
        Self::All
    }
}

#[derive(Debug, Default)]
pub struct State {
    pub mode: SppidMode,
    pub single: SingleBrowseState,
    pub recent: Vec<RecentSppidEntry>,
    pub path_input: String,
    pub error: Option<String>,
    /// 打开 `.pid` 文件待 `FileOpened` 完成后落到 `SingleOrPair` 或升格进 `Review`。
    pub pending_open_pid: Option<u64>,
    pub pending_promote_to_review: bool,
}

#[derive(Debug, Clone)]
pub enum Message {
    PickPidFile,
    PickFolder,
    PickZip,
    PickXmlOverride,
    #[cfg(not(target_arch = "wasm32"))]
    PickedPidFiles(Vec<PathBuf>),
    #[cfg(not(target_arch = "wasm32"))]
    PickedFolder(Option<PathBuf>),
    #[cfg(not(target_arch = "wasm32"))]
    PickedZip(Option<PathBuf>),
    #[cfg(not(target_arch = "wasm32"))]
    PickedXml(Option<PathBuf>),
    PathInputChanged(String),
    OpenTypedPath,
    BackToEmpty,
    SetOutlineGroup(OutlineGroup),
    OutlineQueryChanged(String),
    SelectOutlineItem(document::Handle),
    FitCanvas,
    ExportPdf,
    GoToEdit,
    PromoteToReview,
    OpenRecent(usize),
    SwitchOpenFile(usize),
}

fn send(msg: Message) -> AppMessage {
    AppMessage::PidShell(ShellMessage::SppidFiles(msg))
}

pub(crate) fn is_single_canvas_active(app: &OpenCADStudio) -> bool {
    app.pid_shell.sppid_files.mode == SppidMode::SingleOrPair
        && app
            .tabs
            .get(app.active_tab)
            .is_some_and(|t| !t.is_start)
}

fn detect_paired_xml(pid_path: &Path) -> Option<PathBuf> {
    let parent = pid_path.parent()?;
    let stem = pid_path.file_stem()?.to_str()?;
    let candidate = parent.join(format!("{stem}_Data.xml"));
    candidate.is_file().then_some(candidate)
}

pub(crate) fn record_recent(
    state: &mut State,
    path: PathBuf,
    title: String,
    mode_badge: String,
    is_backup: bool,
) {
    state.recent.retain(|r| r.path != path);
    state.recent.insert(
        0,
        RecentSppidEntry {
            path,
            title,
            mode_badge,
            is_backup,
        },
    );
    state.recent.truncate(8);
}

pub(crate) fn open_dropped_or_path(app: &mut OpenCADStudio, path: PathBuf) -> Task<AppMessage> {
    app.pid_shell.sppid_files.error = None;
    if path.is_dir() {
        return open_folder_sniff(app, path);
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "zip" {
        return open_backup_source(app, path);
    }
    if ext == "pid" {
        return open_pid_file(app, path);
    }
    app.pid_shell.sppid_files.error = Some(format!(
        "不支持的文件：{}（请选择 .pid、备份目录或 .zip 备份包）",
        path.display()
    ));
    Task::none()
}

fn open_folder_sniff(app: &mut OpenCADStudio, dir: PathBuf) -> Task<AppMessage> {
    let has_manifest = dir.join("Manifest.txt").is_file();
    let has_pids = std::fs::read_dir(&dir)
        .ok()
        .map(|rd| {
            rd.flatten()
                .filter(|e| {
                    e.path()
                        .extension()
                        .and_then(|x| x.to_str())
                        .is_some_and(|x| x.eq_ignore_ascii_case("pid"))
                })
                .count()
        })
        .unwrap_or(0);
    if has_manifest || has_pids > 0 {
        return open_backup_source(app, dir);
    }
    app.pid_shell.sppid_files.error = Some(format!(
        "目录 {} 下既无 Manifest.txt 也无 .pid 图纸",
        dir.display()
    ));
    Task::none()
}

fn open_backup_source(app: &mut OpenCADStudio, path: PathBuf) -> Task<AppMessage> {
    let title = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("SPPID 备份包")
        .to_owned();
    record_recent(
        &mut app.pid_shell.sppid_files,
        path.clone(),
        title,
        "完整备份包 / 散放目录".to_owned(),
        true,
    );
    app.pid_shell.sppid_files.mode = SppidMode::BackupPackage;
    let task = app.load_pid_backup(path, None);
    if let Some((w, h)) = app.pid_shell.window() {
        let _ = app.update(AppMessage::WindowResized(w, h));
    }
    task
}

fn open_pid_file(app: &mut OpenCADStudio, path: PathBuf) -> Task<AppMessage> {
    let xml = detect_paired_xml(&path);
    let title = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("SPPID 图纸")
        .to_owned();
    let mode_badge = if xml.is_some() {
        "发现同名 XML，关联待核验".to_owned()
    } else {
        "纯裸 .pid（放置边界推算）".to_owned()
    };
    record_recent(
        &mut app.pid_shell.sppid_files,
        path.clone(),
        title,
        mode_badge,
        false,
    );
    let files = &mut app.pid_shell.sppid_files.single.open_files;
    if !files.contains(&path) {
        files.push(path.clone());
    }
    if let Some(idx) = app.tab_showing(&path) {
        let task = app.update(AppMessage::TabSwitch(idx));
        if app.active_tab == idx {
            app.sync_sppid_drawing();
            if let Some((w, h)) = app.pid_shell.window() {
                return Task::batch([task, app.update(AppMessage::WindowResized(w, h))]);
            }
        }
        return task;
    }
    if !path.is_file() {
        app.pid_shell.sppid_files.error = Some("图纸不存在，请重新选择文件。".into());
        return Task::none();
    }
    // Keep the last successful drawing visible until FileOpened accepts this request.
    let task = app.update(AppMessage::OpenRecent(path.clone()));
    app.pid_shell.sppid_files.pending_open_pid = app
        .opening
        .as_ref()
        .filter(|opening| opening.source_path.as_ref() == Some(&path))
        .map(|opening| opening.id);
    task
}

impl OpenCADStudio {
    pub(in crate::app) fn sync_sppid_drawing(&mut self) {
        let browser = &mut self.pid_shell.sppid_files;
        let tab = self.tabs.get(self.active_tab).filter(|t| !t.is_start);
        let path = tab
            .and_then(|t| t.current_path.as_ref())
            .filter(|p| browser.single.open_files.contains(p));
        browser.single.pid_path = path.cloned();
        browser.single.xml_path = path.and_then(|p| {
            tab.and_then(|t| t.pid_xml_override.clone())
                .or_else(|| detect_paired_xml(p))
        });
        browser.mode = if path.is_some() {
            SppidMode::SingleOrPair
        } else {
            SppidMode::Empty
        };
    }
}

pub(crate) fn update(app: &mut OpenCADStudio, message: Message) -> Task<AppMessage> {
    match message {
        Message::PickPidFile => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .add_filter("SmartPlant P&ID 图纸 (.pid)", &["pid"])
                            .pick_files()
                            .await
                            .map(|l| l.into_iter().map(|h| h.path().to_path_buf()).collect())
                            .unwrap_or_default()
                    },
                    |files| send(Message::PickedPidFiles(files)),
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
                    |p| send(Message::PickedFolder(p)),
                );
            }
            #[cfg(target_arch = "wasm32")]
            Task::none()
        }
        Message::PickZip => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .add_filter("SPPID 备份包 (.zip)", &["zip"])
                            .pick_file()
                            .await
                            .map(|h| h.path().to_path_buf())
                    },
                    |p| send(Message::PickedZip(p)),
                );
            }
            #[cfg(target_arch = "wasm32")]
            Task::none()
        }
        Message::PickXmlOverride => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let Some(tab) = app.tabs.get(app.active_tab).filter(|t| !t.is_start) else {
                    return Task::none();
                };
                let tab = tab.id;
                let generation = app.pid_shell.input_generation;
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .add_filter("SPPID publish XML (_Data.xml)", &["xml"])
                            .pick_file()
                            .await
                            .map(|h| h.path().to_path_buf())
                    },
                    move |p| {
                        AppMessage::PidShell(ShellMessage::DrawingInput {
                            tab,
                            generation,
                            screen: PidScreen::SppidFiles,
                            action: Box::new(ShellMessage::SppidFiles(Message::PickedXml(p))),
                        })
                    },
                );
            }
            #[cfg(target_arch = "wasm32")]
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Message::PickedPidFiles(files) => {
            if files.is_empty() {
                return Task::none();
            }
            for f in &files {
                if !app.pid_shell.sppid_files.single.open_files.contains(f) {
                    app.pid_shell.sppid_files.single.open_files.push(f.clone());
                }
            }
            open_pid_file(app, files[0].clone())
        }
        #[cfg(not(target_arch = "wasm32"))]
        Message::PickedFolder(Some(dir)) => open_folder_sniff(app, dir),
        #[cfg(not(target_arch = "wasm32"))]
        Message::PickedFolder(None) => Task::none(),
        #[cfg(not(target_arch = "wasm32"))]
        Message::PickedZip(Some(zip)) => open_backup_source(app, zip),
        #[cfg(not(target_arch = "wasm32"))]
        Message::PickedZip(None) => Task::none(),
        #[cfg(not(target_arch = "wasm32"))]
        Message::PickedXml(Some(xml)) => {
            if is_single_canvas_active(app) {
                let tab = &mut app.tabs[app.active_tab];
                if tab.current_path.is_some()
                    && tab.current_path == app.pid_shell.sppid_files.single.pid_path
                {
                    tab.pid_xml_override = Some(xml.clone());
                    app.pid_shell.sppid_files.single.xml_path = Some(xml);
                }
            }
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Message::PickedXml(None) => Task::none(),
        Message::PathInputChanged(v) => {
            app.pid_shell.sppid_files.path_input = v;
            Task::none()
        }
        Message::OpenTypedPath => {
            let raw = backup::clean_path_input(&app.pid_shell.sppid_files.path_input).to_owned();
            if raw.is_empty() {
                return Task::none();
            }
            open_dropped_or_path(app, PathBuf::from(raw))
        }
        Message::BackToEmpty => {
            app.pid_shell.retire_drawing_input();
            app.pid_shell.sppid_files.single.pid_path = None;
            app.pid_shell.sppid_files.single.xml_path = None;
            app.pid_shell.sppid_files.mode = SppidMode::Empty;
            app.pid_shell.sppid_files.error = None;
            if let Some((w, h)) = app.pid_shell.window() {
                return app.update(AppMessage::WindowResized(w, h));
            }
            Task::none()
        }
        Message::SetOutlineGroup(g) => {
            if let Some(tab) = app.tabs.get_mut(app.active_tab).filter(|t| !t.is_start) {
                tab.pid_filters.outline_group = g;
            }
            app.pid_shell.sppid_files.single.outline_group = g;
            Task::none()
        }
        Message::OutlineQueryChanged(q) => {
            if let Some(tab) = app.tabs.get_mut(app.active_tab).filter(|t| !t.is_start) {
                tab.pid_filters.outline_query = q.clone();
            }
            app.pid_shell.sppid_files.single.outline_query = q;
            Task::none()
        }
        Message::SelectOutlineItem(h) => {
            let i = app.active_tab;
            if i < app.tabs.len() && !app.tabs[i].is_start {
                app.tabs[i].scene.deselect_all();
                app.tabs[i].scene.select_entities(&[h]);
                let _ = app.tabs[i].scene.zoom_to_entities(&[h]);
                app.refresh_properties();
            }
            Task::none()
        }
        Message::FitCanvas => app.dispatch_command("ZOOM E"),
        Message::ExportPdf => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let i = app.active_tab;
                if let Some(src) = app.pid_source(i).or_else(|| app.pid_shell.sppid_files.single.pid_path.clone()) {
                    let target = crate::io::pid_pdf::default_target(&src);
                    return app.plot_pid_pdf(src, target);
                }
            }
            app.dispatch_command("PIDPLOT")
        }
        Message::GoToEdit => {
            let _ = app.show_pid_screen(PidScreen::Editor);
            Task::none()
        }
        Message::PromoteToReview => {
            let i = app.active_tab;
            if i < app.tabs.len()
                && !app.tabs[i].is_start
                && crate::io::pid_convert::summarize_author_review(&app.tabs[i].scene.document)
                    .total_authored_symbols
                    == 0
            {
                let _ = app.dispatch_command("PIDPROMOTE");
            }
            let _ = app.show_pid_screen(PidScreen::Review);
            Task::none()
        }
        Message::OpenRecent(idx) => {
            let Some(entry) = app.pid_shell.sppid_files.recent.get(idx).cloned() else {
                return Task::none();
            };
            if entry.is_backup {
                open_backup_source(app, entry.path)
            } else {
                open_pid_file(app, entry.path)
            }
        }
        Message::SwitchOpenFile(idx) => {
            let Some(path) = app.pid_shell.sppid_files.single.open_files.get(idx).cloned() else {
                return Task::none();
            };
            open_pid_file(app, path)
        }
    }
}

fn classify_outline_group(class_or_type: &str) -> OutlineGroup {
    let u = class_or_type.to_ascii_uppercase();
    if u.contains("VESSEL") || u.contains("EQUIPMENT") || u.contains("NOZZLE") {
        OutlineGroup::Equipment
    } else if u.contains("PIPINGCONNECTOR") || u.contains("PIPE_") {
        OutlineGroup::Piping
    } else if u.contains("INSTRUMENT") || u.contains("CONTROL") {
        OutlineGroup::Instrument
    } else {
        OutlineGroup::Valve
    }
}

fn collect_outline(doc: &document::Document) -> Vec<OutlineItem> {
    let mut items = Vec::new();
    let mut seen: BTreeSet<u64> = BTreeSet::new();
    for ent in doc.model_space_entities() {
        let h = ent.common().handle;
        if let Some(sym) = pid_identity::symbol_identity(ent) {
            seen.insert(h.value());
            let cls = sym.class.or(sym.item_type).unwrap_or("PIDItem").to_owned();
            let tag = sym
                .tag
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("0x{:X}", h.value()));
            let kind_label = super::editor::class_name(&cls)
                .unwrap_or(&cls)
                .to_owned();
            let src = match sym.tag_source {
                Some(pid_identity::TagSource::File) => "图纸文件".to_owned(),
                Some(pid_identity::TagSource::Database) => "备份数据库".to_owned(),
                Some(pid_identity::TagSource::Published) => "发布文件".to_owned(),
                Some(pid_identity::TagSource::Other(s)) => s.to_owned(),
                None => "-".to_owned(),
            };
            items.push(OutlineItem {
                handle: h,
                tag,
                kind_label,
                group: classify_outline_group(&cls),
                sppid_class: cls,
                symbol_name: sym.symbol.unwrap_or("-").to_owned(),
                tag_source: src,
                item_uid: sym.item.unwrap_or("-").to_owned(),
                xml_props: Vec::new(),
            });
            continue;
        }
        if let Some(auth) = PidAuthor::load(doc, h) {
            if !seen.insert(h.value()) {
                continue;
            }
            let (pmap, _) = crate::pid::propagate::split_props(&auth.props);
            let cls = pmap
                .get("_sppid_class")
                .cloned()
                .unwrap_or_else(|| auth.type_code.clone());
            let tag = if auth.tag.trim().is_empty() {
                format!("0x{:X}", h.value())
            } else {
                auth.tag.clone()
            };
            let xml_props = pmap
                .into_iter()
                .filter(|(k, _)| !k.starts_with('_'))
                .collect();
            items.push(OutlineItem {
                handle: h,
                tag,
                kind_label: auth.type_code.clone(),
                group: classify_outline_group(&cls),
                sppid_class: cls,
                symbol_name: "-".to_owned(),
                tag_source: auth.tag_source,
                item_uid: "-".to_owned(),
                xml_props,
            });
        }
    }
    items
}

pub(crate) fn view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let sp = &app.pid_shell.sppid_files;
    let effective_mode = if sp.mode == SppidMode::BackupPackage
        || !matches!(
            app.pid_backup_browser.load,
            crate::ui::window::pid_backup_browser::LoadState::Idle
        )
        || app.pid_backup_browser.error.is_some()
    {
        SppidMode::BackupPackage
    } else {
        sp.mode.clone()
    };

    match effective_mode {
        SppidMode::Empty => empty_view(app),
        SppidMode::SingleOrPair => single_view(app),
        SppidMode::BackupPackage => backup::view(app),
    }
}

fn empty_view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let sp = &app.pid_shell.sppid_files;
    let radius = NumberToken::RadiusSm.value(theme);
    let md_radius = NumberToken::RadiusMd.value(theme);

    let header = container(
        row![
            text("SPPID 文件")
                .size(23)
                .font(ui_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextPrimary.ui(theme)),
            Space::new().width(Fill),
        ]
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([8, 16]);

    let dropzone = container(
        column![
            container(icon_tinted(
                include_bytes!("../../../assets/icons/ui/folder.svg"),
                22.0,
                theme,
                ColorToken::Accent,
            ))
            .width(44)
            .height(44)
            .center_x(44)
            .center_y(44)
            .style(move |_| surface_style(
                theme,
                ColorToken::AccentSoft,
                None,
                md_radius
            )),
            text("打开 SPPID 文件或备份包")
                .size(15)
                .font(ui_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextPrimary.ui(theme)),
            text("自动识别 .pid、.pid + XML 成对文件或完整备份包")
                .size(12)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextSecondary.ui(theme)),
            row![
                action_button(
                    theme,
                    "选择 .pid 文件",
                    Some(include_bytes!("../../../assets/icons/ui/doc.svg")),
                    ButtonTone::Primary,
                    Some(send(Message::PickPidFile)),
                ),
                action_button(
                    theme,
                    "选择文件夹",
                    Some(include_bytes!("../../../assets/icons/ui/folder_open.svg")),
                    ButtonTone::Secondary,
                    Some(send(Message::PickFolder)),
                ),
                action_button(
                    theme,
                    "选择 .zip 备份包",
                    Some(include_bytes!("../../../assets/icons/ui/import.svg")),
                    ButtonTone::Secondary,
                    Some(send(Message::PickZip)),
                ),
            ]
            .spacing(10),
        ]
        .spacing(10)
        .align_x(alignment::Horizontal::Center),
    )
    .width(Fill)
    .padding([24, 20])
    .align_x(alignment::Horizontal::Center)
    .style(move |_| surface_style(theme, ColorToken::BgRaised, Some(ColorToken::BorderStrong), md_radius));

    let path_bar = row![
        text_input("或直接输入 / 粘贴 .pid、备份目录或 .zip 路径…", &sp.path_input)
            .size(12)
            .font(mono_font(theme, font::Weight::Normal))
            .padding([7, 10])
            .style(move |g, s| input_style(theme, g, s))
            .on_input(|v| send(Message::PathInputChanged(v)))
            .on_submit(send(Message::OpenTypedPath)),
        action_button(
            theme,
            "打开路径",
            None,
            ButtonTone::Secondary,
            (!backup::clean_path_input(&sp.path_input).is_empty())
                .then(|| send(Message::OpenTypedPath)),
        ),
    ]
    .spacing(8)
    .align_y(alignment::Vertical::Center);

    let mut drop_card_col = column![dropzone, path_bar].spacing(12);
    if let Some(ref err) = sp.error {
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

    let mut rec_col = column![text("最近打开")
        .size(12.5)
        .font(ui_font(theme, font::Weight::Semibold))
        .color(ColorToken::TextPrimary.ui(theme)),]
    .spacing(10);
    if sp.recent.is_empty() {
        rec_col = rec_col.push(
            container(
                text("暂无最近打开记录，可从上方入口加载或拖入文件")
                    .size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextMuted.ui(theme)),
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
        for (idx, r) in sp.recent.iter().enumerate() {
            rec_col = rec_col.push(
                button(
                    container(
                        row![
                            column![
                                text(r.title.clone())
                                    .size(12.5)
                                    .font(mono_font(theme, font::Weight::Semibold))
                                    .color(ColorToken::TextPrimary.ui(theme)),
                                text(r.path.display().to_string())
                                    .size(11)
                                    .font(mono_font(theme, font::Weight::Normal))
                                    .color(ColorToken::TextMuted.ui(theme)),
                            ]
                            .spacing(2),
                            Space::new().width(Fill),
                            badge(
                                theme,
                                r.mode_badge.clone(),
                                ColorToken::Accent,
                                ColorToken::AccentSoft,
                                false
                            ),
                        ]
                        .spacing(12)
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
                .on_press(send(Message::OpenRecent(idx))),
            );
        }
    }

    let recent_card = container(rec_col)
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
        "PID_SPPID:empty".to_owned(),
        column![header, main_area].width(Fill).height(Fill),
    )
    .into()
}

fn single_view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let sp = &app.pid_shell.sppid_files;
    let tab = &app.tabs[app.active_tab];
    let doc = &tab.scene.document;
    let radius = NumberToken::RadiusSm.value(theme);

    let fname = sp
        .single
        .pid_path
        .as_ref()
        .or(tab.current_path.as_ref())
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or(&tab.tab_title)
        .to_owned();

    let has_xml = sp.single.xml_path.is_some();
    let sep = || {
        container(Space::new())
            .width(1)
            .height(18)
            .style(move |_| surface_style(theme, ColorToken::Border, None, 0.0))
    };

    let source_bar = container(
        row![
            action_button(
                theme,
                "返回",
                None,
                ButtonTone::Secondary,
                Some(send(Message::BackToEmpty)),
            ),
            sep(),
            text(fname)
                .size(13)
                .font(mono_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextPrimary.ui(theme)),
            badge(
                theme,
                if has_xml {
                    if tab.pid_xml_override.is_some() {
                        "已选择 XML，关联待核验"
                    } else {
                        "发现同名 XML，关联待核验"
                    }
                } else {
                    "纯 .pid 模式（按放置边界推算对象）"
                },
                ColorToken::Amber,
                ColorToken::AmberSoft,
                false,
            ),
            action_button(
                theme,
                if has_xml { "更换 XML" } else { "选择 XML" },
                None,
                ButtonTone::Secondary,
                Some(send(Message::PickXmlOverride)),
            ),
            Space::new().width(Fill),
            action_button(
                theme,
                "导出 PDF",
                None,
                ButtonTone::Secondary,
                Some(send(Message::ExportPdf)),
            ),
            action_button(
                theme,
                "去绘图编辑",
                None,
                ButtonTone::Secondary,
                Some(send(Message::GoToEdit)),
            ),
            action_button(
                theme,
                "转入图纸核对（升格编辑）",
                None,
                ButtonTone::Primary,
                Some(send(Message::PromoteToReview)),
            ),
        ]
        .spacing(10)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .height(SOURCE_BAR_HEIGHT)
    .padding([0, 14])
    .style(move |_| panel_style(theme));

    let items = collect_outline(doc);
    let q = sp.single.outline_query.trim().to_ascii_lowercase();
    let filtered: Vec<&OutlineItem> = items
        .iter()
        .filter(|it| {
            sp.single.outline_group == OutlineGroup::All || it.group == sp.single.outline_group
        })
        .filter(|it| {
            q.is_empty()
                || it.tag.to_ascii_lowercase().contains(&q)
                || it.kind_label.to_ascii_lowercase().contains(&q)
                || it.sppid_class.to_ascii_lowercase().contains(&q)
        })
        .collect();

    let grp_pill = |lbl: &'static str, g: OutlineGroup| {
        let active = sp.single.outline_group == g;
        button(badge(
            theme,
            lbl,
            if active { ColorToken::Accent } else { ColorToken::TextSecondary },
            if active { ColorToken::AccentSoft } else { ColorToken::BgRaised },
            false,
        ))
        .padding(0)
        .style(bare_button)
        .on_press(send(Message::SetOutlineGroup(g)))
    };

    let outline_hdr = container(
        column![
            row![text(format!("图内对象大纲 ({})", items.len()))
                .size(12.5)
                .font(ui_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextPrimary.ui(theme)),],
            text_input("按位号或分类过滤…", &sp.single.outline_query)
                .size(11.5)
                .font(ui_font(theme, font::Weight::Normal))
                .padding([5, 8])
                .style(move |g, s| input_style(theme, g, s))
                .on_input(|v| send(Message::OutlineQueryChanged(v))),
            row![
                grp_pill("全部", OutlineGroup::All),
                grp_pill("设备", OutlineGroup::Equipment),
                grp_pill("管线", OutlineGroup::Piping),
                grp_pill("阀", OutlineGroup::Valve),
                grp_pill("仪", OutlineGroup::Instrument),
            ]
            .spacing(4),
        ]
        .spacing(8),
    )
    .width(Fill)
    .padding(12)
    .style(move |_| surface_style(theme, ColorToken::BgPanel, Some(ColorToken::Border), 0.0));

    let sel_h = tab.scene.selected_handles_in_order().first().copied();
    let mut outline_rows = column![].spacing(6).padding(10);
    for it in filtered.iter().take(200) {
        let is_sel = sel_h == Some(it.handle);
        outline_rows = outline_rows.push(
            button(
                container(
                    column![
                        text(it.tag.clone())
                            .size(12)
                            .font(mono_font(theme, font::Weight::Semibold))
                            .color(
                                if is_sel {
                                    ColorToken::Accent
                                } else {
                                    ColorToken::TextPrimary
                                }
                                .color(theme)
                            ),
                        text(format!("{} · {}", it.kind_label, it.sppid_class))
                            .size(11)
                            .font(ui_font(theme, font::Weight::Normal))
                            .color(ColorToken::TextSecondary.ui(theme)),
                    ]
                    .spacing(2),
                )
                .width(Fill)
                .padding([8, 10])
                .style(move |_| {
                    surface_style(
                        theme,
                        if is_sel { ColorToken::AccentSoft } else { ColorToken::BgRaised },
                        Some(if is_sel { ColorToken::Accent } else { ColorToken::Border }),
                        radius,
                    )
                }),
            )
            .width(Fill)
            .padding(0)
            .style(bare_button)
            .on_press(send(Message::SelectOutlineItem(it.handle))),
        );
    }

    let left_outline = container(column![outline_hdr, scrollable(outline_rows).height(Fill)])
        .width(OUTLINE_WIDTH)
        .height(Fill)
        .style(move |_| panel_style(theme));

    let canvas: Element<'_, AppMessage> = super::rebase::Rebase::new(app.view_classic()).into();
    let zoom_hud = container(
        container(
            button(
                text("适应画布")
                    .size(11)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.ui(theme)),
            )
            .padding([5, 10])
            .style(bare_button)
            .on_press(send(Message::FitCanvas)),
        )
        .style(move |_| surface_style(theme, ColorToken::BgPanel, Some(ColorToken::Border), radius)),
    )
    .width(Fill)
    .height(Fill)
    .padding(14)
    .align_x(alignment::Horizontal::Right)
    .align_y(alignment::Vertical::Bottom);
    let canvas_area: Element<'_, AppMessage> = stack![canvas, zoom_hud].width(Fill).height(Fill).into();
    let center_canvas: Element<'_, AppMessage> = if sp.single.open_files.len() > 1 {
        let mut strip = row![].spacing(6).align_y(alignment::Vertical::Center);
        for (idx, p) in sp.single.open_files.iter().enumerate() {
            let active = sp.single.pid_path.as_ref() == Some(p);
            let label = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("SPPID")
                .to_owned();
            strip = strip.push(
                button(
                    container(
                        text(label)
                            .size(11.5)
                            .font(ui_font(
                                theme,
                                if active { font::Weight::Semibold } else { font::Weight::Normal },
                            ))
                            .color(if active { ColorToken::Accent } else { ColorToken::TextSecondary }.color(theme)),
                    )
                    .padding([4, 10])
                    .style(move |_| {
                        surface_style(
                            theme,
                            if active { ColorToken::AccentSoft } else { ColorToken::BgRaised },
                            Some(if active { ColorToken::Accent } else { ColorToken::Border }),
                            radius,
                        )
                    }),
                )
                .padding(0)
                .style(bare_button)
                .on_press(send(Message::SwitchOpenFile(idx))),
            );
        }
        let bar = container(strip)
            .width(Fill)
            .height(32)
            .padding([0, 10])
            .align_y(alignment::Vertical::Center)
            .style(move |_| surface_style(theme, ColorToken::BgPanel, Some(ColorToken::Border), 0.0));
        column![bar, canvas_area].width(Fill).height(Fill).into()
    } else {
        canvas_area
    };

    let inspected_item = sel_h.and_then(|h| items.iter().find(|it| it.handle == h).cloned());
    let mut ro_col = column![].spacing(10);
    if let Some(ref it) = inspected_item {
        ro_col = ro_col.push(
            container(
                column![
                    badge(
                        theme,
                        "只读预览 · 点击升格可编辑",
                        ColorToken::TextSecondary,
                        ColorToken::BgRaised,
                        false
                    ),
                    text(it.tag.clone())
                        .size(16)
                        .font(mono_font(theme, font::Weight::Bold))
                        .color(ColorToken::TextPrimary.ui(theme)),
                    text(it.kind_label.clone())
                        .size(12)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.ui(theme)),
                ]
                .spacing(6),
            )
            .width(Fill)
            .padding([12, 14])
            .style(move |_| surface_style(theme, ColorToken::BgPanel, Some(ColorToken::Border), 0.0)),
        );
        let mut props_col = column![].spacing(8);
        for (k, v) in [
            ("SPPID 类", it.sppid_class.clone()),
            ("图元句柄", format!("0x{:X}", it.handle.value())),
            ("符号模板", it.symbol_name.clone()),
            ("位号来源", it.tag_source.clone()),
            ("Item UID", it.item_uid.clone()),
        ] {
            props_col = props_col.push(
                row![
                    text(k)
                        .size(11.5)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.ui(theme))
                        .width(Length::Fixed(80.0)),
                    text(v)
                        .size(11.5)
                        .font(mono_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextPrimary.ui(theme)),
                ]
                .spacing(8),
            );
        }
        for (k, v) in it.xml_props.iter().cloned() {
            props_col = props_col.push(
                row![
                    text(k)
                        .size(11.5)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.ui(theme))
                        .width(Length::Fixed(80.0)),
                    text(v)
                        .size(11.5)
                        .font(mono_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextPrimary.ui(theme)),
                ]
                .spacing(8),
            );
        }
        ro_col = ro_col.push(container(props_col).padding([12, 14]));
    } else {
        ro_col = ro_col.push(
            container(
                column![
                    text("SPPID 只读属性检视器")
                        .size(13)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(ColorToken::TextPrimary.ui(theme)),
                    text("在左侧大纲或画布中选择任意对象查看 UID、分类及 XML 属性；点击右上角「转入图纸核对」可升格为可编辑智能 P&ID。")
                        .size(12)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.ui(theme)),
                ]
                .spacing(8),
            )
            .padding(16),
        );
    }

    let right_inspector = container(scrollable(ro_col).height(Fill))
        .width(READONLY_INSPECTOR_WIDTH)
        .height(Fill)
        .style(move |_| panel_style(theme));

    PosReport::owned(
        "PID_SPPID:single".to_owned(),
        column![
            source_bar,
            row![left_outline, center_canvas, right_inspector]
                .width(Fill)
                .height(Fill),
        ]
        .width(Fill)
        .height(Fill),
    )
    .into()
}
