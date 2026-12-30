//! S09 全局命令与跨图位号面板（Ctrl K）。

use crate::app::pid_shell::appearance::InterfaceColor;
use iced::widget::{button, column, container, opaque, row, scrollable, text, text_input, Space};
use iced::{alignment, font, Background, Border, Color, Element, Fill, Length, Task};

use super::style::{
    badge, bare_button, icon_tinted, modal_backdrop_style, mono_font, surface_style, ui_font,
};
use super::{export_modal, Message as ShellMessage, PidScreen, PidWorkspace};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::io::pid_convert::{search_pid_entities, OpcSheetInput, PidFindHit, PidFindKind};
use crate::ui::style::pid_tokens::{ColorToken, NumberToken};
use crate::ui::wrap_bar::PosReport;

pub const SEARCH_INPUT_ID: &str = "pid_shell_command_palette_input";

#[derive(Clone, Debug)]
pub struct CommandEntry {
    pub command: &'static str,
    pub desc: &'static str,
    pub shortcut: &'static str,
}

pub const COMMANDS: &[CommandEntry] = &[
    CommandEntry {
        command: "PIDPROMOTE",
        desc: "将当前 DWG/DXF 识别结果升格为可编辑 PID_AUTHOR",
        shortcut: "Alt+P",
    },
    CommandEntry {
        command: "PIDREVIEW",
        desc: "打开识别置信度与重号复核队列",
        shortcut: "Alt+R",
    },
    CommandEntry {
        command: "PIDSAVEPID",
        desc: "运行 gate_save 预检并导出 .pid + publish XML",
        shortcut: "Ctrl+Shift+S",
    },
    CommandEntry {
        command: "PIDCONVERT",
        desc: "批量识别与转换 DWG / DXF / 裸 .pid",
        shortcut: "",
    },
    CommandEntry {
        command: "PIDPLOT",
        desc: "导出当前 .pid 图纸为矢量对照 PDF",
        shortcut: "",
    },
    CommandEntry {
        command: "PIDOPC",
        desc: "跨图页间连接符互逆校核与跳转",
        shortcut: "Alt+O",
    },
    CommandEntry {
        command: "PIDDRC",
        desc: "运行五维设计规则体检（断点/悬空/孤立/缺属性）",
        shortcut: "",
    },
    CommandEntry {
        command: "PIDSPEC",
        desc: "管道等级分界、异径器与 OPC 规格一致性校核",
        shortcut: "",
    },
    CommandEntry {
        command: "PIDTRACE",
        desc: "跨图工艺流路追踪与最短寻径",
        shortcut: "",
    },
    CommandEntry {
        command: "PIDISOLATE",
        desc: "LOTO 能量隔离边界与无阀直连预警",
        shortcut: "",
    },
    CommandEntry {
        command: "PIDDIFF",
        desc: "新旧版次语义差异比对",
        shortcut: "",
    },
    CommandEntry {
        command: "PIDRENUM",
        desc: "多系列复制批量智能重编号",
        shortcut: "",
    },
    CommandEntry {
        command: "PIDBOM",
        desc: "生成同构设备 / 仪表 / 管线材料清册",
        shortcut: "",
    },
    CommandEntry {
        command: "PIDINDEX",
        desc: "生成多图纸总目录与标题栏对账",
        shortcut: "",
    },
    CommandEntry {
        command: "PIDPACKAGE",
        desc: "一键生成全套专业清册与数字化移交打包",
        shortcut: "",
    },
    CommandEntry {
        command: "PIDPARTREQUEST",
        desc: "向工坊申请补库，使用已保存的缺件和同组实例",
        shortcut: "",
    },
    CommandEntry {
        command: "PIDPARTSTATUS",
        desc: "查看补库申请进度与工坊反馈",
        shortcut: "",
    },
    CommandEntry {
        command: "PIDPARTDRAFT",
        desc: "从补库申请打开工坊草稿",
        shortcut: "",
    },
    CommandEntry {
        command: "PIDPARTMARK",
        desc: "选中或取消选中当前补绑实例",
        shortcut: "",
    },
    CommandEntry {
        command: "PIDPARTCLEAR",
        desc: "清空补绑选择",
        shortcut: "",
    },
    CommandEntry {
        command: "PIDPARTPREVIEW",
        desc: "预览获准补绑，未单选时使用当前应用范围",
        shortcut: "",
    },
];

