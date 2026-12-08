//! 阶段一 v2 界面公共样式原语：全部读取 `pid_tokens` 与 `pid_fonts`，无硬编码色值。

use std::time::Duration;

use iced::widget::{button, container, row, text, text_input, tooltip};
use iced::{alignment, font, Background, Border, Color, Element, Font, Padding};

use crate::app::Message as AppMessage;
use crate::ui::style::pid_fonts;
use crate::ui::style::pid_tokens::{ColorToken, NumberToken, PidTheme};

pub fn ui_font(theme: PidTheme, weight: font::Weight) -> Font {
    pid_fonts::ui(theme, weight)
}

pub fn mono_font(theme: PidTheme, weight: font::Weight) -> Font {
    pid_fonts::mono(theme, weight)
}

pub fn icon_tinted<'a>(
    bytes: &'static [u8],
    size: f32,
    theme: PidTheme,
    tint: ColorToken,
) -> Element<'a, AppMessage> {
    crate::ui::icons::tinted(bytes, size, move |_| tint.color(theme))
}

/// 统一 400ms 悬浮提示气泡（Wave 0 规范：深对比底，短句，含快捷键说明）。
pub fn pid_tooltip<'a>(
    theme: PidTheme,
    content: impl Into<Element<'a, AppMessage>>,
    tip: impl Into<String>,
    position: tooltip::Position,
) -> Element<'a, AppMessage> {
    let radius = NumberToken::RadiusSm.value(theme);
    tooltip(
        content,
        container(
            text(tip.into())
                .size(11)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::BgPanel.color(theme)),
        )
        .padding([5, 9])
        .style(move |_| {
            surface_style(
                theme,
                ColorToken::TextPrimary,
                Some(ColorToken::BorderStrong),
                radius,
            )
        }),
        position,
    )
    .delay(Duration::from_millis(400))
    .gap(6)
    .into()
}

/// 强制携带 400ms 悬浮提示的纯图标按钮原语（从类型约束上杜绝无 Tooltip 的纯图标按钮）。
#[allow(dead_code)]
pub fn icon_action<'a>(
    theme: PidTheme,
    icon_bytes: &'static [u8],
    size: f32,
    tint: ColorToken,
    tip: impl Into<String>,
    position: tooltip::Position,
    on_press: Option<AppMessage>,
) -> Element<'a, AppMessage> {
    let radius = NumberToken::RadiusSm.value(theme);
    let enabled = on_press.is_some();
    let fg = if enabled { tint } else { ColorToken::TextMuted };
    let inner = container(icon_tinted(icon_bytes, size, theme, fg))
        .width(28)
        .height(28)
        .center_x(28)
        .center_y(28)
        .style(move |_| surface_style(theme, ColorToken::BgRaised, Some(ColorToken::Border), radius));
    let btn = button(inner)
        .padding(0)
        .style(bare_button)
        .on_press_maybe(on_press);
    pid_tooltip(theme, btn, tip, position)
}

