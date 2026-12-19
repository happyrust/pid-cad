//! v2.2 外壳（`Nav 200` 与 `Rail 48` 双态组件）：
//! 44px 顶栏（三段式工作区 + 工作集范围胶囊）、200px/48px 自适应左导航、26px 状态栏。

use iced::widget::{button, column, container, opaque, row, stack, text, Space};
use iced::{alignment, font, Background, Border, Color, Element, Fill, Font, Length, Padding};

use super::{command_palette, Message, PidScreen, PidWorkspace};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::io::pid_convert::summarize_author_review;
use crate::ui::style::pid_fonts;
use crate::ui::style::pid_tokens::{ColorToken, NumberToken, PidTheme};
use crate::ui::wrap_bar::PosReport;

/// 顶栏高度。
pub const TITLE_BAR_HEIGHT: f32 = 44.0;
/// 左侧展开导航栏宽度（`Nav 200`）。
pub const NAV_WIDTH: f32 = 200.0;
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
        PidTheme::Light => "亮色主题",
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
        let dup_sheets: usize = app
            .pid_shell
            .batch_convert
            .results
            .iter()
            .filter(|r| super::batch_convert::review_duplicates(app, r) > 0)
            .count();
        let rev_sheets: usize = app
            .pid_shell
            .batch_convert
            .results
            .iter()
            .filter(|r| r.needs_review())
            .count();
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

fn panel(theme: PidTheme) -> container::Style {
    container::Style {
        background: Some(Background::Color(ColorToken::BgPanel.color(theme))),
        border: Border {
            color: ColorToken::Border.color(theme).scale_alpha(0.5),
            width: 1.0,
            radius: 0.0.into(),
        },
        ..container::Style::default()
    }
}

fn chip(theme: PidTheme, fill: ColorToken, stroke: Option<ColorToken>) -> container::Style {
    container::Style {
        background: Some(Background::Color(fill.color(theme))),
        border: Border {
            color: stroke.map_or(Color::TRANSPARENT, |stroke| stroke.color(theme)),
            width: if stroke.is_some() { 1.0 } else { 0.0 },
            radius: NumberToken::RadiusSm.value(theme).into(),
        },
        ..container::Style::default()
    }
}

fn bare(_theme: &iced::Theme, _status: button::Status) -> button::Style {
    button::Style {
        background: None,
        border: Border::default(),
        shadow: iced::Shadow::default(),
        snap: false,
        ..button::Style::default()
    }
}

fn workspace_switcher<'a>(
    theme: PidTheme,
    active: PidWorkspace,
) -> Element<'a, AppMessage> {
    let pill = |ws: PidWorkspace, key: &'static str, icon_bytes: &'static [u8]| {
        let selected = active == ws;
        let (fg, bg, weight) = if selected {
            (
                ColorToken::TextOnAccent,
                ColorToken::Accent,
                font::Weight::Semibold,
            )
        } else {
            (
                ColorToken::TextSecondary,
                ColorToken::BgRaised,
                font::Weight::Medium,
            )
        };
        let face = container(
            row![
                crate::ui::icons::tinted(icon_bytes, 13.0, move |_| fg.color(theme)),
                text(ws.title())
                    .size(12)
                    .font(ui_font(theme, weight))
                    .color(fg.color(theme)),
            ]
            .spacing(6)
            .align_y(alignment::Vertical::Center),
        )
        .padding([4, 12])
        .style(move |_| chip(theme, bg, None));

        PosReport::owned(
            part(&format!("ws:{key}")),
            button(face)
                .padding(0)
                .style(bare)
                .on_press(AppMessage::PidShell(Message::SwitchWorkspace(ws))),
        )
    };

    container(
        row![
            pill(
                PidWorkspace::Convert,
                "convert",
                include_bytes!("../../../assets/icons/ui/import.svg"),
            ),
            pill(
                PidWorkspace::Edit,
                "edit",
                include_bytes!("../../../assets/icons/pid_palette.svg"),
            ),
            pill(
                PidWorkspace::Assets,
                "assets",
                include_bytes!("../../../assets/icons/ui/grid.svg"),
            ),
        ]
        .spacing(2)
        .align_y(alignment::Vertical::Center),
    )
    .padding(2)
    .style(move |_| chip(theme, ColorToken::BgRaised, Some(ColorToken::Border)))
    .into()
}

