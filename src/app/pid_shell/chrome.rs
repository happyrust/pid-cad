//! Desktop shell. The navigation occupies the full left edge, independent of the drawing viewport.
use super::appearance::{self, pair, rgb, InterfaceColor};
use super::style::pid_tooltip;
use iced::widget::tooltip::Position;
use iced::widget::{button, column, container, opaque, row, stack, text, Space};
use iced::{alignment, font, Background, Border, Color, Element, Fill, Font, Padding};

use super::{command_palette, Message, PidScreen, PidWorkspace};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::io::pid_convert::summarize_author_review;
use crate::ui::style::pid_fonts;
use crate::ui::style::pid_tokens::{ColorToken, PidTheme};
use crate::ui::wrap_bar::PosReport;

/// 顶栏高度。
pub const TITLE_BAR_HEIGHT: f32 = 74.0;
/// Labelled rail plus outer gutters.
pub const NAV_WIDTH: f32 = 114.0;
/// 左侧收窄图标轨宽度（`Rail 48`）。
pub const NAV_RAIL_WIDTH: f32 = 48.0;
/// 底部状态栏高度。
pub const STATUS_BAR_HEIGHT: f32 = 26.0;

pub const CHROME_BOUNDS_PREFIX: &str = "PID_CHROME:";

fn part(name: &str) -> String {
    format!("{CHROME_BOUNDS_PREFIX}{name}")
}

pub fn nav_bounds_id(screen: PidScreen) -> String {
    part(&format!("nav:{}", screen.id()))
}

// ── 协同状态（仅在启用协同服务器时展示） ────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncStatus {
    Off,
    Connecting,
    Retrying { failed: u32 },
    RetryingQueued { failed: u32, queued: usize },
    CatchingUp { target: i64 },
    Connected { revision: i64 },
    ConnectedQueued { revision: i64, queued: usize },
    ReadOnly { revision: i64 },
    Diverged,
}

impl SyncStatus {
    pub(crate) fn of(app: &OpenCADStudio) -> Self {
        let session = &app.collab;
        let queued = session.outbox.len();
        if !session.wanted() {
            SyncStatus::Off
        } else if !session.connected {
            match (session.reconnect_attempts, queued) {
                (0, 0) => SyncStatus::Connecting,
                (0, q) => SyncStatus::RetryingQueued {
                    failed: 1,
                    queued: q,
                },
                (failed, 0) => SyncStatus::Retrying { failed },
                (failed, q) => SyncStatus::RetryingQueued { failed, queued: q },
            }
        } else if session.mismatch().is_some() {
            SyncStatus::Diverged
        } else if let Some(target) = session.catching_up {
            SyncStatus::CatchingUp { target }
        } else if session.readonly {
            SyncStatus::ReadOnly {
                revision: session.base_revision,
            }
        } else if queued > 0 {
            SyncStatus::ConnectedQueued {
                revision: session.base_revision,
                queued,
            }
        } else {
            SyncStatus::Connected {
                revision: session.base_revision,
            }
        }
    }

    pub fn label(&self) -> String {
        match self {
            SyncStatus::Off => "未连接协同服务器".to_owned(),
            SyncStatus::Connecting => "正在连接协同服务器…".to_owned(),
            SyncStatus::Retrying { failed } => format!("连接已断开，重试第 {failed} 次"),
            SyncStatus::RetryingQueued { failed, queued } => {
                format!("连接已断开，重试第 {failed} 次 · 已排队 {queued} 步")
            }
            SyncStatus::CatchingUp { target } => format!("正在补发（至修订 {target}）…"),
            SyncStatus::Connected { revision } => format!("已连接 · 修订 {revision}"),
            SyncStatus::ConnectedQueued { revision, queued } => {
                format!("已连接 · 修订 {revision} · 已排队 {queued} 步")
            }
            SyncStatus::ReadOnly { revision } => format!("已连接 · 只读 · 修订 {revision}"),
            SyncStatus::Diverged => "与服务器上的图纸不一致，已停止同步".to_owned(),
        }
    }

    pub fn dot(&self) -> ColorToken {
        match self {
            SyncStatus::Off => ColorToken::TextMuted,
            SyncStatus::Connecting
            | SyncStatus::ReadOnly { .. }
            | SyncStatus::CatchingUp { .. }
            | SyncStatus::ConnectedQueued { .. } => ColorToken::Amber,
            SyncStatus::Retrying { .. }
            | SyncStatus::RetryingQueued { .. }
            | SyncStatus::Diverged => ColorToken::Danger,
            SyncStatus::Connected { .. } => ColorToken::Success,
        }
    }
}

pub(crate) fn server_address(app: &OpenCADStudio) -> Option<String> {
    app.collab
        .wanted()
        .then(|| crate::app::collab::shown_address(app.collab.server_url.trim()))
}

pub(crate) fn user_initial(app: &OpenCADStudio) -> Option<String> {
    app.collab
        .user_id
        .trim()
        .chars()
        .next()
        .map(|first| first.to_uppercase().collect())
}

