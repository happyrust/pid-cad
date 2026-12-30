//! 第三工作区「标准与模板」· 元件库与建库目录（A01）。
//! 展示仓库真实 `SymbolLibrary`（`app.pid_symbols`）中的分类、矢量预览、端口数量与插入到画布入口。

mod custom;
use crate::app::pid_shell::appearance::InterfaceColor;
use crate::pid::symbols::SymbolDefinition;
pub(crate) mod project;

use iced::widget::{
    button, checkbox, column, container, row, scrollable, stack, text, text_input, Space,
};
use iced::{alignment, font, Element, Fill, Length, Task};

use super::style::{
    action_button, badge, bare_button, card_style, input_style, panel_style, surface_style,
    ui_font, ButtonTone,
};
use super::{Message as ShellMessage, PidScreen};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::pid::symbols::{block_name, Geometry, PortDef, PortDir, PortKind, SymbolCategory};
use crate::ui::style::pid_tokens::{ColorToken, NumberToken};
use crate::ui::window::pid_palette::{symbol_icon, symbol_preview, PidPaletteMsg};
use crate::ui::wrap_bar::PosReport;

/// A02 符号编辑器内置标准工业矢量轮廓预设。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ShapePreset {
    VerticalVessel,
    CentrifugalPump,
    #[default]
    JacketedBallValve,
    InstrumentBubble,
}

impl ShapePreset {
    pub const ALL: [ShapePreset; 4] = [
        ShapePreset::VerticalVessel,
        ShapePreset::CentrifugalPump,
        ShapePreset::JacketedBallValve,
        ShapePreset::InstrumentBubble,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::VerticalVessel => "立式容器",
            Self::CentrifugalPump => "离心泵",
            Self::JacketedBallValve => "夹套球阀",
            Self::InstrumentBubble => "仪表圆框",
        }
    }

    pub fn static_geometry(self) -> &'static [Geometry] {
        use std::sync::OnceLock;
        static VERTICAL_VESSEL: OnceLock<Vec<Geometry>> = OnceLock::new();
        static CENTRIFUGAL_PUMP: OnceLock<Vec<Geometry>> = OnceLock::new();
        static JACKETED_BALL_VALVE: OnceLock<Vec<Geometry>> = OnceLock::new();
        static INSTRUMENT_BUBBLE: OnceLock<Vec<Geometry>> = OnceLock::new();
        match self {
            Self::VerticalVessel => VERTICAL_VESSEL.get_or_init(|| {
                vec![
                    Geometry::Polyline {
                        points: vec![[-10.0, -18.0], [-10.0, 18.0], [10.0, 18.0], [10.0, -18.0]],
                        closed: true,
                    },
                    Geometry::Arc {
                        center: [0.0, 18.0],
                        radius: 10.0,
                        start_deg: 0.0,
                        end_deg: 180.0,
                    },
                    Geometry::Arc {
                        center: [0.0, -18.0],
                        radius: 10.0,
                        start_deg: 180.0,
                        end_deg: 360.0,
                    },
                ]
            }),
            Self::CentrifugalPump => CENTRIFUGAL_PUMP.get_or_init(|| {
                vec![
                    Geometry::Circle {
                        center: [0.0, 0.0],
                        radius: 12.0,
                    },
                    Geometry::Polyline {
                        points: vec![[-8.0, -12.0], [8.0, -12.0], [12.0, -18.0], [-12.0, -18.0]],
                        closed: true,
                    },
                    Geometry::Line {
                        from: [-6.0, 6.0],
                        to: [10.0, 0.0],
                    },
                    Geometry::Line {
                        from: [-6.0, -6.0],
                        to: [10.0, 0.0],
                    },
                ]
            }),
            Self::JacketedBallValve => JACKETED_BALL_VALVE.get_or_init(|| {
                vec![
                    Geometry::Polyline {
                        points: vec![[-12.0, -7.0], [0.0, 0.0], [-12.0, 7.0]],
                        closed: true,
                    },
                    Geometry::Polyline {
                        points: vec![[12.0, -7.0], [0.0, 0.0], [12.0, 7.0]],
                        closed: true,
                    },
                    Geometry::Circle {
                        center: [0.0, 0.0],
                        radius: 4.5,
                    },
                    Geometry::Polyline {
                        points: vec![[-7.0, -10.0], [7.0, -10.0], [7.0, 10.0], [-7.0, 10.0]],
                        closed: true,
                    },
                ]
            }),
            Self::InstrumentBubble => INSTRUMENT_BUBBLE.get_or_init(|| {
                vec![
                    Geometry::Circle {
                        center: [0.0, 0.0],
                        radius: 11.0,
                    },
                    Geometry::Line {
                        from: [-11.0, 0.0],
                        to: [11.0, 0.0],
                    },
                ]
            }),
        }
    }

    pub fn geometry(self) -> Vec<Geometry> {
        self.static_geometry().to_vec()
    }

    pub fn ports(self, two_ports: bool) -> Vec<PortDef> {
        if !two_ports {
            return Vec::new();
        }
        let span = match self {
            Self::VerticalVessel => 28.0,
            Self::CentrifugalPump | Self::JacketedBallValve | Self::InstrumentBubble => 12.0,
        };
        if matches!(self, Self::VerticalVessel) {
            vec![
                PortDef {
                    name: "P1".to_owned(),
                    at: [0.0, span],
                    port_type: PortKind::Equal,
                    direction: PortDir::In,
                },
                PortDef {
                    name: "P2".to_owned(),
                    at: [0.0, -span],
                    port_type: PortKind::Equal,
                    direction: PortDir::Out,
                },
            ]
        } else {
            vec![
                PortDef {
                    name: "P1".to_owned(),
                    at: [-span, 0.0],
                    port_type: PortKind::Equal,
                    direction: PortDir::In,
                },
                PortDef {
                    name: "P2".to_owned(),
                    at: [span, 0.0],
                    port_type: PortKind::Equal,
                    direction: PortDir::Out,
                },
            ]
        }
    }
}