fn title_bar<'a>(app: &'a OpenCADStudio, screen: PidScreen) -> Element<'a, AppMessage> {
    let theme = app.pid_shell.theme;
    let colour = |token: ColorToken| token.color(theme);

    let mark = container(Space::new())
        .width(22)
        .height(22)
        .style(move |_| container::Style {
            background: Some(Background::Gradient(
                iced::gradient::Linear::new(iced::Degrees(135.0))
                    .add_stop(0.0, ColorToken::Accent.color(theme))
                    .add_stop(1.0, ColorToken::LineProcess.color(theme))
                    .into(),
            )),
            border: Border {
                radius: 5.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });
    let brand = row![
        mark,
        text("AutoPID")
            .size(13)
            .font(ui_font(theme, font::Weight::Semibold))
            .color(colour(ColorToken::TextPrimary)),
        text("v0.1")
            .size(11)
            .font(mono_font(theme, font::Weight::Semibold))
            .color(colour(ColorToken::Accent)),
    ]
    .spacing(10)
    .align_y(alignment::Vertical::Center);

    let sep = || {
        container(Space::new())
            .width(1)
            .height(20)
            .style(move |_| container::Style {
                background: Some(Background::Color(ColorToken::Border.color(theme))),
                ..container::Style::default()
            })
    };

    let mut bar = row![
        brand,
        sep(),
        workspace_switcher(theme, screen.workspace()),
        sep(),
    ]
    .spacing(14)
    .align_y(alignment::Vertical::Center);

    if let Some(address) = server_address(app) {
        bar = bar.push(PosReport::owned(
            part("server"),
            container(
                text(address)
                    .size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(colour(ColorToken::TextPrimary)),
            )
            .padding([5, 10])
            .style(move |_| chip(theme, ColorToken::BgRaised, Some(ColorToken::Border))),
        ));
    }

    bar = bar.push(PosReport::owned(
        part("crumb"),
        text(breadcrumb(app, screen))
            .size(12)
            .font(ui_font(theme, font::Weight::Normal))
            .color(colour(ColorToken::TextSecondary)),
    ));
    bar = bar.push(PosReport::owned(
        part("scope"),
        container(
            row![
                crate::ui::icons::tinted(
                    include_bytes!("../../../assets/icons/ui/grid.svg"),
                    12.0,
                    move |_| ColorToken::TextSecondary.color(theme),
                ),
                text(workspace_scope_label(app, screen))
                    .size(10.5)
                    .font(mono_font(theme, font::Weight::Normal))
                    .color(colour(ColorToken::TextSecondary)),
            ]
            .spacing(5)
            .align_y(alignment::Vertical::Center),
        )
        .padding([3, 8])
        .style(move |_| chip(theme, ColorToken::BgRaised, Some(ColorToken::Border))),
    ));
    bar = bar.push(Space::new().width(Fill));

    let search_trigger = PosReport::owned(
        part("search"),
        button(
            container(
                row![
                    crate::ui::icons::tinted(
                        include_bytes!("../../../assets/icons/ui/search.svg"),
                        14.0,
                        move |_| ColorToken::TextMuted.color(theme),
                    ),
                    text("检索位号、管线或 > 命令…")
                        .size(12)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(colour(ColorToken::TextMuted)),
                    Space::new().width(Fill),
                    text("Ctrl K")
                        .size(10)
                        .font(mono_font(theme, font::Weight::Normal))
                        .color(colour(ColorToken::TextMuted)),
                ]
                .spacing(8)
                .align_y(alignment::Vertical::Center),
            )
            .width(Length::Fixed(248.0))
            .padding([6, 10])
            .style(move |_| chip(theme, ColorToken::BgInput, Some(ColorToken::Border))),
        )
        .padding(0)
        .style(bare)
        .on_press(AppMessage::PidShell(Message::CommandPalette(
            command_palette::Message::Open,
        ))),
    );
    bar = bar.push(search_trigger);

    let theme_btn = PosReport::owned(
        part("theme"),
        super::style::pid_tooltip(
            theme,
            button(
                container(
                    text(match theme {
                        PidTheme::Light => "☾",
                        PidTheme::Dark => "☀",
                    })
                    .size(13)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(colour(ColorToken::TextSecondary)),
                )
                .width(28)
                .height(28)
                .center_x(28)
                .center_y(28)
                .style(move |_| chip(theme, ColorToken::BgRaised, Some(ColorToken::Border))),
            )
            .padding(0)
            .style(bare)
            .on_press(AppMessage::PidShell(Message::ToggleTheme)),
            match theme {
                PidTheme::Light => "切换界面明暗主题 · 当前亮色",
                PidTheme::Dark => "切换界面明暗主题 · 当前暗色",
            },
            iced::widget::tooltip::Position::Bottom,
        ),
    );
    bar = bar.push(theme_btn);

    bar = bar.push(PosReport::owned(
        part("help"),
        super::style::pid_tooltip(
            theme,
            button(
                container(crate::ui::icons::tinted(
                    include_bytes!("../../../assets/icons/ui/help.svg"),
                    15.0,
                    move |_| ColorToken::TextSecondary.color(theme),
                ))
                .width(28)
                .height(28)
                .center_x(28)
                .center_y(28)
                .style(move |_| chip(theme, ColorToken::BgRaised, Some(ColorToken::Border))),
            )
            .padding(0)
            .style(bare)
            .on_press(AppMessage::Command("HELP".to_owned())),
            "打开帮助与快捷键指南（F1）",
            iced::widget::tooltip::Position::Bottom,
        ),
    ));

    if let Some(initial) = user_initial(app) {
        bar = bar.push(PosReport::owned(
            part("avatar"),
            container(
                text(initial)
                    .size(11)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(colour(ColorToken::TextPrimary)),
            )
            .width(26)
            .height(26)
            .center_x(26)
            .center_y(26)
            .style(move |_| container::Style {
                background: Some(Background::Color(ColorToken::BgHover.color(theme))),
                border: Border {
                    color: ColorToken::BorderStrong.color(theme),
                    width: 1.0,
                    radius: 13.0.into(),
                },
                ..container::Style::default()
            }),
        ));
    }

    container(bar)
        .width(Fill)
        .height(TITLE_BAR_HEIGHT)
        .padding([0, 16])
        .align_y(alignment::Vertical::Center)
        .style(move |_| panel(theme))
        .into()
}