pub(crate) fn breadcrumb(app: &OpenCADStudio, screen: PidScreen) -> String {
    match screen {
        PidScreen::BatchConvert => {
            if app.pid_shell.batch_convert.results.is_empty() {
                "批量转换".to_owned()
            } else if app.pid_shell.batch_convert.batch_label.is_empty() {
                "批量转换 / 批次结果".to_owned()
            } else {
                format!("批量转换 / {}", app.pid_shell.batch_convert.batch_label)
            }
        }
        PidScreen::LegendMapping => "图例映射".to_owned(),
        PidScreen::Review => {
            let tab = &app.tabs[app.active_tab];
            if tab.is_start {
                "图纸核对".to_owned()
            } else {
                let name = tab
                    .current_path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str())
                    .unwrap_or(&tab.tab_title);
                format!("图纸核对 / {name}")
            }
        }
        PidScreen::SppidFiles => {
            if let Some(ref p) = app.pid_shell.sppid_files.single.pid_path {
                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("SPPID");
                format!("SPPID 文件 / {name}")
            } else if let Some(idx) = app.pid_backup_browser.index() {
                let plant = idx
                    .manifest
                    .as_ref()
                    .and_then(|m| m.name.as_deref())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("备份包");
                format!("SPPID 文件 / {plant}")
            } else {
                "SPPID 文件".to_owned()
            }
        }
        _ => screen.title().to_owned(),
    }
}

pub(crate) fn workspace_scope_label(app: &OpenCADStudio, screen: PidScreen) -> String {
    match screen.workspace() {
        PidWorkspace::Convert => {
            if screen == PidScreen::SppidFiles
                && app.pid_shell.sppid_files.mode == super::sppid_files::SppidMode::Empty
                && app.pid_backup_browser.index().is_none()
            {
                return "未加载文件".to_owned();
            }
            let batch_n = app.pid_shell.batch_convert.results.len();
            if batch_n > 0 {
                format!("当前批次 · {batch_n} 图")
            } else if !app.pid_shell.batch_convert.inputs.is_empty() {
                format!("待转换队列 · {} 图", app.pid_shell.batch_convert.inputs.len())
            } else if let Some(idx) = app.pid_backup_browser.index() {
                format!("备份包 · {} 图", idx.drawings.len())
            } else {
                "未加载批次".to_owned()
            }
        }
        PidWorkspace::Edit => {
            let open_drawings = app.tabs.iter().filter(|t| !t.is_start).count();
            if open_drawings > 0 {
                format!("当前打开 · {open_drawings} 图")
            } else {
                "绘图画布".to_owned()
            }
        }
        PidWorkspace::Assets => {
            let total_syms: usize = app
                .pid_symbols
                .categories()
                .iter()
                .map(|c| c.symbols.len())
                .sum();
            format!("企业标准库 · {total_syms} 符号")
        }
    }
}