#[derive(Debug)]
pub struct State {
    local: Option<super::local_settings::LocalFile>,
    custom: custom::Library,
    custom_conflict: bool,
    edit_block: Option<String>,
    project: project::Project,
    pub query: String,
    pub selected_category: Option<String>,
    pub selected_symbol: Option<String>,
    /// A02 自定义符号编辑器模式开关。
    pub editor_open: bool,
    pub draft_name: String,
    pub draft_category: String,
    pub draft_preset: ShapePreset,
    pub draft_two_ports: bool,
    pub editor_error: Option<String>,
    pub notice: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            local: None,
            custom: Default::default(),
            custom_conflict: false,
            edit_block: None,
            project: project::Project::default(),
            query: String::new(),
            selected_category: None,
            selected_symbol: None,
            editor_open: false,
            draft_name: String::new(),
            draft_category: "valve".to_owned(),
            draft_preset: ShapePreset::JacketedBallValve,
            draft_two_ports: true,
            editor_error: None,
            notice: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Library(project::Action),
    QueryChanged(String),
    SelectCategory(Option<String>),
    SelectSymbol(String),
    InsertIntoEditor(String),
    GoToEditor,
    OpenNewSymbol,
    CloseEditor,
    DraftNameChanged(String),
    DraftCategoryChanged(String),
    DraftPresetChanged(ShapePreset),
    ToggleDraftTwoPorts(bool),
    EditCustomSymbol(String),
    SaveCustomSymbol,
}

fn send(msg: Message) -> AppMessage {
    AppMessage::PidShell(ShellMessage::AssetsStudio(msg))
}

pub(crate) fn open_new_symbol_editor(app: &mut OpenCADStudio, preset_name: Option<String>) {
    let fallback_category = {
        let cats = app.pid_symbols.categories();
        let current = app.pid_shell.assets_studio.draft_category.as_str();
        if !current.is_empty() && cats.iter().any(|c| c.id == current) {
            None
        } else {
            Some(
                cats.iter()
                    .find(|c| c.id == "valve")
                    .or_else(|| cats.first())
                    .map(|c| c.id.clone())
                    .unwrap_or_else(|| "valve".to_owned()),
            )
        }
    };
    let st = &mut app.pid_shell.assets_studio;
    st.edit_block = None;
    st.editor_open = true;
    st.editor_error = None;
    st.notice = None;
    st.draft_name = preset_name.unwrap_or_default();
    if let Some(cat_id) = fallback_category {
        st.draft_category = cat_id;
    }
}