fn nav_icon(screen: PidScreen) -> &'static [u8] {
    match screen {
        PidScreen::BatchConvert => include_bytes!("../../../assets/icons/ui/import.svg"),
        PidScreen::LegendMapping => include_bytes!("../../../assets/icons/ui/preview.svg"),
        PidScreen::Review => include_bytes!("../../../assets/icons/ui/verify.svg"),
        PidScreen::SppidFiles => include_bytes!("../../../assets/icons/ui/folder.svg"),
        PidScreen::Editor => include_bytes!("../../../assets/icons/pid_palette.svg"),
        PidScreen::Properties => include_bytes!("../../../assets/icons/ui/list.svg"),
        PidScreen::Validation => include_bytes!("../../../assets/icons/ui/verify.svg"),
        PidScreen::Deliverables => include_bytes!("../../../assets/icons/ui/file_export.svg"),
        PidScreen::AssetSymbols => include_bytes!("../../../assets/icons/ui/grid.svg"),
        PidScreen::AssetFrames => include_bytes!("../../../assets/icons/ui/doc.svg"),
        PidScreen::AssetRules => include_bytes!("../../../assets/icons/ui/gear.svg"),
    }
}

fn nav_entry<'a>(theme: PidTheme, screen: PidScreen, showing: bool) -> Element<'a, AppMessage> {
    let implemented = screen.is_implemented();
    let (icon, label, weight) = if showing {
        (
            ColorToken::Accent,
            ColorToken::TextPrimary,
            font::Weight::Semibold,
        )
    } else if implemented {
        (
            ColorToken::TextSecondary,
            ColorToken::TextSecondary,
            font::Weight::Normal,
        )
    } else {
        (
            ColorToken::TextMuted,
            ColorToken::TextMuted,
            font::Weight::Normal,
        )
    };
    let mut row_items = row![
        crate::ui::icons::tinted(nav_icon(screen), 15.0, move |_| icon.color(theme)),
        text(screen.title())
            .size(12.5)
            .font(ui_font(theme, weight))
            .color(label.color(theme)),
    ]
    .spacing(10)
    .align_y(alignment::Vertical::Center);
    if !implemented {
        let tag_label = if screen.workspace() == PidWorkspace::Edit {
            "阶段二"
        } else {
            "规划中"
        };
        row_items = row_items.push(Space::new().width(Fill));
        row_items = row_items.push(
            container(
                text(tag_label)
                    .size(10)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextMuted.color(theme)),
            )
            .padding([2, 6])
            .style(move |_| chip(theme, ColorToken::BgRaised, None)),
        );
    }

    let entry = button(
        container(row_items)
            .width(Fill)
            .padding([7, 10])
            .style(move |_| {
                if showing {
                    chip(theme, ColorToken::AccentSoft, None)
                } else {
                    container::Style::default()
                }
            }),
    )
    .width(Fill)
    .padding(0)
    .style(bare)
    .on_press_maybe(implemented.then(|| AppMessage::PidShell(Message::Show(screen))));

    PosReport::owned(nav_bounds_id(screen), entry).into()
}