pub(crate) struct StatusPart {
    pub label: String,
    pub switch: Option<(&'static str, AppMessage)>,
}

pub(crate) fn status_parts(app: &OpenCADStudio, screen: PidScreen) -> Vec<StatusPart> {
    let on_off = |on: bool| if on { "开" } else { "关" };
    let said = |label: String| StatusPart {
        label,
        switch: None,
    };
    let theme_label = match app.pid_shell.theme {
        PidTheme::Light => "渐变主题",
        PidTheme::Dark => "暗色主题",
    };
    let mut parts = if screen.workspace() == PidWorkspace::Edit {
        if app.tabs[app.active_tab].is_start {
            vec![said(format!("绘图编辑 · {theme_label}"))]
        } else {
            let writing = if app.read_only || app.collab.readonly {
                "只读"
            } else {
                "编辑中"
            };
            vec![
                said(format!("{writing} · {theme_label}")),
                StatusPart {
                    label: format!("捕捉 {}", on_off(app.snapper.snap_enabled)),
                    switch: Some(("snap", AppMessage::ToggleSnapEnabled)),
                },
                StatusPart {
                    label: format!("正交 {}", on_off(app.ortho_mode)),
                    switch: Some(("ortho", AppMessage::ToggleOrtho)),
                },
            ]
        }
    } else {
        let mode_text = if app.collab.wanted() {
            "协同在线"
        } else {
            "单机离线"
        };
        vec![said(format!("{mode_text} · {theme_label}"))]
    };
    #[cfg(not(target_arch = "wasm32"))]
    parts.extend(super::backup_export_ui::status_bar_parts(app, screen));
    if matches!(screen, PidScreen::Editor | PidScreen::Review) {
        let tab = &app.tabs[app.active_tab];
        if !tab.is_start && !tab.missing_shx.is_empty() {
            parts.push(StatusPart {
                label: format!("缺少 {} 个字体 · 查看", tab.missing_shx.len()),
                switch: Some(("fonts", AppMessage::ShowMissingFonts)),
            });
        }
    }
    parts
}

#[cfg(test)]
pub(crate) fn status_text(app: &OpenCADStudio, screen: PidScreen) -> String {
    status_parts(app, screen)
        .into_iter()
        .map(|part| part.label)
        .collect::<Vec<_>>()
        .join(" · ")
}

/// 当前活跃工作区对应的左侧导航分组与界面列表。
pub fn nav_groups_for(workspace: PidWorkspace) -> Vec<(PidWorkspace, Vec<PidScreen>)> {
    let screens: Vec<PidScreen> = PidScreen::ALL
        .into_iter()
        .filter(|s| s.workspace() == workspace)
        .collect();
    vec![(workspace, screens)]
}

/// 兼容旧调用：返回所有已实现界面按工作区分组。
pub fn nav_groups() -> Vec<(PidWorkspace, Vec<PidScreen>)> {
    let mut groups: Vec<(PidWorkspace, Vec<PidScreen>)> = Vec::new();
    for screen in super::nav() {
        match groups.last_mut() {
            Some((group, screens)) if *group == screen.workspace() => screens.push(screen),
            _ => groups.push((screen.workspace(), vec![screen])),
        }
    }
    groups
}

// ── 预检状态汇总（状态栏左侧指示灯） ─────────────────────────────────────

struct PreflightIndicator {
    dot: ColorToken,
    label: String,
    target_screen: Option<PidScreen>,
}

fn preflight_indicator(app: &OpenCADStudio, screen: PidScreen) -> PreflightIndicator {
    let mut unrecognized = 0;
    if app.tabs.get(app.active_tab).is_some_and(|t| !t.is_start) {
        match super::project_index::snapshot(app) {
            Ok(scope) if screen == PidScreen::Deliverables => {
                unrecognized = super::bom::unrecognized_drawings(app, &scope).len();
            }
            Ok(_) => {}
            Err(_) => {
                return PreflightIndicator {
                    dot: ColorToken::Danger,
                    label: "范围未能校审 · 禁止移交".into(),
                    target_screen: Some(PidScreen::Validation),
                }
            }
        }
    }
    let report = super::validation::display_report(app);
    let errors = report.as_ref().map_or(0, |r| r.summary.errors);
    let missing = report.as_ref().is_some_and(|r| r.missing_required_checks());
    if unrecognized != 0 {
        let mut label = format!("移交阻断 · {unrecognized} 张图纸未识别");
        if errors != 0 {
            label.push_str(&format!(" · 工程校审 {errors} 项阻断"));
        }
        if missing {
            label.push_str(" · 主数据必检缺失");
        }
        // Recognition is a separate prerequisite, not a fabricated DRC finding.
        return PreflightIndicator {
            dot: ColorToken::Danger, label, target_screen: Some(PidScreen::Review),
        };
    }
    let conversion = conversion_indicator(app, screen);
    if errors == 0 && !missing {
        if matches!(screen, PidScreen::Validation | PidScreen::Deliverables)
            && report.as_ref().is_some_and(|r| r.master_not_configured())
        {
            return PreflightIndicator {
                dot: ColorToken::Amber,
                label: "主数据未配置 · 带说明放行".into(),
                target_screen: Some(PidScreen::Validation),
            };
        }
        return conversion;
    }
    let label = match (errors, missing) {
        (0, true) => "工程校审阻断 · 主数据必检缺失".to_owned(),
        (_, true) => format!("工程校审 {errors} 项阻断 · 主数据必检缺失"),
        _ => format!("工程校审 {errors} 项阻断"),
    };
    if screen.workspace() == PidWorkspace::Convert && !matches!(conversion.dot, ColorToken::Success)
    {
        return PreflightIndicator {
            dot: ColorToken::Danger,
            label: format!("{} · {label}", conversion.label),
            target_screen: conversion.target_screen.or(Some(PidScreen::Validation)),
        };
    }
    PreflightIndicator {
        dot: ColorToken::Danger,
        label,
        target_screen: Some(PidScreen::Validation),
    }
}

fn conversion_indicator(app: &OpenCADStudio, screen: PidScreen) -> PreflightIndicator {
    let tab = &app.tabs[app.active_tab];
    if !tab.is_start {
        let rev = summarize_author_review(&tab.scene.document);
        if rev.duplicated_tags > 0 {
            return PreflightIndicator {
                dot: ColorToken::Danger,
                label: format!("重号阻断 {} 处（导出已拦阻）", rev.duplicated_tags),
                target_screen: Some(PidScreen::Review),
            };
        }
        let review_pending = rev.medium + rev.low;
        if review_pending > 0 {
            return PreflightIndicator {
                dot: ColorToken::Amber,
                label: format!("待复核 {review_pending} 项 · 0 重号"),
                target_screen: Some(PidScreen::Review),
            };
        }
    }
    if screen == PidScreen::BatchConvert && !app.pid_shell.batch_convert.results.is_empty() {
        let failed = app
            .pid_shell
            .batch_convert
            .results
            .iter()
            .filter(|row| row.error.is_some() || (!row.strict_ok && row.duplicate_count == 0))
            .count();
        if failed > 0 {
            return PreflightIndicator {
                dot: ColorToken::Danger,
                label: format!("批次有 {failed} 张图纸未通过预检"),
                target_screen: None,
            };
        }
        let mut dup_sheets = 0;
        let mut rev_sheets = 0;
        for row in &app.pid_shell.batch_convert.results {
            let counts = super::batch_convert::review_counts(app, row);
            dup_sheets += usize::from(counts.duplicates > 0);
            rev_sheets += usize::from(counts.pending() > 0);
        }
        if dup_sheets > 0 {
            return PreflightIndicator {
                dot: ColorToken::Danger,
                label: format!("批次存在 {dup_sheets} 张重号阻断图纸"),
                target_screen: None,
            };
        }
        if rev_sheets > 0 {
            return PreflightIndicator {
                dot: ColorToken::Amber,
                label: format!("批次 {rev_sheets} 张图纸待人工复核"),
                target_screen: None,
            };
        }
    }
    PreflightIndicator {
        dot: ColorToken::Success,
        label: "预检就绪 · 0 阻断".to_owned(),
        target_screen: None,
    }
}

// ── 绘制 ─────────────────────────────────────────────────────────────────

fn ui_font(theme: PidTheme, weight: font::Weight) -> Font {
    pid_fonts::ui(theme, weight)
}

fn mono_font(theme: PidTheme, weight: font::Weight) -> Font {
    pid_fonts::mono(theme, weight)
}

fn bare(theme: &iced::Theme, status: button::Status) -> button::Style {
    super::style::bare_button(theme, status)
}

fn surface(theme: PidTheme, radius: f32) -> container::Style {
    super::style::surface_style(theme, ColorToken::BgPanel, Some(ColorToken::Border), radius)
}

fn tinted<'a>(bytes: &'static [u8], size: f32, color: Color) -> Element<'a, AppMessage> {
    crate::ui::icons::tinted(bytes, size, move |_| color)
}