#[derive(Debug, Default)]
pub struct State {
    pub open: bool,
    pub query: String,
    pub cursor: usize,
}

#[derive(Debug, Clone)]
pub enum Message {
    Open,
    Close,
    QueryChanged(String),
    ToggleCommandPrefix,
    MoveCursor(isize),
    Submit,
    JumpHit(usize),
    RunCommand(String),
}

fn send(msg: Message) -> AppMessage {
    AppMessage::PidShell(ShellMessage::CommandPalette(msg))
}

#[derive(Clone, Debug)]
enum PaletteItem {
    Hit(PidFindHit),
    Cmd(&'static CommandEntry),
}

fn collect_hits(app: &OpenCADStudio, query: &str) -> Vec<PidFindHit> {
    let q = query.trim();
    if q.is_empty() || q.starts_with('>') {
        return Vec::new();
    }
    let tab_names: Vec<(usize, String)> = app
        .tabs
        .iter()
        .enumerate()
        .filter(|(_, t)| !t.is_start)
        .map(|(ti, t)| {
            let nm = t
                .current_path
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .map(str::to_string)
                .unwrap_or_else(|| t.tab_title.clone());
            (ti, nm)
        })
        .collect();
    if tab_names.is_empty() {
        return Vec::new();
    }
    let inputs: Vec<OpcSheetInput<'_>> = tab_names
        .iter()
        .map(|(ti, nm)| OpcSheetInput {
            tab_index: *ti,
            fallback_name: nm.as_str(),
            document: &app.tabs[*ti].scene.document,
        })
        .collect();
    let mut hits = search_pid_entities(q, app.active_tab, &inputs);
    hits.truncate(8);
    hits
}

fn collect_commands(query: &str) -> Vec<&'static CommandEntry> {
    let trimmed = query.trim();
    if let Some(rest) = trimmed.strip_prefix('>') {
        let needle = rest.trim().to_ascii_uppercase();
        COMMANDS
            .iter()
            .filter(|c| {
                needle.is_empty()
                    || c.command.contains(&needle)
                    || c.desc.to_ascii_uppercase().contains(&needle)
            })
            .collect()
    } else if trimmed.is_empty() {
        COMMANDS.iter().take(5).collect()
    } else {
        let upper = trimmed.to_ascii_uppercase();
        COMMANDS
            .iter()
            .filter(|c| c.command.contains(&upper))
            .take(4)
            .collect()
    }
}

fn palette_items(app: &OpenCADStudio, query: &str) -> (Vec<PidFindHit>, Vec<&'static CommandEntry>) {
    (collect_hits(app, query), collect_commands(query))
}