pub fn update(app: &mut OpenCADStudio, message: Message) -> Task<AppMessage> {
    match message {
        Message::Library(action) => project::update(app, action),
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
        Message::OpenNewSymbol => {
            open_new_symbol_editor(app, None);
            Task::none()
        }
        Message::CloseEditor => {
            app.pid_shell.assets_studio.editor_open = false;
            app.pid_shell.assets_studio.editor_error = None;
            Task::none()
        }
        Message::DraftNameChanged(name) => {
            app.pid_shell.assets_studio.draft_name = name;
            app.pid_shell.assets_studio.editor_error = None;
            Task::none()
        }
        Message::DraftCategoryChanged(cat) => {
            app.pid_shell.assets_studio.draft_category = cat;
            Task::none()
        }
        Message::DraftPresetChanged(preset) => {
            app.pid_shell.assets_studio.draft_preset = preset;
            Task::none()
        }
        Message::ToggleDraftTwoPorts(on) => {
            app.pid_shell.assets_studio.draft_two_ports = on;
            Task::none()
        }
        Message::EditCustomSymbol(name) => {
            let st = &mut app.pid_shell.assets_studio;
            if let Some(item) = st.custom.items.iter().find(|s| s.block() == name).cloned() {
                st.edit_block = Some(name);
                st.draft_name = item.label;
                st.draft_category = item.category;
                st.draft_two_ports = item.two_ports;
                st.draft_preset = item.shape;
                st.editor_open = true;
                st.editor_error = None;
                st.notice = None;
            } else {
                st.notice = Some("请选择自定义符号，标准库保持只读。".into());
            }
            Task::none()
        }
        Message::SaveCustomSymbol => {
            let result = custom::save(app);
            let st = &mut app.pid_shell.assets_studio;
            match result {
                Ok(block) => {
                    st.editor_open = false;
                    st.editor_error = None;
                    st.selected_category = None;
                    st.selected_symbol = Some(block);
                    st.edit_block = None;
                    st.notice = Some(format!(
                        "已保存并同步自定义符号「{}」，可直接插入画布或在左抽屉使用。",
                        st.draft_name.trim()
                    ));
                }
                Err(e) => st.editor_error = Some(e),
            }
            Task::none()
        }
    }
}