fn workspace_switcher<'a>(
    theme: PidTheme,
    active: PidWorkspace,
    compact: bool,
) -> Element<'a, AppMessage> {
    let pill = |ws: PidWorkspace, key: &'static str, bytes: &'static [u8]| {
        let selected = active == ws;
        let ink = if selected {
            Color::WHITE
        } else {
            ColorToken::TextSecondary.ui(theme)
        };
        let label = row![
            tinted(bytes, if compact { 15. } else { 17. }, ink),
            text(ws.title())
                .size(if compact { 12 } else { 14 })
                .font(ui_font(
                    theme,
                    if selected {
                        font::Weight::Bold
                    } else {
                        font::Weight::Medium
                    }
                ))
                .color(ink),
        ]
        .spacing(if compact { 5 } else { 10 })
        .align_y(alignment::Vertical::Center);
        let width = if compact {
            103
        } else if ws == PidWorkspace::Assets {
            163
        } else {
            142
        };
        PosReport::owned(
            part(&format!("ws:{key}")),
            button(
                container(label)
                    .center_x(width)
                    .center_y(if compact { 34 } else { 39 }),
            )
            .padding(0)
            .style(move |_, state| {
                let fill = match (selected, state) {
                    (_, button::Status::Pressed) => rgb(0x104d90),
                    (true, _) => rgb(0x125eab),
                    (false, button::Status::Hovered) => ColorToken::BgHover.ui(theme),
                    _ => Color::TRANSPARENT,
                };
                button::Style {
                    background: Some(Background::Color(fill)),
                    border: Border {
                        radius: 11.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            })
            .on_press(AppMessage::PidShell(Message::SwitchWorkspace(ws))),
        )
    };
    container(
        row![
            pill(
                PidWorkspace::Convert,
                "convert",
                include_bytes!("../../../assets/icons/ui/pid_layers.svg")
            ),
            pill(
                PidWorkspace::Edit,
                "edit",
                include_bytes!("../../../assets/icons/ui/pid_draw.svg")
            ),
            pill(
                PidWorkspace::Assets,
                "assets",
                include_bytes!("../../../assets/icons/ui/pid_library.svg")
            ),
        ]
        .spacing(4)
        .align_y(alignment::Vertical::Center),
    )
    .padding(4)
    .style(move |_| surface(theme, 14.0))
    .into()
}

pub(super) fn short_label(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        value.to_owned()
    } else {
        format!(
            "{}…",
            value
                .chars()
                .take(limit.saturating_sub(1))
                .collect::<String>()
        )
    }
}

