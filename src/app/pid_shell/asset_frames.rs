//! 第三工作区「标准与模板」· 图框与标题栏模板编辑器（A03）。
//! 支持标准图幅（A0–A3）预览与标题栏字段绑定，保存后热同步至 `E01b` 新建图纸与 `S04` 图签校验。

use crate::app::pid_shell::appearance::InterfaceColor;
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
    pub(super) applied_margin: bool,
    pub notice: Option<String>,
    pub(super) error: Option<String>,
    file: super::local_settings::LocalFile,
    applied: Option<super::review::TitleBlockOverride>,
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
            applied_margin: true,
            notice: None,
            error: None,
            file: Default::default(),
            applied: None,
        }
    }
}


#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct FrameProfile {
    size: String,
    drawing_number: String,
    drawing_title: String,
    revision: String,
    unit_code: String,
    main_pipe_spec: String,
    show_safe_margin: bool,
}

impl FrameProfile {
    fn size_key(&self) -> Result<&'static str, String> {
        SIZE_OPTIONS.iter().map(|(key, _, _)| *key)
            .find(|key| *key == self.size).ok_or_else(|| format!("不支持图幅“{}”；请选择 A0 至 A3。", self.size))
    }

    fn title(&self) -> super::review::TitleBlockOverride {
        super::review::TitleBlockOverride {
            drawing_number: self.drawing_number.clone(),
            drawing_title: self.drawing_title.clone(),
            revision: self.revision.clone(),
            unit_code: self.unit_code.clone(),
            seed_template: self.size.clone(),
            main_pipe_spec: self.main_pipe_spec.clone(),
        }
    }
}

impl super::local_settings::Profile for FrameProfile {
    const FILENAME: &'static str = "frame-template.json";
    fn validate(&self) -> Result<(), String> {
        self.size_key().map(|_| ())
    }
}

impl State {
    fn draft(&self) -> FrameProfile {
        FrameProfile {
            size: self.selected_size.to_owned(),
            drawing_number: self.default_dwg_no.trim().to_owned(),
            drawing_title: self.default_dwg_title.trim().to_owned(),
            revision: self.default_revision.trim().to_owned(),
            unit_code: self.default_unit_code.trim().to_owned(),
            main_pipe_spec: self.default_pipe_spec.trim().to_owned(),
            show_safe_margin: self.show_safe_margin,
        }
    }

    fn install(&mut self, frame: FrameProfile, editor: &mut super::editor::State) {
        // The schema only admits the four supported sizes on both save and load.
        self.selected_size = frame.size_key().expect("validated frame size");
        self.default_dwg_no.clone_from(&frame.drawing_number);
        self.default_dwg_title.clone_from(&frame.drawing_title);
        self.default_revision.clone_from(&frame.revision);
        self.default_unit_code.clone_from(&frame.unit_code);
        self.default_pipe_spec.clone_from(&frame.main_pipe_spec);
        self.show_safe_margin = frame.show_safe_margin;
        self.applied_margin = frame.show_safe_margin;
        editor.template_size = self.selected_size;
        editor.template_dwg_no.clone_from(&frame.drawing_number);
        editor.template_dwg_title.clone_from(&frame.drawing_title);
        self.applied = Some(frame.title());
    }

    pub(super) fn restore(&mut self, dir: Option<&std::path::Path>, editor: &mut super::editor::State) {
        let (file, result) = super::local_settings::LocalFile::open::<FrameProfile>(dir);
        self.file = file;
        match result {
            Ok(Some(frame)) => self.install(frame, editor),
            Ok(None) => {}
            Err(error) => self.error = Some(error),
        }
    }