pub(crate) fn view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    if app.pid_shell.assets_studio.editor_open {
        return symbol_editor_view(app);
    }
    let theme = app.pid_shell.theme;
    let radius = NumberToken::RadiusSm.value(theme);
    let st = &app.pid_shell.assets_studio;
    let compact = app
        .pid_shell
        .window()
        .is_some_and(|(width, _)| width < 1280.);
    let categories = app.pid_symbols.categories();
    let total_symbols: usize = categories.iter().map(|c| c.symbols.len()).sum();

    let header = container(
        row![
            column![
                text("元件库与建库")
                    .size(if compact { 21 } else { 28 })
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.ui(theme)),
                text(format!(
                    "标准图元库 · 共 {} 个分类 / {total_symbols} 个可用符号",
                    categories.len()
                ))
                .size(12)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextSecondary.ui(theme)),
            ]
            .spacing(3),
            Space::new().width(Fill),
            action_button(
                theme,
                "新建自定义符号",
                Some(include_bytes!("../../../assets/icons/ui/plus.svg")),
                ButtonTone::Secondary,
                (app.pid_symbols.catalogue().is_none() && app.pid_symbols.unavailable.is_none())
                    .then(|| send(Message::OpenNewSymbol)),
            ),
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
    .padding([8, 16]);

    if st.project.browsing && app.pid_symbols.catalogue().is_some() {
        return column![header, project::toolbar(app), project::browse(app)]
            .height(Fill)
            .width(Fill)
            .into();
    }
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
                || app.pid_symbols.matches_alias(&blk, &q)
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

    // Narrow windows keep the library list and scroll details independently.
    let mut filter_chips = row![button(badge(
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
    .on_press(send(Message::SelectCategory(None))),]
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
            text("图例目录")
                .size(15)
                .font(ui_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextPrimary.ui(theme)),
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

    let mut list_col = column![].width(Fill).spacing(5);
    for (cat, sym, blk) in &flat_items {
        let is_active = selected.is_some_and(|(_, _, sb)| sb == blk);
        let blk_click = blk.clone();
        let row_card = container(
            row![
                symbol_icon(
                    &sym.geometry,
                    if compact { 26. } else { 34. },
                    if is_active {
                        ColorToken::Accent
                    } else {
                        ColorToken::TextSecondary
                    }
                    .ui(theme)
                ),
                column![
                    text(sym.label.clone())
                        .size(12.5)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(ColorToken::TextPrimary.ui(theme)),
                    text(cat.label.clone())
                        .size(11)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.ui(theme)),
                ]
                .spacing(2)
                .width(Fill),
                badge(
                    theme,
                    format!("{} 口", sym.ports.len()),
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
                    false,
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
                Some(if is_active {
                    ColorToken::Accent
                } else {
                    ColorToken::Border
                }),
                10.0,
            )
        });
        list_col = list_col.push(PosReport::owned(
            format!("PID_ASSETS:symbol:{blk}"),
            button(row_card)
                .width(Fill)
                .padding(0)
                .style(bare_button)
                .on_press(send(Message::SelectSymbol(blk_click))),
        ));
    }

    let left_panel = container(column![left_header, scrollable(list_col).height(Fill)])
        .width(if compact { 240 } else { 320 })
        .height(Fill)
        .padding(8)
        .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border));

    // 右侧详情卡片
    let right_body: Element<'_, AppMessage> = if let Some((cat, sym, blk)) = selected {
        let ink = ColorToken::Accent.ui(theme);
        let preview_box = PosReport::owned(
            "PID_ASSETS:preview".into(),
            container(
                column![
                    symbol_preview(sym, if compact { 124. } else { 200. }, ink),
                    text(sym.id.clone())
                        .size(11.5)
                        .font(super::style::mono_font(theme, font::Weight::Medium))
                        .color(ColorToken::TextSecondary.ui(theme)),
                ]
                .width(Fill)
                .align_x(alignment::Horizontal::Center)
                .spacing(6),
            )
            .width(Fill)
            .padding([10, 16])
            .style(move |_| {
                surface_style(theme, ColorToken::BgRaised, Some(ColorToken::Border), 13.)
            }),
        );
        let custom = st
            .custom
            .items
            .iter()
            .any(|item| item.block() == blk.as_str());
        let mut actions = row![].spacing(8).align_y(alignment::Vertical::Center);
        if custom {
            actions = actions.push(action_button(
                theme,
                "编辑自定义符号",
                None,
                ButtonTone::Secondary,
                Some(send(Message::EditCustomSymbol(blk.clone()))),
            ));
        }
        actions = actions.push(PosReport::owned(
            "PID_ASSETS:insert".into(),
            action_button(
                theme,
                "插入到画布",
                Some(include_bytes!("../../../assets/icons/ui/plus.svg")),
                ButtonTone::Primary,
                Some(send(Message::InsertIntoEditor(blk.clone()))),
            ),
        ));
        let identity = column![
            text(sym.label.clone())
                .size(if compact { 16 } else { 20 })
                .font(ui_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextPrimary.ui(theme)),
            text(format!("{} · {} 个连接端口", cat.label, sym.ports.len()))
                .size(11.5)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextSecondary.ui(theme)),
        ]
        .spacing(3)
        .width(Fill);
        let heading: Element<'_, AppMessage> = if compact && custom {
            column![identity, actions.wrap()].spacing(8).into()
        } else {
            row![identity, actions]
                .spacing(10)
                .align_y(alignment::Vertical::Center)
                .into()
        };
        let header_card = container(column![heading, preview_box].width(Fill).spacing(12))
            .width(Fill)
            .padding(if compact { 12 } else { 18 })
            .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border));

        let port_list = if sym.ports.is_empty() {
            "自由符号（无固定连接端口）".to_owned()
        } else {
            sym.ports
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>()
                .join(" · ")
        };
        let default_prefix = match cat.id.as_str() {
            "equipment" => "E / P / V / T（设备位号）",
            "valves" => "XV / FV / HV / PV（阀门位号）",
            "instruments" => "FT / PT / TT / LT（仪表回路）",
            "fittings" => "管件附件（免单独编位号）",
            _ => "按项目标准自动编号",
        };

        let meta_row = |label: &'static str, value: String| {
            row![
                text(label)
                    .width(Length::Fixed(108.0))
                    .size(12)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::TextSecondary.ui(theme)),
                container(
                    text(value)
                        .size(12)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextPrimary.ui(theme)),
                )
                .width(Fill)
                .padding([6, 10])
                .style(move |_| surface_style(
                    theme,
                    ColorToken::BgRaised,
                    Some(ColorToken::Border),
                    radius
                )),
            ]
            .spacing(10)
            .align_y(alignment::Vertical::Center)
        };

        let spec_card = container(
            column![
                text("端口与属性定义")
                    .size(17)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.ui(theme)),
                meta_row("所属分类", cat.label.clone()),
                meta_row("默认位号前缀", default_prefix.to_owned()),
                meta_row("连接端口", port_list),
            ]
            .spacing(10),
        )
        .width(Fill)
        .padding(18)
        .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border));

        let mapping_card = container(
            column![
                text("关联 DWG 块名映射（默认规则）")
                    .size(17)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.ui(theme)),
                meta_row("图例类别", format!("{} · 自动匹配标准图形", cat.label)),
                meta_row(
                    "交互放置",
                    "点击「插入到画布」后可在主画布直接落点并自动吸附管线".to_owned()
                ),
            ]
            .spacing(10),
        )
        .width(Fill)
        .padding(18)
        .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border));

        let detail_col = if let Some(ref msg) = st.notice {
            column![
                container(
                    text(msg)
                        .size(12)
                        .font(ui_font(theme, font::Weight::Medium))
                        .color(ColorToken::Success.ui(theme)),
                )
                .width(Fill)
                .padding([10, 14])
                .style(move |_| card_style(
                    theme,
                    ColorToken::SuccessSoft,
                    ColorToken::Success
                )),
                header_card,
                spec_card,
                mapping_card,
            ]
        } else {
            column![header_card, spec_card, mapping_card]
        }
        .spacing(if compact { 8 } else { 16 })
        .padding(iced::Padding {
            top: 0.,
            right: if compact { 8. } else { 18. },
            bottom: 12.,
            left: if compact { 8. } else { 16. },
        })
        .width(Fill);

        scrollable(detail_col).width(Fill).height(Fill).into()
    } else {
        container(
            text("未匹配到符号，请调整搜索关键词")
                .size(13)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextMuted.ui(theme)),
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
            project::toolbar(app),
            row![left_panel, right_body].width(Fill).height(Fill),
        ]
        .width(Fill)
        .height(Fill),
    )
    .into()
}