fn title_bar<'a>(app: &'a OpenCADStudio, screen: PidScreen) -> Element<'a, AppMessage> {
    let theme = app.pid_shell.theme;
    let width =
        app.pid_shell.window().map_or(1600., |size| size.0) - app.pid_shell.nav_width_for(screen);
    let compact = width < 1150.;
    let tiny = width < 885.;
    let brand = text("AutoPID")
        .size(if compact { 20 } else { 27 })
        .font(ui_font(theme, font::Weight::Bold))
        .color(ColorToken::TextPrimary.ui(theme));
    let mut line = row![
        brand,
        workspace_switcher(theme, screen.workspace(), compact)
    ]
    .spacing(if compact { 10 } else { 20 })
    .align_y(alignment::Vertical::Center);
    let crumb = breadcrumb(app, screen);
    let scope = workspace_scope_label(app, screen);
    let server = server_address(app);
    if width >= 1390. {
        line = line.push(PosReport::owned(
            part("crumb"),
            pid_tooltip(
                theme,
                text(short_label(&crumb, if server.is_some() { 6 } else { 12 }))
                    .size(12)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::TextSecondary.ui(theme)),
                crumb,
                Position::Bottom,
            ),
        ));
    }
    line = line.push(Space::new().width(Fill));
    let search_ink = ColorToken::TextSecondary.ui(theme);
    let mut search = row![tinted(
        include_bytes!("../../../assets/icons/ui/search.svg"),
        15.,
        search_ink
    )]
    .spacing(8)
    .align_y(alignment::Vertical::Center);
    let search_width = if tiny {
        40
    } else if compact || server.is_some() {
        175
    } else if width >= 1390. {
        310
    } else {
        244
    };
    if !tiny {
        search = search
            .push(
                text(if search_width < 200 {
                    "检索位号"
                } else {
                    "检索位号、管线或命令"
                })
                .size(12)
                .font(ui_font(theme, font::Weight::Normal))
                .color(search_ink),
            )
            .push(Space::new().width(Fill))
            .push(
                container(
                    text("Ctrl K")
                        .wrapping(text::Wrapping::None)
                        .size(11)
                        .font(mono_font(theme, font::Weight::Medium))
                        .color(search_ink),
                )
                .padding([3, 6])
                .center_x(54)
                .style(move |_| surface(theme, 6.)),
            );
    }
    line = line.push(PosReport::owned(
        part("search"),
        pid_tooltip(
            theme,
            button(
                container(search)
                    .padding([0, 12])
                    .width(search_width)
                    .center_y(40)
                    .style(move |_| surface(theme, 12.)),
            )
            .padding(0)
            .style(bare)
            .on_press(AppMessage::PidShell(Message::CommandPalette(
                command_palette::Message::Open,
            ))),
            "检索位号、管线或命令（Ctrl+K）",
            Position::Bottom,
        ),
    ));
    let hint = format!(
        "{crumb_text} · {scope}",
        crumb_text = breadcrumb(app, screen)
    );
    let mut context = row![tinted(
        include_bytes!("../../../assets/icons/ui/pid_folder.svg"),
        17.,
        search_ink
    )]
    .spacing(8)
    .align_y(alignment::Vertical::Center);
    if !tiny {
        context = context.push(
            text(short_label(
                &scope,
                if compact || server.is_some() { 8 } else { 14 },
            ))
            .size(12)
            .color(ColorToken::TextPrimary.ui(theme))
            .font(ui_font(theme, font::Weight::Medium)),
        );
    }
    line = line.push(PosReport::owned(
        part("scope"),
        pid_tooltip(theme, context, hint, Position::Bottom),
    ));
    if let Some(address) = server {
        let reduced = if tiny {
            2
        } else if compact {
            6
        } else if width < 1390. {
            12
        } else {
            26
        };
        line = line.push(PosReport::owned(
            part("server"),
            pid_tooltip(
                theme,
                text(short_label(&address, reduced))
                    .size(11)
                    .font(mono_font(theme, font::Weight::Normal))
                    .color(search_ink),
                address,
                Position::Bottom,
            ),
        ));
    }
    if let Some(initial) = user_initial(app) {
        line = line.push(PosReport::owned(
            part("avatar"),
            container(
                text(initial)
                    .size(12)
                    .color(ColorToken::Accent.ui(theme))
                    .font(ui_font(theme, font::Weight::Bold)),
            )
            .center(28)
            .style(move |_| super::style::surface_style(theme, ColorToken::AccentSoft, None, 14.)),
        ));
    }
    container(line)
        .width(Fill)
        .height(TITLE_BAR_HEIGHT)
        .padding(Padding {
            top: 8.,
            right: if compact { 12. } else { 24. },
            bottom: 0.,
            left: if compact { 6. } else { 10. },
        })
        .align_y(alignment::Vertical::Center)
        .into()
}

pub(super) fn nav_label(screen: PidScreen) -> &'static str {
    match screen {
        PidScreen::BatchConvert => "转换",
        PidScreen::LegendMapping => "映射",
        PidScreen::Review => "核对",
        PidScreen::SppidFiles => "SPPID",
        PidScreen::Editor => "编辑器",
        PidScreen::Properties => "属性",
        PidScreen::Validation => "校审",
        PidScreen::Deliverables => "移交",
        PidScreen::AssetSymbols => "元件库",
        PidScreen::AssetFrames => "图框",
        PidScreen::AssetRules => "规则",
    }
}

fn nav_icon(screen: PidScreen) -> &'static [u8] {
    match screen {
        PidScreen::BatchConvert => include_bytes!("../../../assets/icons/ui/pid_sheets.svg"),
        PidScreen::LegendMapping => include_bytes!("../../../assets/icons/ui/pid_map.svg"),
        PidScreen::Review => include_bytes!("../../../assets/icons/ui/pid_inspect.svg"),
        PidScreen::SppidFiles => include_bytes!("../../../assets/icons/ui/pid_folder.svg"),
        PidScreen::Editor => include_bytes!("../../../assets/icons/ui/pid_draw.svg"),
        PidScreen::Properties => include_bytes!("../../../assets/icons/ui/pid_table.svg"),
        PidScreen::Validation => include_bytes!("../../../assets/icons/ui/pid_audit.svg"),
        PidScreen::Deliverables => include_bytes!("../../../assets/icons/ui/pid_report.svg"),
        PidScreen::AssetSymbols => include_bytes!("../../../assets/icons/ui/pid_library.svg"),
        PidScreen::AssetFrames => include_bytes!("../../../assets/icons/ui/pid_layers.svg"),
        PidScreen::AssetRules => include_bytes!("../../../assets/icons/ui/pid_rules.svg"),
    }
}