    // An unsaved form is a draft, never metadata for a new drawing.
    pub(super) fn applied_title(&self) -> super::review::TitleBlockOverride {
        self.applied.clone().unwrap_or_default()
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
            let frame = app.pid_shell.asset_frames.draft();
            if let Err(error) = app.pid_shell.asset_frames.file.save(&frame) {
                let st = &mut app.pid_shell.asset_frames;
                st.notice = None;
                st.error = Some(error);
                return Task::none();
            }
            let sz = app.pid_shell.asset_frames.selected_size;
            let title = frame.title();
            app.pid_shell.asset_frames.install(frame, &mut app.pid_shell.editor);
            // Saving a *local* default is allowed in read-only mode; modifying the drawing is not.
            let writable = super::editor::writable(app);
            let tab = app.tabs.get_mut(app.active_tab).filter(|t| !t.is_start);
            let note = match tab {
                Some(tab) if writable => {
                    super::review::store_title_block_override(&mut tab.scene.document, &title);
                    tab.dirty = true;
                    "当前图纸的图签也已更新。"
                }
                Some(_) => "当前图纸只读，图签未修改。",
                None => "未修改现有图纸。",
            };
            let st = &mut app.pid_shell.asset_frames;
            st.error = None;
            st.notice = Some(format!("已保存 {sz} 图框与标题栏模板；新建图纸将使用此模板。{note}"));
            app.command_line.push_output(&format!("已同步 {sz} 标准图框与标题栏默认绑定模板。"));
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
                    .size(23)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.ui(theme)),
                text("标准图幅预设、有效绘图安全区与标题栏字段映射模板")
                    .size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.ui(theme)),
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
    .padding([8, 16]);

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
                            .color(ColorToken::TextSecondary.ui(theme)),
                        text(desc)
                            .size(11)
                            .font(ui_font(theme, font::Weight::Normal))
                            .color(ColorToken::TextMuted.ui(theme)),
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
                    .color(ColorToken::TextPrimary.ui(theme)),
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
                        .color(ColorToken::TextMuted.ui(theme)),
                    Space::new().height(Fill),
                    row![
                        Space::new().width(Fill),
                        container(
                            column![
                                row![
                                    text("图号")
                                        .size(11)
                                        .font(ui_font(theme, font::Weight::Medium))
                                        .color(ColorToken::TextMuted.ui(theme))
                                        .width(Length::Fixed(52.0)),
                                    text(st.default_dwg_no.trim())
                                        .size(12)
                                        .font(ui_font(theme, font::Weight::Semibold))
                                        .color(ColorToken::TextPrimary.ui(theme)),
                                ],
                                row![
                                    text("图名")
                                        .size(11)
                                        .font(ui_font(theme, font::Weight::Medium))
                                        .color(ColorToken::TextMuted.ui(theme))
                                        .width(Length::Fixed(52.0)),
                                    text(st.default_dwg_title.trim())
                                        .size(12)
                                        .font(ui_font(theme, font::Weight::Semibold))
                                        .color(ColorToken::TextPrimary.ui(theme)),
                                ],
                                row![text(format!(
                                    "版次 {} · 工段 {} · 等级 {}",
                                    st.default_revision.trim(),
                                    st.default_unit_code.trim(),
                                    st.default_pipe_spec.trim()
                                ))
                                .size(11)
                                .font(ui_font(theme, font::Weight::Normal))
                                .color(ColorToken::TextSecondary.ui(theme)),],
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

    let feedback = st.error.as_ref()
        .map(|msg| (msg, ColorToken::Danger, ColorToken::DangerSoft))
        .or_else(|| st.notice.as_ref().map(|msg| (msg, ColorToken::Success, ColorToken::SuccessSoft)));
    let left_col = if let Some((msg, ink, fill)) = feedback {
        column![
            container(
                text(msg)
                    .size(12)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ink.color(theme)),
            )
            .width(Fill)
            .padding([10, 14])
            .style(move |_| card_style(theme, fill, ink)),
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
                .color(ColorToken::TextSecondary.ui(theme)),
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
                    .color(ColorToken::TextPrimary.ui(theme)),
                text("保存后自动同步给「新建标准图纸」弹窗及图签属性核对")
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextMuted.ui(theme)),
                field_box("默认图号", &st.default_dwg_no, Message::DwgNoChanged),
                field_box("默认图名", &st.default_dwg_title, Message::DwgTitleChanged),
                field_box("默认版次", &st.default_revision, Message::RevisionChanged),
                field_box("默认工段", &st.default_unit_code, Message::UnitCodeChanged),
                field_box(
                    "主管道等级",
                    &st.default_pipe_spec,
                    Message::PipeSpecChanged
                ),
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
                        .color(ColorToken::TextSecondary.ui(theme)),
                )
                .width(Fill)
                .padding(10)
                .style(move |_| surface_style(
                    theme,
                    ColorToken::BgRaised,
                    Some(ColorToken::Border),
                    radius
                )),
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