fn rail_entry<'a>(theme: PidTheme, screen: PidScreen, showing: bool) -> Element<'a, AppMessage> {
    let implemented = screen.is_implemented();
    let icon_color = if showing {
        ColorToken::Accent
    } else if implemented {
        ColorToken::TextSecondary
    } else {
        ColorToken::TextMuted
    };
    let entry = button(
        container(crate::ui::icons::tinted(nav_icon(screen), 16.0, move |_| {
            icon_color.color(theme)
        }))
        .width(32)
        .height(32)
        .center_x(32)
        .center_y(32)
        .style(move |_| {
            if showing {
                chip(theme, ColorToken::AccentSoft, None)
            } else {
                container::Style::default()
            }
        }),
    )
    .padding(0)
    .style(bare)
    .on_press_maybe(implemented.then(|| AppMessage::PidShell(Message::Show(screen))));

    PosReport::owned(nav_bounds_id(screen), entry).into()
}

fn navigation<'a>(app: &'a OpenCADStudio, showing: PidScreen) -> Element<'a, AppMessage> {
    let theme = app.pid_shell.theme;
    let rail = app.pid_shell.use_rail(showing);

    if rail {
        let mut entries = column![].spacing(4).align_x(alignment::Horizontal::Center);
        for (_, screens) in nav_groups_for(showing.workspace()) {
            for screen in screens {
                entries = entries.push(rail_entry(theme, screen, screen == showing));
            }
        }
        let mut col = column![entries, Space::new().height(Fill)]
            .width(Fill)
            .align_x(alignment::Horizontal::Center);

        if app.collab.wanted() {
            let status = SyncStatus::of(app);
            let dot = status.dot();
            let sync_dot = PosReport::owned(
                part("sync"),
                container(Space::new())
                    .width(9)
                    .height(9)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(dot.color(theme))),
                        border: Border {
                            radius: 4.5.into(),
                            ..Border::default()
                        },
                        ..container::Style::default()
                    }),
            );
            col = col.push(sync_dot);
        }

        let toggle = PosReport::owned(
            part("nav_toggle"),
            super::style::pid_tooltip(
                theme,
                button(
                    container(crate::ui::icons::tinted(
                        include_bytes!("../../../assets/icons/ui/tri_right.svg"),
                        12.0,
                        move |_| ColorToken::TextMuted.color(theme),
                    ))
                    .width(32)
                    .height(32)
                    .center_x(32)
                    .center_y(32)
                    .style(move |_| chip(theme, ColorToken::BgRaised, Some(ColorToken::Border))),
                )
                .padding(0)
                .style(bare)
                .on_press(AppMessage::PidShell(Message::ToggleNavRail)),
                "展开左侧导航栏 · 查看完整菜单（Ctrl+B）",
                iced::widget::tooltip::Position::Right,
            ),
        );
        col = col.push(toggle);

        return container(col)
            .width(NAV_RAIL_WIDTH)
            .height(Fill)
            .padding([10, 8])
            .style(move |_| panel(theme))
            .into();
    }

    let mut entries = column![].spacing(2);
    for (group, screens) in nav_groups_for(showing.workspace()) {
        entries = entries.push(
            container(
                text(group.title())
                    .size(10)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextMuted.color(theme)),
            )
            .width(Fill)
            .padding(Padding {
                top: 12.0,
                right: 10.0,
                bottom: 6.0,
                left: 10.0,
            }),
        );
        for screen in screens {
            entries = entries.push(nav_entry(theme, screen, screen == showing));
        }
    }

    let mut col = column![entries, Space::new().height(Fill)];
    if app.collab.wanted() {
        let status = SyncStatus::of(app);
        let dot = status.dot();
        let sync = PosReport::owned(
            part("sync"),
            container(
                row![
                    container(Space::new())
                        .width(7)
                        .height(7)
                        .style(move |_| container::Style {
                            background: Some(Background::Color(dot.color(theme))),
                            border: Border {
                                radius: 3.5.into(),
                                ..Border::default()
                            },
                            ..container::Style::default()
                        }),
                    text(status.label())
                        .size(11)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.color(theme)),
                ]
                .spacing(8)
                .align_y(alignment::Vertical::Center),
            )
            .width(Fill)
            .padding(10)
            .style(move |_| chip(theme, ColorToken::BgRaised, None)),
        );
        col = col.push(sync);
    }

    let collapse = PosReport::owned(
        part("nav_toggle"),
        super::style::pid_tooltip(
            theme,
            button(
                container(
                    row![
                        crate::ui::icons::tinted(
                            include_bytes!("../../../assets/icons/ui/tri_left.svg"),
                            12.0,
                            move |_| ColorToken::TextMuted.color(theme),
                        ),
                        text("收起导航")
                            .size(11.5)
                            .font(ui_font(theme, font::Weight::Normal))
                            .color(ColorToken::TextMuted.color(theme)),
                    ]
                    .spacing(8)
                    .align_y(alignment::Vertical::Center),
                )
                .width(Fill)
                .padding([6, 10])
                .style(move |_| chip(theme, ColorToken::BgRaised, Some(ColorToken::Border))),
            )
            .width(Fill)
            .padding(0)
            .style(bare)
            .on_press(AppMessage::PidShell(Message::ToggleNavRail)),
            "收起左侧导航栏 · 释放更大画布（Ctrl+B）",
            iced::widget::tooltip::Position::Right,
        ),
    );
    col = col.push(collapse);

    container(col)
        .width(NAV_WIDTH)
        .height(Fill)
        .padding([12, 8])
        .style(move |_| panel(theme))
        .into()
}