fn nav_entry<'a>(
    theme: PidTheme,
    screen: PidScreen,
    active: bool,
    rail: bool,
    small: bool,
) -> Element<'a, AppMessage> {
    let ink = if active {
        ColorToken::Accent.ui(theme)
    } else {
        pair(theme, 0x0b2737, 0xc5def6)
    };
    let size = if rail { 36 } else { 66 };
    let h = if rail {
        36
    } else if small {
        50
    } else {
        73
    };
    let mut face = column![tinted(nav_icon(screen), if small { 18. } else { 21. }, ink)]
        .spacing(if small { 3 } else { 6 })
        .align_x(alignment::Horizontal::Center);
    if !rail {
        face = face.push(
            text(nav_label(screen))
                .size(if small { 12 } else { 13 })
                .font(ui_font(
                    theme,
                    if active {
                        font::Weight::Bold
                    } else {
                        font::Weight::Medium
                    },
                ))
                .color(ink),
        );
    }
    let indicator = container(Space::new())
        .width(4)
        .height(26)
        .style(move |_| container::Style {
            background: active.then_some(Background::Color(ink)),
            border: Border {
                radius: 2.0.into(),
                ..Default::default()
            },
            ..Default::default()
        });
    let entry = button(stack![
        container(face).center_x(size).center_y(h),
        container(indicator).center_y(h)
    ])
    .padding(0)
    .style(move |_, state| {
        let fill = if active {
            pair(theme, 0xffffff, 0x274867)
        } else if matches!(state, button::Status::Hovered | button::Status::Pressed) {
            pair(theme, 0xd9edfc, 0x284d71)
        } else {
            Color::TRANSPARENT
        };
        button::Style {
            background: Some(Background::Color(fill)),
            border: Border {
                radius: (if rail { 9.0 } else { 15.0 }).into(),
                ..Default::default()
            },
            shadow: if active {
                iced::Shadow {
                    color: rgb(0x0b3656).scale_alpha(0.11),
                    offset: iced::Vector::new(0., 4.),
                    blur_radius: 10.,
                }
            } else {
                iced::Shadow::default()
            },
            ..Default::default()
        }
    })
    .on_press_maybe(
        screen
            .is_implemented()
            .then(|| AppMessage::PidShell(Message::Show(screen))),
    );
    PosReport::owned(
        nav_bounds_id(screen),
        pid_tooltip(theme, entry, screen.title(), Position::Right),
    )
    .into()
}

fn navigation<'a>(app: &'a OpenCADStudio, showing: PidScreen) -> Element<'a, AppMessage> {
    let theme = app.pid_shell.theme;
    let rail = app.pid_shell.use_rail(showing);
    let height = app.pid_shell.window().map_or(1000., |s| s.1);
    let small = height < 715.;
    let icon = if rail {
        30
    } else if small {
        34
    } else {
        42
    };
    let logo = container(tinted(
        include_bytes!("../../../assets/icons/ui/pid_flow.svg"),
        21.,
        Color::WHITE,
    ))
    .center(icon)
    .style(move |_| container::Style {
        background: Some(appearance::action(theme)),
        border: Border {
            radius: 13.0.into(),
            ..Default::default()
        },
        ..Default::default()
    });
    let rule = || {
        container(Space::new())
            .width(if rail { 24 } else { 46 })
            .height(1)
            .style(move |_| container::Style {
                background: Some(Background::Color(
                    pair(theme, 0xffffff, 0x5881a3).scale_alpha(0.72),
                )),
                ..Default::default()
            })
    };
    let mut items = column![logo, rule()]
        .spacing(if small { 4 } else { 12 })
        .align_x(alignment::Horizontal::Center)
        .width(Fill);
    for (_, screens) in nav_groups_for(showing.workspace()) {
        for screen in screens {
            items = items.push(nav_entry(theme, screen, screen == showing, rail, small));
        }
    }
    items = items.push(Space::new().height(Fill));
    let tool = |key: &'static str, bytes: &'static [u8], tip: String, action: AppMessage| {
        let ink = pair(theme, 0x0b2737, 0xc5def6);
        let face = button(container(tinted(bytes, 19., ink)).center(icon))
            .padding(0)
            .style(move |_, state| button::Style {
                background: matches!(state, button::Status::Hovered | button::Status::Pressed)
                    .then_some(Background::Color(pair(theme, 0xd9edfc, 0x284d71))),
                border: Border {
                    radius: 10.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .on_press(action);
        PosReport::owned(part(key), pid_tooltip(theme, face, tip, Position::Right))
    };
    let (symbol, mut hint): (&'static [u8], String) = match theme {
        PidTheme::Light => (
            include_bytes!("../../../assets/icons/ui/pid_sun.svg"),
            "当前为渐变，切换到暗色".into(),
        ),
        PidTheme::Dark => (
            include_bytes!("../../../assets/icons/ui/pid_moon.svg"),
            "当前为暗色，切换到渐变".into(),
        ),
    };
    if let Some(error) = &app.pid_shell.appearance.warning {
        hint.push_str(&format!(" · 偏好未保存。{error}"));
    }
    items = items
        .push(rule())
        .push(tool(
            "nav_toggle",
            include_bytes!("../../../assets/icons/ui/pid_panel.svg"),
            if rail {
                "显示导航文字（Ctrl+B）"
            } else {
                "收起导航文字（Ctrl+B）"
            }
            .into(),
            AppMessage::PidShell(Message::ToggleNavRail),
        ))
        .push(tool(
            "theme",
            symbol,
            hint,
            AppMessage::PidShell(Message::ToggleTheme),
        ))
        .push(tool(
            "help",
            include_bytes!("../../../assets/icons/ui/help.svg"),
            "打开帮助与快捷键指南（F1）".into(),
            AppMessage::Command("HELP".to_owned()),
        ));
    container(
        container(items)
            .height(Fill)
            .width(Fill)
            .padding([if small { 6 } else { 10 }, if rail { 4 } else { 8 }])
            .style(move |_| appearance::rail(theme)),
    )
    .width(app.pid_shell.nav_width_for(showing))
    .height(Fill)
    .padding(Padding {
        left: if rail { 2. } else { 16. },
        top: 10.,
        right: if rail { 2. } else { 16. },
        bottom: 16.,
    })
    .into()
}

fn status_bar<'a>(app: &'a OpenCADStudio, screen: PidScreen) -> Element<'a, AppMessage> {
    let theme = app.pid_shell.theme;
    let said = move |label: String| {
        text(label)
            .size(10)
            .font(mono_font(theme, font::Weight::Normal))
            .color(ColorToken::TextMuted.ui(theme))
    };

    let pf = preflight_indicator(app, screen);
    let dot_tok = pf.dot;
    let preflight_btn = PosReport::owned(
        part("preflight"),
        button(
            row![
                container(Space::new())
                    .width(7)
                    .height(7)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(dot_tok.ui(theme))),
                        border: Border {
                            radius: 3.5.into(),
                            ..Border::default()
                        },
                        ..container::Style::default()
                    }),
                text(pf.label)
                    .size(10)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.ui(theme)),
            ]
            .spacing(6)
            .align_y(alignment::Vertical::Center),
        )
        .padding(0)
        .style(bare)
        .on_press_maybe(
            pf.target_screen
                .map(|s| AppMessage::PidShell(Message::Show(s))),
        ),
    );

    let mut line = row![preflight_btn, Space::new().width(Fill)]
        .spacing(8)
        .align_y(alignment::Vertical::Center);
    if matches!(screen, PidScreen::Editor | PidScreen::Review) {
        if let Some(reason) = app.tabs[app.active_tab].pid_save_failure {
            line = line.push(
                text(reason)
                    .size(12)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::Danger.ui(theme)),
            );
        }
    }
    if app.collab.wanted() {
        let status = SyncStatus::of(app);
        line = line.push(PosReport::owned(
            part("sync"),
            text(status.label())
                .size(11)
                .font(ui_font(theme, font::Weight::Medium))
                .color(status.dot().ui(theme)),
        ));
    }
    for (index, status) in status_parts(app, screen).into_iter().enumerate() {
        if index > 0 {
            line = line.push(said("·".to_owned()));
        }
        line = match status.switch {
            Some((name, message)) => line.push(PosReport::owned(
                part(&format!("status:{name}")),
                button(said(status.label))
                    .padding(0)
                    .style(bare)
                    .on_press(message),
            )),
            None => line.push(said(status.label)),
        };
    }
    if matches!(screen, PidScreen::Editor | PidScreen::Review)
        && app
            .tabs
            .get(app.active_tab)
            .is_some_and(|tab| !tab.is_start)
    {
        line = line
            .push(said("·".to_owned()))
            .push(super::editor::zoom_control(app));
    }

    container(line)
        .width(Fill)
        .height(STATUS_BAR_HEIGHT)
        .padding([0, 14])
        .align_y(alignment::Vertical::Center)
        .style(move |_| super::style::surface_style(theme, ColorToken::BgPanel, None, 0.))
        .into()
}