fn total_items(hits: &[PidFindHit], cmds: &[&'static CommandEntry]) -> usize {
    hits.len() + cmds.len()
}

fn item_at<'a>(
    hits: &[PidFindHit],
    cmds: &[&'static CommandEntry],
    idx: usize,
) -> Option<PaletteItem> {
    if idx < hits.len() {
        Some(PaletteItem::Hit(hits[idx].clone()))
    } else {
        cmds.get(idx - hits.len()).copied().map(PaletteItem::Cmd)
    }
}

pub(crate) fn update(app: &mut OpenCADStudio, message: Message) -> Task<AppMessage> {
    match message {
        Message::Open => {
            app.pid_shell.command_palette.open = true;
            app.pid_shell.command_palette.cursor = 0;
            iced::widget::operation::focus(iced::widget::Id::new(SEARCH_INPUT_ID))
        }
        Message::Close => {
            app.pid_shell.command_palette.open = false;
            Task::none()
        }
        Message::QueryChanged(val) => {
            app.pid_shell.command_palette.query = val;
            app.pid_shell.command_palette.cursor = 0;
            Task::none()
        }
        Message::ToggleCommandPrefix => {
            let q = app.pid_shell.command_palette.query.trim_start().to_owned();
            app.pid_shell.command_palette.query = if let Some(rest) = q.strip_prefix('>') {
                rest.trim_start().to_owned()
            } else {
                format!("> {q}")
            };
            app.pid_shell.command_palette.cursor = 0;
            iced::widget::operation::focus(iced::widget::Id::new(SEARCH_INPUT_ID))
        }
        Message::MoveCursor(delta) => {
            let (hits, cmds) = palette_items(app, &app.pid_shell.command_palette.query);
            let len = total_items(&hits, &cmds);
            if len == 0 {
                app.pid_shell.command_palette.cursor = 0;
            } else {
                let cur = app.pid_shell.command_palette.cursor.min(len - 1) as isize;
                let next = (cur + delta).rem_euclid(len as isize) as usize;
                app.pid_shell.command_palette.cursor = next;
            }
            Task::none()
        }
        Message::Submit => {
            let query = app.pid_shell.command_palette.query.clone();
            let (hits, cmds) = palette_items(app, &query);
            let len = total_items(&hits, &cmds);
            if len > 0 {
                let idx = app.pid_shell.command_palette.cursor.min(len - 1);
                if let Some(item) = item_at(&hits, &cmds, idx) {
                    return execute_palette_item(app, item);
                }
            }
            if let Some(raw_cmd) = query.trim().strip_prefix('>') {
                let cmd = raw_cmd.trim().to_owned();
                app.pid_shell.command_palette.open = false;
                if !cmd.is_empty() {
                    return run_named_command(app, &cmd);
                }
            }
            Task::none()
        }
        Message::JumpHit(idx) => {
            let hits = collect_hits(app, &app.pid_shell.command_palette.query);
            if let Some(hit) = hits.get(idx).cloned() {
                return execute_palette_item(app, PaletteItem::Hit(hit));
            }
            Task::none()
        }
        Message::RunCommand(cmd) => {
            app.pid_shell.command_palette.open = false;
            run_named_command(app, &cmd)
        }
    }
}

fn execute_palette_item(app: &mut OpenCADStudio, item: PaletteItem) -> Task<AppMessage> {
    app.pid_shell.command_palette.open = false;
    match item {
        PaletteItem::Hit(hit) => jump_to_hit(app, &hit),
        PaletteItem::Cmd(entry) => run_named_command(app, entry.command),
    }
}

pub(crate) fn jump_to_hit(app: &mut OpenCADStudio, hit: &PidFindHit) -> Task<AppMessage> {
    let mut tasks = Vec::new();
    if hit.tab_index < app.tabs.len() && hit.tab_index != app.active_tab {
        tasks.push(app.update(AppMessage::TabSwitch(hit.tab_index)));
        app.active_tab = hit.tab_index;
    }
    if hit.tab_index < app.tabs.len() {
        let tab = &mut app.tabs[hit.tab_index];
        tab.scene.deselect_all();
        if !hit.member_handles.is_empty() {
            tab.scene.select_entities(&hit.member_handles);
        }
        let zoomed = tab.scene.zoom_to_entities(&hit.member_handles);
        if !zoomed {
            let mut cam = tab.scene.camera.borrow_mut();
            let z = cam.target.z;
            cam.target = glam::DVec3::new(hit.x, hit.y, z);
        }
        app.refresh_properties();
    }
    let in_canvas = app
        .pid_shell
        .current()
        .is_some_and(|s| matches!(s, PidScreen::Review | PidScreen::Editor));
    if !in_canvas {
        let target = if app
            .pid_shell
            .current()
            .is_some_and(|s| s.workspace() == PidWorkspace::Edit)
        {
            PidScreen::Editor
        } else {
            PidScreen::Review
        };
        let _ = app.show_pid_screen(target);
    }
    app.command_line.push_info(&format!(
        "PIDFIND: 已定位 {}（{}，图纸 {}）",
        hit.matched_tag, hit.sppid_class, hit.drawing_name
    ));
    Task::batch(tasks)
}

fn run_named_command(app: &mut OpenCADStudio, cmd: &str) -> Task<AppMessage> {
    let upper = cmd.trim().to_ascii_uppercase();
    if upper == "PIDSAVEPID" {
        if app.tabs.get(app.active_tab).is_some_and(|t| !t.is_start) {
            return export_modal::open_for(app, export_modal::ExportScope::SingleTab(app.active_tab));
        }
    } else if upper == "PIDREVIEW" {
        let _ = app.show_pid_screen(PidScreen::Review);
        return Task::none();
    } else if upper == "PIDCONVERT" {
        let _ = app.show_pid_screen(PidScreen::BatchConvert);
        return Task::none();
    }
    use super::mapping::{self, Message as Map};
    let part = match upper.as_str() {
        "PIDPARTREQUEST" => Some(Map::RequestPart),
        "PIDPARTSTATUS" => Some(Map::PartStatus),
        "PIDPARTDRAFT" => Some(Map::DraftPart),
        "PIDPARTMARK" => Some(Map::MarkPart),
        "PIDPARTCLEAR" => Some(Map::ClearParts),
        "PIDPARTPREVIEW" => Some(Map::PreviewParts),
        _ => None,
    };
    if let Some(action) = part {
        if app.pid_shell.current() != Some(PidScreen::LegendMapping) {
            app.show_pid_screen(PidScreen::LegendMapping);
            return Task::none();
        }
        return mapping::update(app, action);
    }
    app.dispatch_command(cmd)
}

pub(crate) fn view(app: &OpenCADStudio) -> Option<Element<'_, AppMessage>> {
    if !app.pid_shell.command_palette.open {
        return None;
    }
    let theme = app.pid_shell.theme;
    let query = &app.pid_shell.command_palette.query;
    let (hits, cmds) = palette_items(app, query);
    let total = total_items(&hits, &cmds);
    let active_cursor = if total == 0 {
        0
    } else {
        app.pid_shell.command_palette.cursor.min(total - 1)
    };
    let radius = NumberToken::RadiusSm.value(theme);
    let md_radius = NumberToken::RadiusMd.value(theme);

    let search_bar = container(
        row![
            icon_tinted(
                include_bytes!("../../../assets/icons/ui/search.svg"),
                16.0,
                theme,
                ColorToken::Accent,
            ),
            text_input("输入位号/管线跨图检索，或输入 > 执行工程命令", query,)
                .id(iced::widget::Id::new(SEARCH_INPUT_ID))
                .size(13)
                .font(ui_font(theme, font::Weight::Normal))
                .padding([4, 6])
                .style(move |general, status| text_input::Style {
                    background: Background::Color(Color::TRANSPARENT),
                    border: Border::default(),
                    placeholder: ColorToken::TextMuted.ui(theme),
                    value: ColorToken::TextPrimary.ui(theme),
                    selection: ColorToken::AccentSoft.ui(theme),
                    ..text_input::default(general, status)
                })
                .on_input(|val| send(Message::QueryChanged(val)))
                .on_submit(send(Message::Submit)),
            button(badge(
                theme,
                "Esc",
                ColorToken::TextSecondary,
                ColorToken::BgRaised,
                true,
            ))
            .padding(0)
            .style(bare_button)
            .on_press(send(Message::Close)),
        ]
        .spacing(10)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([12, 16])
    .style(move |_| container::Style {
        border: Border {
            color: ColorToken::Border.ui(theme),
            width: 1.0,
            radius: 0.0.into(),
        },
        ..container::Style::default()
    });

    let mut body = column![].spacing(6);
    if !query.trim().starts_with('>') {
        body = body.push(
            text("跨标签页对象与管线检索（PIDFIND ALLTABS）")
                .size(11)
                .font(ui_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextMuted.ui(theme)),
        );
        if hits.is_empty() {
            let msg = if query.trim().is_empty() {
                "输入设备/仪表位号或管线号，跨当前已打开图纸实时检索与定位"
            } else {
                "当前已打开图纸中未找到匹配对象或管线"
            };
            body = body.push(
                container(
                    text(msg)
                        .size(12)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextMuted.ui(theme)),
                )
                .padding([8, 10]),
            );
        } else {
            for (idx, hit) in hits.iter().enumerate() {
                let selected = idx == active_cursor;
                let kind_label = match hit.kind {
                    PidFindKind::Pipeline => "管线",
                    PidFindKind::Symbol => "对象",
                };
                let right_hint = match hit.kind {
                    PidFindKind::Pipeline => "全段高亮",
                    PidFindKind::Symbol => "回车跳转定位",
                };
                let row_el = button(
                    container(
                        row![
                            column![
                                text(hit.matched_tag.clone())
                                    .size(13)
                                    .font(mono_font(theme, font::Weight::Semibold))
                                    .color(if selected {
                                        ColorToken::Accent
                                    } else {
                                        ColorToken::TextPrimary
                                    }
                                    .color(theme)),
                                text(format!(
                                    "{kind_label} / {} · {} ({} 图元)",
                                    hit.sppid_class,
                                    hit.drawing_name,
                                    hit.member_handles.len()
                                ))
                                .size(11.5)
                                .font(ui_font(theme, font::Weight::Normal))
                                .color(ColorToken::TextSecondary.ui(theme)),
                            ]
                            .spacing(2),
                            Space::new().width(Fill),
                            text(right_hint)
                                .size(11)
                                .font(ui_font(theme, font::Weight::Normal))
                                .color(ColorToken::TextMuted.ui(theme)),
                        ]
                        .spacing(10)
                        .align_y(alignment::Vertical::Center),
                    )
                    .width(Fill)
                    .padding([8, 12])
                    .style(move |_| {
                        surface_style(
                            theme,
                            if selected {
                                ColorToken::AccentSoft
                            } else {
                                ColorToken::BgPanel
                            },
                            None,
                            radius,
                        )
                    }),
                )
                .width(Fill)
                .padding(0)
                .style(bare_button)
                .on_press(send(Message::JumpHit(idx)));
                body = body.push(row_el);
            }
        }
    }

    if !cmds.is_empty() {
        body = body.push(
            container(
                text("工程命令快捷执行（以 > 开头）")
                    .size(11)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextMuted.ui(theme)),
            )
            .padding(iced::Padding {
                top: 6.0,
                right: 0.0,
                bottom: 0.0,
                left: 0.0,
            }),
        );
        for (c_idx, entry) in cmds.iter().enumerate() {
            let global_idx = hits.len() + c_idx;
            let selected = global_idx == active_cursor;
            let cmd_name = entry.command.to_owned();
            let row_el = button(
                container(
                    row![
                        column![
                            text(format!("> {}", entry.command))
                                .size(12.5)
                                .font(mono_font(theme, font::Weight::Semibold))
                                .color(
                                    if selected {
                                        ColorToken::Accent
                                    } else {
                                        ColorToken::TextPrimary
                                    }
                                    .color(theme)
                                ),
                            text(entry.desc)
                                .size(11.5)
                                .font(ui_font(theme, font::Weight::Normal))
                                .color(ColorToken::TextSecondary.ui(theme)),
                        ]
                        .spacing(2),
                        Space::new().width(Fill),
                        text(entry.shortcut)
                            .size(11)
                            .font(mono_font(theme, font::Weight::Normal))
                            .color(ColorToken::TextMuted.ui(theme)),
                    ]
                    .spacing(10)
                    .align_y(alignment::Vertical::Center),
                )
                .width(Fill)
                .padding([8, 12])
                .style(move |_| {
                    surface_style(
                        theme,
                        if selected {
                            ColorToken::AccentSoft
                        } else {
                            ColorToken::BgPanel
                        },
                        None,
                        radius,
                    )
                }),
            )
            .width(Fill)
            .padding(0)
            .style(bare_button)
            .on_press(send(Message::RunCommand(cmd_name)));
            body = body.push(row_el);
        }
    }

    let results_scroll = scrollable(container(body).width(Fill).padding(12))
        .height(Length::Fixed(380.0))
        .width(Fill);

    let footer = container(
        row![
            text("↑↓ 选择 · Enter 跨图跳转或执行 · Tab 切换 > 命令模式")
                .size(11)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextMuted.ui(theme)),
            Space::new().width(Fill),
            button(
                text("切换 > 命令")
                    .size(11)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::Accent.ui(theme)),
            )
            .padding(0)
            .style(bare_button)
            .on_press(send(Message::ToggleCommandPrefix)),
        ]
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([8, 14])
    .style(move |_| container::Style {
        background: Some(Background::Color(ColorToken::BgRaised.ui(theme))),
        border: Border {
            color: ColorToken::Border.ui(theme),
            width: 1.0,
            radius: 0.0.into(),
        },
        ..container::Style::default()
    });

    let card = container(column![search_bar, results_scroll, footer].width(Fill))
        .width(Length::Fixed(620.0))
        .style(move |_| {
            surface_style(
                theme,
                ColorToken::BgPanel,
                Some(ColorToken::BorderStrong),
                md_radius,
            )
        });

    let backdrop = button(
        container(card)
            .width(Fill)
            .height(Fill)
            .padding(iced::Padding {
                top: 84.0,
                right: 0.0,
                bottom: 40.0,
                left: 0.0,
            })
            .center_x(Fill)
            .align_y(alignment::Vertical::Top),
    )
    .width(Fill)
    .height(Fill)
    .padding(0)
    .style(bare_button)
    .on_press(send(Message::Close));

    let overlay = container(backdrop)
        .width(Fill)
        .height(Fill)
        .style(move |_| modal_backdrop_style(theme));

    Some(PosReport::owned("PID_SHELL:command_palette".to_owned(), opaque(overlay)).into())
}