fn status_bar<'a>(app: &'a OpenCADStudio, screen: PidScreen) -> Element<'a, AppMessage> {
    let theme = app.pid_shell.theme;
    let said = move |label: String| {
        text(label)
            .size(10)
            .font(mono_font(theme, font::Weight::Normal))
            .color(ColorToken::TextMuted.color(theme))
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
                        background: Some(Background::Color(dot_tok.color(theme))),
                        border: Border {
                            radius: 3.5.into(),
                            ..Border::default()
                        },
                        ..container::Style::default()
                    }),
                text(pf.label)
                    .size(10)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.color(theme)),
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
                    .color(ColorToken::Danger.color(theme)),
            );
        }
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
        .style(move |_| panel(theme))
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
    container(column![
        PosReport::owned(part("title"), shielded(app, title_bar(app, screen))),
        row![
            PosReport::owned(part("nav"), shielded(app, navigation(app, screen))),
            container(content).width(Fill).height(Fill),
        ]
        .height(Fill),
        PosReport::owned(part("status"), shielded(app, status_bar(app, screen))),
    ])
    .width(Length::Fill)
    .height(Length::Fill)
    .style(move |_| container::Style {
        background: Some(Background::Color(ColorToken::BgApp.color(theme))),
        ..container::Style::default()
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
