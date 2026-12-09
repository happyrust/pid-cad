//! 第三工作区「标准与模板」· 图框与标题栏模板编辑器（A03）。
//! 支持标准图幅（A0–A3）预览与标题栏字段绑定，保存后热同步至 `E01b` 新建图纸与 `S04` 图签校验。

use iced::widget::{
    button, checkbox, column, container, row, scrollable, text, text_input, tooltip::Position,
    Space,
};
use iced::{alignment, font, Element, Fill, Length, Task};

use super::style::{
    action_button, badge, bare_button, card_style, input_style, panel_style, pid_tooltip,
    surface_style, ui_font, ButtonTone,
};
use super::{Message as ShellMessage, PidScreen, ViewFn};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::ui::style::pid_tokens::{ColorToken, NumberToken};
use crate::ui::wrap_bar::PosReport;

pub const SIZE_OPTIONS: [(&str, &str, &str); 4] = [
    ("A0", "1189 × 841 mm", "超大型装置总图"),
    ("A1", "841 × 594 mm", "标准工艺流程图（推荐）"),
    ("A2", "594 × 420 mm", "单元设备/局部流程"),
    ("A3", "420 × 297 mm", "辅助详图/控制回路"),
];

#[derive(Debug)]
pub struct State {
    pub selected_size: &'static str,
    pub default_dwg_no: String,
    pub default_dwg_title: String,
    pub default_revision: String,
    pub default_unit_code: String,
    pub default_pipe_spec: String,
    pub show_safe_margin: bool,
    pub notice: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            selected_size: "A1",
            default_dwg_no: "PID-1001".to_owned(),
            default_dwg_title: "主工艺流程图".to_owned(),
            default_revision: "Rev.A".to_owned(),
            default_unit_code: "U-100".to_owned(),
            default_pipe_spec: "A1A".to_owned(),
            show_safe_margin: true,
            notice: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    SelectSize(&'static str),
    DwgNoChanged(String),
    DwgTitleChanged(String),
    RevisionChanged(String),
    UnitCodeChanged(String),
    PipeSpecChanged(String),
    ToggleSafeMargin(bool),
    SaveAndSync,
    GoToEditor,
}

fn send(msg: Message) -> AppMessage {
    AppMessage::PidShell(ShellMessage::AssetFrames(msg))
}

pub(crate) const VIEW: Option<ViewFn> = Some(view);

pub(crate) fn update(app: &mut OpenCADStudio, message: Message) -> Task<AppMessage> {
    match message {
        Message::SelectSize(sz) => {
            app.pid_shell.asset_frames.selected_size = sz;
            app.pid_shell.asset_frames.notice = None;
            Task::none()
        }
        Message::DwgNoChanged(v) => {
            app.pid_shell.asset_frames.default_dwg_no = v;
            Task::none()
        }
        Message::DwgTitleChanged(v) => {
            app.pid_shell.asset_frames.default_dwg_title = v;
            Task::none()
        }
        Message::RevisionChanged(v) => {
            app.pid_shell.asset_frames.default_revision = v;
            Task::none()
        }
        Message::UnitCodeChanged(v) => {
            app.pid_shell.asset_frames.default_unit_code = v;
            Task::none()
        }
        Message::PipeSpecChanged(v) => {
            app.pid_shell.asset_frames.default_pipe_spec = v;
            Task::none()
        }
        Message::ToggleSafeMargin(on) => {
            app.pid_shell.asset_frames.show_safe_margin = on;
            Task::none()
        }
        Message::SaveAndSync => {
            let st = &app.pid_shell.asset_frames;
            let sz = st.selected_size;
            let dwg_no = st.default_dwg_no.trim().to_owned();
            let dwg_title = st.default_dwg_title.trim().to_owned();
            let rev = st.default_revision.trim().to_owned();
            let unit = st.default_unit_code.trim().to_owned();
            let pipe_spec = st.default_pipe_spec.trim().to_owned();

            // 同步给 E01b 新建标准图纸弹窗默认项
            app.pid_shell.editor.template_size = sz;
            if !dwg_no.is_empty() {
                app.pid_shell.editor.template_dwg_no = dwg_no.clone();
            }
            if !dwg_title.is_empty() {
                app.pid_shell.editor.template_dwg_title = dwg_title.clone();
            }

            // 若当前存在打开的非起始页图纸，将模板标题栏写入图内覆盖记录
            let ti = app.active_tab;
            if ti < app.tabs.len() && !app.tabs[ti].is_start {
                let ov = super::review::TitleBlockOverride {
                    drawing_number: dwg_no,
                    drawing_title: dwg_title,
                    revision: rev,
                    unit_code: unit,
                    seed_template: sz.to_owned(),
                    main_pipe_spec: pipe_spec,
                };
                super::review::store_title_block_override(&mut app.tabs[ti].scene.document, &ov);
                app.tabs[ti].dirty = true;
            }

            app.pid_shell.asset_frames.notice = Some(format!(
                "已保存 {sz} 图框与标题栏模板，并热同步至新建图纸弹窗与图签核对。"
            ));
            app.command_line
                .push_output(&format!("已同步 {sz} 标准图框与标题栏默认绑定模板。"));
            Task::none()
        }
        Message::GoToEditor => {
            let _ = app.show_pid_screen(PidScreen::Editor);
            Task::none()
        }
    }
}

pub(crate) fn view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let st = &app.pid_shell.asset_frames;
    let radius = NumberToken::RadiusSm.value(theme);