pub(super) fn shielded<'a>(
    app: &OpenCADStudio,
    part: Element<'a, AppMessage>,
) -> Element<'a, AppMessage> {
    if !app.dialog_is_up() {
        return part;
    }
    let dim = container(Space::new())
        .width(Fill)
        .height(Fill)
        .style(|theme: &iced::Theme| container::Style {
            background: Some(Background::Color(
                theme.palette().background.strongest.color.scale_alpha(0.55),
            )),
            ..container::Style::default()
        });
    stack![part, opaque(dim)].into()
}

pub(super) fn frame<'a>(
    app: &'a OpenCADStudio,
    screen: PidScreen,
    content: Element<'a, AppMessage>,
) -> Element<'a, AppMessage> {
    let theme = app.pid_shell.theme;
    let body = row![
        PosReport::owned(part("nav"), shielded(app, navigation(app, screen))),
        column![
            PosReport::owned(part("title"), shielded(app, title_bar(app, screen))),
            container(content).width(Fill).height(Fill),
            PosReport::owned(part("status"), shielded(app, status_bar(app, screen))),
        ]
        .width(Fill)
        .height(Fill)
    ]
    .width(Fill)
    .height(Fill);
    container(body)
        .width(Fill)
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(appearance::base(theme)),
            ..Default::default()
        })
        .into()
}

#[cfg(test)]
mod engineering_gate_tests {
    use super::*;
    use crate::app::pid_shell::{bom, validation};
    use crate::pid::{graph_data, master_data};
    use std::sync::Arc;

