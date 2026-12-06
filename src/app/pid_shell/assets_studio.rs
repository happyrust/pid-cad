//! 第三工作区「标准与模板」· 元件库与建库目录（A01）。
//! 展示仓库真实 `SymbolLibrary`（`app.pid_symbols`）中的分类、矢量预览、端口数量与插入到画布入口。

use iced::widget::{button, column, container, row, scrollable, text, text_input, Space};
use iced::{alignment, font, Element, Fill, Length, Task};

use super::style::{
    action_button, badge, bare_button, card_style, input_style, mono_font, panel_style,
    surface_style, ui_font, ButtonTone,
};
use super::{Message as ShellMessage, PidScreen};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::pid::symbols::{block_name, SymbolCategory, SymbolDefinition};
use crate::ui::style::pid_tokens::{ColorToken, NumberToken};
use crate::ui::window::pid_palette::{symbol_icon, PidPaletteMsg};
use crate::ui::wrap_bar::PosReport;

#[derive(Debug, Default)]
pub struct State {
    pub query: String,
    pub selected_category: Option<String>,
    pub selected_symbol: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    QueryChanged(String),
    SelectCategory(Option<String>),
    SelectSymbol(String),
    InsertIntoEditor(String),
    GoToEditor,
}

fn send(msg: Message) -> AppMessage {
    AppMessage::PidShell(ShellMessage::AssetsStudio(msg))
}

pub fn update(app: &mut OpenCADStudio, message: Message) -> Task<AppMessage> {
    match message {
        Message::QueryChanged(q) => {
            app.pid_shell.assets_studio.query = q;
            Task::none()
        }
        Message::SelectCategory(cat) => {
            app.pid_shell.assets_studio.selected_category = cat;
            Task::none()
        }
        Message::SelectSymbol(block) => {
            app.pid_shell.assets_studio.selected_symbol = Some(block);
            Task::none()
        }
        Message::InsertIntoEditor(block) => {
            let _ = app.show_pid_screen(PidScreen::Editor);
            app.update(AppMessage::PidPalette(PidPaletteMsg::Insert(block)))
        }
        Message::GoToEditor => {
            let _ = app.show_pid_screen(PidScreen::Editor);
            Task::none()
        }
    }
}