    let header = container(
        row![
            column![
                text("图框与标题栏")
                    .size(18)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.color(theme)),
                text("标准图幅预设、有效绘图安全区与标题栏字段映射模板")
                    .size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.color(theme)),
            ]
            .spacing(3),
            Space::new().width(Fill),
            pid_tooltip(
                theme,
                action_button(
                    theme,
                    "返回编辑器",
                    Some(include_bytes!("../../../assets/icons/ui/arrow_long_right.svg")),
                    ButtonTone::Secondary,
                    Some(send(Message::GoToEditor)),
                ),
                "返回绘图编辑器主画布",
                Position::Bottom,
            ),
            pid_tooltip(
                theme,
                action_button(
                    theme,
                    "保存并同步模板",
                    Some(include_bytes!("../../../assets/icons/ui/save.svg")),
                    ButtonTone::Primary,
                    Some(send(Message::SaveAndSync)),
                ),
                "保存标准图幅与标题栏绑定并实时同步至新建图纸弹窗",
                Position::Bottom,
            ),
        ]
        .spacing(12)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([14, 24])
    .style(move |_| panel_style(theme));

    let mut size_row = row![].spacing(10);
    for (sz, dims, desc) in SIZE_OPTIONS {
        let active = st.selected_size == sz;
        size_row = size_row.push(
            button(
                container(
                    column![
                        row![
                            text(sz)
                                .size(14)
                                .font(ui_font(theme, font::Weight::Semibold))
                                .color(if active {
                                    ColorToken::Accent
                                } else {
                                    ColorToken::TextPrimary
                                }
                                .color(theme)),
                            Space::new().width(Fill),
                            if active {
                                badge(
                                    theme,
                                    "当前默认",
                                    ColorToken::Accent,
                                    ColorToken::AccentSoft,
                                    false,
                                )
                            } else {
                                badge(
                                    theme,
                                    "可选",
                                    ColorToken::TextMuted,
                                    ColorToken::BgRaised,
                                    false,
                                )
                            },
                        ]
                        .align_y(alignment::Vertical::Center),
                        text(dims)
                            .size(11.5)
                            .font(ui_font(theme, font::Weight::Medium))
                            .color(ColorToken::TextSecondary.color(theme)),
                        text(desc)
                            .size(11)
                            .font(ui_font(theme, font::Weight::Normal))
                            .color(ColorToken::TextMuted.color(theme)),
                    ]
                    .spacing(4),
                )
                .width(Fill)
                .padding([12, 14])
                .style(move |_| {
                    card_style(
                        theme,
                        if active {
                            ColorToken::AccentSoft
                        } else {
                            ColorToken::BgPanel
                        },
                        if active {
                            ColorToken::Accent
                        } else {
                            ColorToken::Border
                        },
                    )
                }),
            )
            .width(Fill)
            .padding(0)
            .style(bare_button)
            .on_press(send(Message::SelectSize(sz))),
        );
    }

    let safe_hint = if st.show_safe_margin {
        "安全绘图区留白：上 25mm / 下 25mm / 左装订 25mm / 右 10mm"
    } else {
        "安全绘图区辅助框已隐藏（仅展示净图框外轮廓）"
    };

    let title_preview = container(
        column![
            row![
                text(format!("{} 标准图幅与标题栏预览", st.selected_size))
                    .size(13)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.color(theme)),
                Space::new().width(Fill),
                badge(
                    theme,
                    if st.show_safe_margin {
                        "已开启安全区标线"
                    } else {
                        "仅外框"
                    },
                    ColorToken::TextSecondary,
                    ColorToken::BgRaised,
                    false,
                ),
            ]
            .align_y(alignment::Vertical::Center),
            container(
                column![
                    text(safe_hint)
                        .size(11)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextMuted.color(theme)),
                    Space::new().height(Fill),
                    row![
                        Space::new().width(Fill),
                        container(
                            column![
                                row![
                                    text("图号")
                                        .size(11)
                                        .font(ui_font(theme, font::Weight::Medium))
                                        .color(ColorToken::TextMuted.color(theme))
                                        .width(Length::Fixed(52.0)),
                                    text(st.default_dwg_no.trim())
                                        .size(12)
                                        .font(ui_font(theme, font::Weight::Semibold))
                                        .color(ColorToken::TextPrimary.color(theme)),
                                ],
                                row![
                                    text("图名")
                                        .size(11)
                                        .font(ui_font(theme, font::Weight::Medium))
                                        .color(ColorToken::TextMuted.color(theme))
                                        .width(Length::Fixed(52.0)),
                                    text(st.default_dwg_title.trim())
                                        .size(12)
                                        .font(ui_font(theme, font::Weight::Semibold))
                                        .color(ColorToken::TextPrimary.color(theme)),
                                ],
                                row![
                                    text(format!(
                                        "版次 {} · 工段 {} · 等级 {}",
                                        st.default_revision.trim(),
                                        st.default_unit_code.trim(),
                                        st.default_pipe_spec.trim()
                                    ))
                                    .size(11)
                                    .font(ui_font(theme, font::Weight::Normal))
                                    .color(ColorToken::TextSecondary.color(theme)),
                                ],
                            ]
                            .spacing(6),
                        )
                        .width(Length::Fixed(320.0))
                        .padding(12)
                        .style(move |_| {
                            card_style(theme, ColorToken::BgPanel, ColorToken::BorderStrong)
                        }),
                    ],
                ]
                .spacing(10),
            )
            .width(Fill)
            .height(Length::Fixed(240.0))
            .padding(16)
            .style(move |_| {
                card_style(
                    theme,
                    ColorToken::BgCanvas,
                    if st.show_safe_margin {
                        ColorToken::Accent
                    } else {
                        ColorToken::BorderStrong
                    },
                )
            }),
        ]
        .spacing(12),
    )
    .width(Fill)
    .padding(18)
    .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border));

    let left_col = if let Some(ref msg) = st.notice {
        column![
            container(
                text(msg)
                    .size(12)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::Success.color(theme)),
            )
            .width(Fill)
            .padding([10, 14])
            .style(move |_| card_style(theme, ColorToken::SuccessSoft, ColorToken::Success)),
            size_row,
            title_preview,
        ]
    } else {
        column![size_row, title_preview]
    }
    .spacing(16)
    .width(Fill);

    let field_box = |label: &'static str, value: &str, on_change: fn(String) -> Message| {
        column![
            text(label)
                .size(11.5)
                .font(ui_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextSecondary.color(theme)),
            text_input("", value)
                .size(12)
                .padding([7, 10])
                .style(move |general, status| input_style(theme, general, status))
                .on_input(move |v| send(on_change(v))),
        ]
        .spacing(4)
    };

    let inspector = container(
        scrollable(
            column![
                text("标题栏元数据绑定")
                    .size(14)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.color(theme)),
                text("保存后自动同步给「新建标准图纸」弹窗及图签属性核对")
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextMuted.color(theme)),
                field_box("默认图号", &st.default_dwg_no, Message::DwgNoChanged),
                field_box("默认图名", &st.default_dwg_title, Message::DwgTitleChanged),
                field_box("默认版次", &st.default_revision, Message::RevisionChanged),
                field_box("默认工段", &st.default_unit_code, Message::UnitCodeChanged),
                field_box("主管道等级", &st.default_pipe_spec, Message::PipeSpecChanged),
                checkbox(st.show_safe_margin)
                    .label("显示安全绘图区边界虚线框")
                    .size(14)
                    .text_size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .on_toggle(|v| send(Message::ToggleSafeMargin(v))),
                container(
                    text("提示：所有模板字段均使用工程标准命名，保存后即刻生效。")
                        .size(11)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.color(theme)),
                )
                .width(Fill)
                .padding(10)
                .style(move |_| surface_style(theme, ColorToken::BgRaised, Some(ColorToken::Border), radius)),
            ]
            .spacing(12)
            .padding(18),
        )
        .height(Fill),
    )
    .width(Length::Fixed(292.0))
    .height(Fill)
    .style(move |_| panel_style(theme));

    PosReport::owned(
        "PID_ASSETS:frames".to_owned(),
        column![
            header,
            row![
                container(scrollable(left_col).height(Fill))
                    .width(Fill)
                    .height(Fill)
                    .padding(24),
                inspector,
            ]
            .width(Fill)
            .height(Fill),
        ]
        .width(Fill)
        .height(Fill),
    )
    .into()
}