    #[test]
    fn wave41_e05_footer_uses_the_selected_scope_and_keeps_coverage_distinct_from_drc() {
        use crate::app::pid_shell::project_index::{self, Scope};
        use document::{entities::Circle, EntityType};
        let _guard = crate::headless_ui_lock();
        let mut app = OpenCADStudio::new_for_test();
        assert!(app.show_pid_screen(PidScreen::Editor));
        app.pid_shell.tag_rules.disabled_rules.clear();
        let blank = app.active_tab;
        let initialized = master_data::defaults("HG/T 20519");
        master_data::store_in_drawing(&mut app.tabs[blank].scene.document, &initialized);
        let screen = PidScreen::Deliverables;
        let good = preflight_indicator(&app, screen);
        assert!(matches!(good.dot, ColorToken::Success));
        assert_eq!(good.label, "预检就绪 · 0 阻断");

        for _ in 0..3 {
            let task = app.update(AppMessage::TabNew);
            app.drive_headless_task(task).unwrap();
            let active = app.active_tab;
            let tab = &mut app.tabs[active];
            let mut circle = Circle::new();
            circle.radius = 3.0;
            tab.scene.document.add_entity(EntityType::Circle(circle)).unwrap();
            master_data::store_in_drawing(&mut tab.scene.document, &initialized);
            tab.scene.bump_geometry();
        }
        app.active_tab = blank;
        app.pid_shell.project_index.scope = Scope::OpenTabs;
        assert!(app.show_pid_screen(screen));
        let idx = project_index::snapshot(&app).unwrap();
        let ids = bom::unrecognized_drawings(&app, &idx);
        assert_eq!(ids.len(), 3);
        assert_eq!(validation::display_report(&app).unwrap().summary.errors, 0);
        let blocked = preflight_indicator(&app, screen);
        assert!(matches!(blocked.dot, ColorToken::Danger));
        assert_eq!(blocked.label, "移交阻断 · 3 张图纸未识别");
        assert_eq!(blocked.target_screen, Some(PidScreen::Review));
        assert!(Arc::ptr_eq(&ids, &bom::unrecognized_drawings(&app, &idx)));

        let mut unset = initialized.clone();
        unset.legend_standard = None;
        master_data::store_in_drawing(&mut app.tabs[blank].scene.document, &unset);
        let both = preflight_indicator(&app, screen);
        assert_eq!(both.label, "移交阻断 · 3 张图纸未识别 · 工程校审 1 项阻断");
        assert_eq!(both.target_screen, Some(PidScreen::Review));
        // A genuinely blank current drawing is not a coverage failure.
        app.pid_shell.project_index.scope = Scope::Current;
        let drc_only = preflight_indicator(&app, screen);
        assert_eq!(drc_only.label, "工程校审 1 项阻断");
        assert_eq!(drc_only.target_screen, Some(PidScreen::Validation));
        master_data::store_in_drawing(&mut app.tabs[blank].scene.document, &initialized);
        assert!(matches!(preflight_indicator(&app, screen).dot, ColorToken::Success));
    }

    #[test]
    fn issue227_footer_distinguishes_incomplete_checks_from_zero_errors() {
        let _guard = crate::headless_ui_lock();
        let mut app = OpenCADStudio::new_for_test();
        assert!(app.show_pid_screen(PidScreen::Editor));
        app.pid_shell.tag_rules.disabled_rules = ["DR-009".to_owned()].into();
        let screen = PidScreen::Deliverables;
        let unset = preflight_indicator(&app, screen);
        assert!(unset.label.contains("未配置") && matches!(unset.dot, ColorToken::Amber));
        let i = app.active_tab;
        graph_data::store(
            &mut app.tabs[i].scene.document,
            master_data::PID_AUTHOR_MASTERDATA,
            &[serde_json::json!({"invalid": true})],
        );
        let bad = preflight_indicator(&app, screen);
        assert!(bad.label.contains("必检缺失") && matches!(bad.dot, ColorToken::Danger));
        assert_eq!(bad.target_screen, Some(PidScreen::Validation));
    }

    #[test]
    fn blank_drawing_shares_engineering_blockers_before_review_and_at_handoff() {
        let _guard = crate::headless_ui_lock();
        let mut app = OpenCADStudio::new_for_test();
        assert!(app.show_pid_screen(PidScreen::Editor));
        let first = validation::display_report(&app).expect("active drawing");
        assert_eq!(first.summary.errors, 1);
        let issue = first.results.iter().find(|r| r.rule_id == "DR-009").unwrap();
        assert!(issue.fix.contains("图例标准") && issue.fix.contains("重新校审"));
        assert!(!issue.fix.contains("PIDMASTERDATA"));
        assert!(Arc::ptr_eq(&first, &validation::display_report(&app).unwrap()));
        let status = preflight_indicator(&app, PidScreen::Editor);
        assert_eq!(status.label, "工程校审 1 项阻断");
        assert_eq!(status.target_screen, Some(PidScreen::Validation));

        assert!(app.show_pid_screen(PidScreen::Validation));
        assert_eq!(app.pid_shell.validation.last_report.as_ref().unwrap().summary.errors, 1);
        assert!(app.show_pid_screen(PidScreen::Deliverables));
        let _ = bom::update(&mut app, bom::Message::DeliverPackage);
        assert!(app.pid_shell.bom.package_error.as_deref().unwrap().contains("1 项"));
        assert_eq!(preflight_indicator(&app, PidScreen::Deliverables).label, status.label);

        // An embedded-record change need not be a geometric edit.
        let i = app.active_tab;
        master_data::store_in_drawing(&mut app.tabs[i].scene.document, &master_data::defaults("HG/T 20519"));
        assert_eq!(validation::display_report(&app).unwrap().summary.errors, 0);
        graph_data::store(&mut app.tabs[i].scene.document, master_data::PID_AUTHOR_MASTERDATA, &[]);
        assert_eq!(validation::display_report(&app).unwrap().summary.errors, 1);
        app.pid_shell.tag_rules.disabled_rules.insert("DR-009".into());
        assert_eq!(validation::display_report(&app).unwrap().summary.errors, 0);
    }
}