pub(crate) fn view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let radius = NumberToken::RadiusSm.value(theme);
    let st = &app.pid_shell.assets_studio;
    let categories = app.pid_symbols.categories();
    let total_symbols: usize = categories.iter().map(|c| c.symbols.len()).sum();

    let header = container(
        row![
            column![
                text("元件库与建库")
                    .size(18)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.color(theme)),
                text(format!(
                    "标准图元库 · 共 {} 个分类 / {total_symbols} 个可用符号",
                    categories.len()
                ))
                .size(12)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextSecondary.color(theme)),
            ]
            .spacing(3),
            Space::new().width(Fill),
            action_button(
                theme,
                "返回编辑器",
                Some(include_bytes!("../../../assets/icons/ui/arrow_long_right.svg")),
                ButtonTone::Subtle,
                Some(send(Message::GoToEditor)),
            ),
        ]
        .spacing(12)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([14, 24])
    .style(move |_| panel_style(theme));

    let q = st.query.trim().to_ascii_lowercase();
    let mut flat_items: Vec<(&SymbolCategory, &SymbolDefinition, String)> = Vec::new();
    for cat in categories {
        if let Some(ref sel_cat) = st.selected_category {
            if &cat.id != sel_cat {
                continue;
            }
        }
        for sym in &cat.symbols {
            let blk = block_name(&cat.id, &sym.id);
            if q.is_empty()
                || sym.label.to_ascii_lowercase().contains(&q)
                || sym.id.to_ascii_lowercase().contains(&q)
                || blk.to_ascii_lowercase().contains(&q)
                || cat.label.to_ascii_lowercase().contains(&q)
            {
                flat_items.push((cat, sym, blk));
            }
        }
    }

    let selected = st
        .selected_symbol
        .as_ref()
        .and_then(|sel| flat_items.iter().find(|(_, _, blk)| blk == sel))
        .or_else(|| flat_items.first());

    // 左侧 320px 目录树与筛选列表
    let mut filter_chips = row![
        button(badge(
            theme,
            format!("全部 {total_symbols}"),
            if st.selected_category.is_none() {
                ColorToken::Accent
            } else {
                ColorToken::TextSecondary
            },
            if st.selected_category.is_none() {
                ColorToken::AccentSoft
            } else {
                ColorToken::BgRaised
            },
            false,
        ))
        .padding(0)
        .style(bare_button)
        .on_press(send(Message::SelectCategory(None))),
    ]
    .spacing(6);
    for cat in categories.iter().take(4) {
        let active = st.selected_category.as_deref() == Some(cat.id.as_str());
        let cat_id = cat.id.clone();
        filter_chips = filter_chips.push(
            button(badge(
                theme,
                cat.label.clone(),
                if active {
                    ColorToken::Accent
                } else {
                    ColorToken::TextSecondary
                },
                if active {
                    ColorToken::AccentSoft
                } else {
                    ColorToken::BgRaised
                },
                false,
            ))
            .padding(0)
            .style(bare_button)
            .on_press(send(Message::SelectCategory(Some(cat_id)))),
        );
    }

    let left_header = container(
        column![
            text_input("搜索符号名称或编号…", &st.query)
                .width(Fill)
                .size(12)
                .font(ui_font(theme, font::Weight::Normal))
                .padding([6, 10])
                .style(move |g, s| input_style(theme, g, s))
                .on_input(|v| send(Message::QueryChanged(v))),
            scrollable(filter_chips)
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::default(),
                ))
                .width(Fill),
        ]
        .spacing(8),
    )
    .width(Fill)
    .padding(12)
    .style(move |_| surface_style(theme, ColorToken::BgPanel, Some(ColorToken::Border), 0.0));

    let mut list_col = column![].width(Fill);
    for (cat, sym, blk) in &flat_items {
        let is_active = selected.is_some_and(|(_, _, sb)| sb == blk);
        let blk_click = blk.clone();
        let row_card = container(
            row![
                column![
                    text(sym.label.clone())
                        .size(12.5)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(ColorToken::TextPrimary.color(theme)),
                    text(format!("{} · {} 个端口", cat.label, sym.ports.len()))
                        .size(11)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.color(theme)),
                ]
                .spacing(2)
                .width(Fill),
                badge(
                    theme,
                    sym.id.clone(),
                    if is_active {
                        ColorToken::Accent
                    } else {
                        ColorToken::TextSecondary
                    },
                    if is_active {
                        ColorToken::AccentSoft
                    } else {
                        ColorToken::BgRaised
                    },
                    true,
                ),
            ]
            .spacing(8)
            .align_y(alignment::Vertical::Center),
        )
        .width(Fill)
        .padding([10, 12])
        .style(move |_| {
            surface_style(
                theme,
                if is_active {
                    ColorToken::AccentSoft
                } else {
                    ColorToken::BgPanel
                },
                Some(ColorToken::Border),
                0.0,
            )
        });
        list_col = list_col.push(
            button(row_card)
                .width(Fill)
                .padding(0)
                .style(bare_button)
                .on_press(send(Message::SelectSymbol(blk_click))),
        );
    }

    let left_panel = container(column![left_header, scrollable(list_col).height(Fill)])
        .width(Length::Fixed(320.0))
        .height(Fill)
        .style(move |_| panel_style(theme));

    // 右侧详情卡片
    let right_body: Element<'_, AppMessage> = if let Some((cat, sym, blk)) = selected {
        let ink = ColorToken::LineProcess.color(theme);
        let preview_box = container(symbol_icon(&sym.geometry, 88.0, ink))
            .width(Length::Fixed(160.0))
            .height(Length::Fixed(96.0))
            .center_x(160.0)
            .center_y(96.0)
            .style(move |_| surface_style(theme, ColorToken::BgCanvas, Some(ColorToken::Border), radius));

        let header_card = container(
            row![
                preview_box,
                column![
                    row![
                        text(sym.label.clone())
                            .size(16)
                            .font(ui_font(theme, font::Weight::Semibold))
                            .color(ColorToken::TextPrimary.color(theme)),
                        badge(
                            theme,
                            cat.label.clone(),
                            ColorToken::Success,
                            ColorToken::SuccessSoft,
                            false,
                        ),
                    ]
                    .spacing(8)
                    .align_y(alignment::Vertical::Center),
                    text(format!(
                        "分类：{} · 块名：{blk} · 端口数：{}",
                        cat.id,
                        sym.ports.len()
                    ))
                    .size(11.5)
                    .font(mono_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.color(theme)),
                ]
                .spacing(6)
                .width(Fill),
                action_button(
                    theme,
                    "插入到画布",
                    Some(include_bytes!("../../../assets/icons/ui/plus.svg")),
                    ButtonTone::Primary,
                    Some(send(Message::InsertIntoEditor(blk.clone()))),
                ),
            ]
            .spacing(18)
            .align_y(alignment::Vertical::Center),
        )
        .width(Fill)
        .padding(18)
        .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border));

        let port_list = if sym.ports.is_empty() {
            "无连接端口（自由符号）".to_owned()
        } else {
            sym.ports
                .iter()
                .map(|p| format!("{} ({:.1}, {:.1})", p.name, p.at[0], p.at[1]))
                .collect::<Vec<_>>()
                .join(" · ")
        };

        let meta_row = |label: &'static str, value: String| {
            row![
                text(label)
                    .width(Length::Fixed(92.0))
                    .size(12)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::TextSecondary.color(theme)),
                container(
                    text(value)
                        .size(12)
                        .font(mono_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextPrimary.color(theme)),
                )
                .width(Fill)
                .padding([6, 10])
                .style(move |_| surface_style(theme, ColorToken::BgRaised, Some(ColorToken::Border), radius)),
            ]
            .spacing(10)
            .align_y(alignment::Vertical::Center)
        };

        let spec_card = container(
            column![
                text("符号参数与端口定义")
                    .size(13)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.color(theme)),
                meta_row("所属分类", format!("{} ({})", cat.label, cat.id)),
                meta_row("图元数量", format!("{} 条几何图元", sym.geometry.len())),
                meta_row("缺省缩放", format!("{:.2}", sym.default_scale)),
                meta_row("连接端口", port_list),
            ]
            .spacing(10),
        )
        .width(Fill)
        .padding(18)
        .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border));

        scrollable(
            column![header_card, spec_card]
                .spacing(16)
                .padding(24)
                .width(Fill),
        )
        .width(Fill)
        .height(Fill)
        .into()
    } else {
        container(
            text("未匹配到符号，请调整搜索关键词")
                .size(13)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextMuted.color(theme)),
        )
        .center_x(Fill)
        .center_y(Fill)
        .width(Fill)
        .height(Fill)
        .into()
    };

    PosReport::owned(
        "PID_ASSETS:symbols".to_owned(),
        column![
            header,
            row![left_panel, right_body].width(Fill).height(Fill),
        ]
        .width(Fill)
        .height(Fill),
    )
    .into()
}