/// A02 自定义符号编辑器视图：40px 极简顶栏 + 原点十字画布 + 292px 属性配置栏。
fn symbol_editor_view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let radius = NumberToken::RadiusSm.value(theme);
    let st = &app.pid_shell.assets_studio;
    let categories = app.pid_symbols.categories();
    let geom = st.draft_preset.static_geometry();
    let ports = st.draft_preset.ports(st.draft_two_ports);
    let ink = ColorToken::LineProcess.color(theme);

    let top_bar = container(
        row![
            action_button(
                theme,
                "← 返回元件目录",
                None,
                ButtonTone::Secondary,
                Some(send(Message::CloseEditor)),
            ),
            text("符号编辑器 · 自定义建库")
                .size(15)
                .font(ui_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextPrimary.ui(theme)),
            badge(
                theme,
                st.draft_preset.label(),
                ColorToken::Accent,
                ColorToken::AccentSoft,
                false,
            ),
            Space::new().width(Fill),
            action_button(
                theme,
                "保存并同步库",
                Some(include_bytes!("../../../assets/icons/ui/save.svg")),
                ButtonTone::Primary,
                Some(send(Message::SaveCustomSymbol)),
            ),
        ]
        .spacing(12)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .height(Length::Fixed(44.0))
    .padding([0, 16])
    .align_y(alignment::Vertical::Center)
    .style(move |_| panel_style(theme));

    let cross_h = container(Space::new())
        .width(Length::Fixed(300.0))
        .height(Length::Fixed(1.0))
        .style(move |_| surface_style(theme, ColorToken::BorderStrong, None, 0.0));
    let cross_v = container(Space::new())
        .width(Length::Fixed(1.0))
        .height(Length::Fixed(300.0))
        .style(move |_| surface_style(theme, ColorToken::BorderStrong, None, 0.0));

    let port_row = if ports.is_empty() {
        row![badge(
            theme,
            "自由符号（无固定连接点）",
            ColorToken::TextSecondary,
            ColorToken::BgRaised,
            false,
        )]
    } else {
        let mut r = row![].spacing(8);
        for p in &ports {
            r = r.push(badge(
                theme,
                format!("连接点 {}", p.name),
                ColorToken::Success,
                ColorToken::SuccessSoft,
                false,
            ));
        }
        r = r.push(badge(
            theme,
            "{位号} 锚点已就绪",
            ColorToken::Accent,
            ColorToken::AccentSoft,
            false,
        ));
        r
    };

    let stage = container(
        container(
            stack![
                container(cross_h).center_x(Fill).center_y(Fill),
                container(cross_v).center_x(Fill).center_y(Fill),
                container(
                    column![
                        symbol_icon(geom, 148.0, ink),
                        text(if st.draft_name.trim().is_empty() {
                            "未命名自定义符号"
                        } else {
                            st.draft_name.trim()
                        })
                        .size(13)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(ColorToken::TextPrimary.ui(theme)),
                        port_row,
                    ]
                    .spacing(12)
                    .align_x(alignment::Horizontal::Center),
                )
                .center_x(Fill)
                .center_y(Fill),
            ]
            .width(Fill)
            .height(Fill),
        )
        .width(Fill)
        .height(Fill)
        .style(move |_| card_style(theme, ColorToken::BgCanvas, ColorToken::Border)),
    )
    .width(Fill)
    .height(Fill)
    .padding(20);

    let mut cat_chips = row![].spacing(6);
    for cat in categories {
        let active = st.draft_category == cat.id;
        let id_click = cat.id.clone();
        cat_chips = cat_chips.push(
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
            .on_press(send(Message::DraftCategoryChanged(id_click))),
        );
    }

    let mut preset_col = column![].spacing(6);
    for preset in ShapePreset::ALL {
        let active = st.draft_preset == preset;
        preset_col = preset_col.push(
            button(
                container(
                    row![
                        symbol_icon(preset.static_geometry(), 22.0, ink),
                        text(preset.label())
                            .size(12)
                            .font(ui_font(
                                theme,
                                if active {
                                    font::Weight::Semibold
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
                    ]
                    .spacing(10)
                    .align_y(alignment::Vertical::Center),
                )
                .width(Fill)
                .padding([8, 10])
                .style(move |_| {
                    surface_style(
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
            .width(Fill)
            .padding(0)
            .style(bare_button)
            .on_press(send(Message::DraftPresetChanged(preset))),
        );
    }

    let mut right_col = column![
        text("符号名称（显示在元件抽屉）")
            .size(12)
            .font(ui_font(theme, font::Weight::Semibold))
            .color(ColorToken::TextPrimary.ui(theme)),
        text_input("例如：夹套球阀、高温截止阀…", &st.draft_name)
            .size(12.5)
            .font(ui_font(theme, font::Weight::Normal))
            .padding([8, 10])
            .style(move |g, s| input_style(theme, g, s))
            .on_input(|v| send(Message::DraftNameChanged(v)))
            .on_submit(send(Message::SaveCustomSymbol)),
        text("所属分类")
            .size(12)
            .font(ui_font(theme, font::Weight::Semibold))
            .color(ColorToken::TextPrimary.ui(theme)),
        scrollable(cat_chips).direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::default(),
        )),
        text("工业矢量轮廓模板")
            .size(12)
            .font(ui_font(theme, font::Weight::Semibold))
            .color(ColorToken::TextPrimary.ui(theme)),
        preset_col,
        checkbox(st.draft_two_ports)
            .label("自动标定双端连接点（P1 / P2）与位号锚点")
            .size(14)
            .text_size(12)
            .font(ui_font(theme, font::Weight::Normal))
            .on_toggle(|v| send(Message::ToggleDraftTwoPorts(v))),
    ]
    .spacing(10)
    .padding(16);

    if let Some(ref err) = st.editor_error {
        right_col = right_col.push(
            container(
                text(err)
                    .size(11.5)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::Danger.ui(theme)),
            )
            .width(Fill)
            .padding([8, 10])
            .style(move |_| card_style(theme, ColorToken::DangerSoft, ColorToken::Danger)),
        );
    }

    let inspector = container(scrollable(right_col).height(Fill))
        .width(Length::Fixed(292.0))
        .height(Fill)
        .style(move |_| panel_style(theme));

    PosReport::owned(
        "PID_ASSETS:symbol_editor".to_owned(),
        column![
            top_bar,
            row![
                container(stage).width(Fill).height(Fill),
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