pub fn panel_style(theme: PidTheme) -> container::Style {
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

pub fn surface_style(
    theme: PidTheme,
    fill: ColorToken,
    stroke: Option<ColorToken>,
    radius: f32,
) -> container::Style {
    container::Style {
        background: Some(Background::Color(fill.color(theme))),
        border: Border {
            color: stroke.map_or(Color::TRANSPARENT, |s| s.color(theme)),
            width: if stroke.is_some() { 1.0 } else { 0.0 },
            radius: radius.into(),
        },
        ..container::Style::default()
    }
}

pub fn card_style(theme: PidTheme, fill: ColorToken, stroke: ColorToken) -> container::Style {
    surface_style(theme, fill, Some(stroke), NumberToken::RadiusMd.value(theme))
}

pub fn chip_style(
    theme: PidTheme,
    fill: ColorToken,
    stroke: Option<ColorToken>,
) -> container::Style {
    surface_style(theme, fill, stroke, NumberToken::RadiusSm.value(theme))
}

pub fn modal_backdrop_style(theme: PidTheme) -> container::Style {
    container::Style {
        background: Some(Background::Color(ColorToken::Overlay.color(theme))),
        ..container::Style::default()
    }
}

pub fn bare_button(_theme: &iced::Theme, _status: button::Status) -> button::Style {
    button::Style {
        background: None,
        border: Border::default(),
        shadow: iced::Shadow::default(),
        snap: false,
        ..button::Style::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonTone {
    Primary,
    Secondary,
    Danger,
    Subtle,
}

pub fn action_button<'a>(
    theme: PidTheme,
    label: impl Into<String>,
    icon_bytes: Option<&'static [u8]>,
    tone: ButtonTone,
    on_press: Option<AppMessage>,
) -> Element<'a, AppMessage> {
    let label = label.into();
    let enabled = on_press.is_some();
    let (bg, hover_bg, fg, stroke, weight) = if !enabled {
        (
            ColorToken::BgRaised,
            ColorToken::BgRaised,
            ColorToken::TextMuted,
            ColorToken::Border,
            font::Weight::Medium,
        )
    } else {
        match tone {
            ButtonTone::Primary => (
                ColorToken::Accent,
                ColorToken::Accent,
                ColorToken::TextOnAccent,
                ColorToken::Accent,
                font::Weight::Semibold,
            ),
            ButtonTone::Secondary => (
                ColorToken::BgRaised,
                ColorToken::BgHover,
                ColorToken::TextPrimary,
                ColorToken::BorderStrong,
                font::Weight::Medium,
            ),
            ButtonTone::Danger => (
                ColorToken::Danger,
                ColorToken::Danger,
                ColorToken::TextOnDanger,
                ColorToken::Danger,
                font::Weight::Semibold,
            ),
            ButtonTone::Subtle => (
                ColorToken::BgPanel,
                ColorToken::BgHover,
                ColorToken::TextSecondary,
                ColorToken::Border,
                font::Weight::Normal,
            ),
        }
    };
    let radius = NumberToken::RadiusSm.value(theme);
    let mut inner = row![].spacing(6).align_y(alignment::Vertical::Center);
    if let Some(bytes) = icon_bytes {
        inner = inner.push(icon_tinted(bytes, 14.0, theme, fg));
    }
    inner = inner.push(
        text(label)
            .size(12)
            .font(ui_font(theme, weight))
            .color(fg.color(theme)),
    );
    let mut btn = button(inner)
        .padding(Padding::from([6, 12]))
        .style(move |_, status| {
            let fill = match status {
                button::Status::Hovered | button::Status::Pressed if enabled => {
                    hover_bg.color(theme)
                }
                _ => bg.color(theme),
            };
            button::Style {
                background: Some(Background::Color(fill)),
                text_color: fg.color(theme),
                border: Border {
                    color: stroke.color(theme),
                    width: 1.0,
                    radius: radius.into(),
                },
                shadow: iced::Shadow::default(),
                snap: false,
            }
        });
    if let Some(msg) = on_press {
        btn = btn.on_press(msg);
    }
    btn.into()
}

pub fn badge<'a>(
    theme: PidTheme,
    label: impl Into<String>,
    fg: ColorToken,
    bg: ColorToken,
    mono: bool,
) -> Element<'a, AppMessage> {
    let radius = NumberToken::RadiusSm.value(theme);
    let f = if mono {
        mono_font(theme, font::Weight::Semibold)
    } else {
        ui_font(theme, font::Weight::Medium)
    };
    container(
        text(label.into())
            .size(11)
            .font(f)
            .color(fg.color(theme)),
    )
    .padding([3, 8])
    .style(move |_| surface_style(theme, bg, None, radius))
    .into()
}

pub fn input_style(theme: PidTheme, general: &iced::Theme, status: text_input::Status) -> text_input::Style {
    let radius = NumberToken::RadiusSm.value(theme);
    let border_color = match status {
        text_input::Status::Focused { .. } => ColorToken::Accent,
        _ => ColorToken::BorderControl,
    };
    text_input::Style {
        background: Background::Color(ColorToken::BgInput.color(theme)),
        border: Border {
            color: border_color.color(theme),
            width: 1.0,
            radius: radius.into(),
        },
        placeholder: ColorToken::TextMuted.color(theme),
        value: ColorToken::TextPrimary.color(theme),
        selection: ColorToken::AccentSoft.color(theme),
        ..text_input::default(general, status)
    }
}

pub fn kpi_card<'a>(
    theme: PidTheme,
    label: &'static str,
    value: String,
    sub: String,
    value_color: ColorToken,
) -> Element<'a, AppMessage> {
    let radius = NumberToken::RadiusMd.value(theme);
    container(
        iced::widget::column![
            text(label)
                .size(12)
                .font(ui_font(theme, font::Weight::Medium))
                .color(ColorToken::TextSecondary.color(theme)),
            text(value)
                .size(24)
                .font(mono_font(theme, font::Weight::Bold))
                .color(value_color.color(theme)),
            text(sub)
                .size(11)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextMuted.color(theme)),
        ]
        .spacing(6),
    )
    .width(iced::Fill)
    .padding([14, 16])
    .style(move |_| surface_style(theme, ColorToken::BgPanel, Some(ColorToken::Border), radius))
    .into()
}
