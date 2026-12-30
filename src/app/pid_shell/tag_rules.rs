//! 第三工作区「标准与模板」· 工程规则中心（A04）。
//! 四页签管理项目位号规则、线型色板、校审开关及项目主数据预设；
//! 校审开关直接作用于 `E04` 工程校审与 `E05` 发布门禁。

use std::collections::{BTreeMap, BTreeSet};

use iced::widget::{
    button, checkbox, column, container, row, scrollable, text, text_input, tooltip::Position,
    Space,
};
use iced::{alignment, font, Element, Fill, Length, Task};

use super::appearance::InterfaceColor;
use super::style::{
    action_button, badge, bare_button, card_style, input_style, pid_tooltip, surface_style,
    ui_font, ButtonTone,
};
use super::{Message as ShellMessage, PidScreen, ViewFn};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::pid::drc::{builtin_rules, RuleSet, Severity};
use crate::pid::master_data;
use crate::pid::type_lib::TypeLib;
use crate::ui::style::pid_tokens::{ColorToken, NumberToken};
use crate::ui::wrap_bar::PosReport;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RuleTab {
    #[default]
    TagRules,
    PipeColors,
    DrcSwitches,
    MasterData,
}

impl RuleTab {
    pub const ALL: [RuleTab; 4] = [
        RuleTab::TagRules,
        RuleTab::PipeColors,
        RuleTab::DrcSwitches,
        RuleTab::MasterData,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::TagRules => "位号规则",
            Self::PipeColors => "线型色板",
            Self::DrcSwitches => "校审开关",
            Self::MasterData => "主数据与预设",
        }
    }
}

#[derive(Debug)]
pub struct State {
    pub active_tab: RuleTab,
    pub selected_type: String,
    pub rule_query: String,
    pub disabled_rules: BTreeSet<String>,
    pub tag_start_override: BTreeMap<String, i64>,
    pub tag_step_override: BTreeMap<String, i64>,
    pub notice: Option<String>,
    pub(super) error: Option<String>,
    file: super::local_settings::LocalFile,
    pending: Option<std::path::PathBuf>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            active_tab: RuleTab::TagRules,
            selected_type: "EQUIPMENT".to_owned(),
            rule_query: String::new(),
            disabled_rules: BTreeSet::new(),
            tag_start_override: BTreeMap::new(),
            tag_step_override: BTreeMap::new(),
            notice: None,
            error: None,
            file: Default::default(),
            pending: None,
        }
    }
}


#[derive(Debug, Default, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct RuleProfile {
    disabled_rules: BTreeSet<String>,
    tag_start_override: BTreeMap<String, i64>,
    tag_step_override: BTreeMap<String, i64>,
}

impl super::local_settings::Profile for RuleProfile {
    const FILENAME: &'static str = "engineering-rules.json";
    fn validate(&self) -> Result<(), String> {
        // Keep named overrides even if the installed rule/type library does not currently
        // know the ID. It might belong to an earlier local library.
        if self.disabled_rules.iter().any(|id| id.trim().is_empty())
            || self.tag_start_override.iter().any(|(id, n)| id.trim().is_empty() || *n < 1)
            || self.tag_step_override.iter().any(|(id, n)| id.trim().is_empty() || !(1..=20).contains(n)) {
            return Err("规则编号不能为空；起始序号须为正数，步长须为 1 至 20。".into());
        }
        Ok(())
    }
}

fn category_type(cat: super::properties::CategoryFilter) -> &'static str {
    use super::properties::CategoryFilter::*;
    match cat { All | Equipment => "EQUIPMENT", Valve => "VALVE", Instrument => "INSTRUMENT", Pipe => "PIPE_LINE" }
}

fn library_defaults(code: &str) -> (i64, i64) {
    TypeLib::embedded().resolve_tag_rule(code)
        .map_or((101, 1), |(r, _)| (r.start.max(1), r.step.max(1)))
}

impl State {
    fn profile(&self) -> RuleProfile {
        RuleProfile {
            disabled_rules: self.disabled_rules.clone(),
            tag_start_override: self.tag_start_override.clone(),
            tag_step_override: self.tag_step_override.clone(),
        }
    }

    fn install(&mut self, profile: RuleProfile) {
        self.disabled_rules = profile.disabled_rules;
        self.tag_start_override = profile.tag_start_override;
        self.tag_step_override = profile.tag_step_override;
    }

    pub(super) fn restore(
        &mut self,
        dir: Option<&std::path::Path>,
        props: &mut super::properties::State,
    ) {
        let (file, result) = super::local_settings::LocalFile::open::<RuleProfile>(dir);
        self.file = file;
        self.pending = dir.map(|root| {
            root.join(<RuleProfile as super::local_settings::Profile>::FILENAME)
                .with_extension("json.pending")
        });
        match result {
            Ok(Some(profile)) => {
                self.install(profile);
                (props.renum_start, props.renum_step) = self.renum_defaults(props.category);
            }
            Ok(None) => {}
            Err(error) => self.error = Some(error),
        }
    }

    /// 生成带用户启停开关的生效工程校审规则集，供 `E04` 与 `E05` 统一调用。
    pub(crate) fn effective_ruleset(&self) -> RuleSet {
        let mut set = builtin_rules::builtin();
        for rule in &mut set.rules {
            if self.disabled_rules.contains(&rule.id) {
                rule.enabled = false;
            }
        }
        set
    }

    /// 读取供 `E03` 批量重编号使用的类别起始序号与步长，优先取当前规则中心调整值。
    pub(crate) fn renum_defaults(&self, cat: super::properties::CategoryFilter) -> (i64, i64) {
        let type_code = category_type(cat);
        let (lib_start, lib_step) = library_defaults(type_code);
        let start = self
            .tag_start_override
            .get(type_code)
            .copied()
            .unwrap_or(lib_start);
        let step = self
            .tag_step_override
            .get(type_code)
            .copied()
            .unwrap_or(lib_step);
        (start, step)
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    SwitchTab(RuleTab),
    SelectType(String),
    QueryChanged(String),
    ToggleRule { id: String, enabled: bool },
    BumpTagStart { type_code: String, delta: i64 },
    BumpTagStep { type_code: String, delta: i64 },
    ResetDefaults,
    GoToValidation,
}

fn send(msg: Message) -> AppMessage {
    AppMessage::PidShell(ShellMessage::TagRules(msg))
}

pub(crate) const VIEW: Option<ViewFn> = Some(view);

/// 从 `E04` 工程校审带上下文直达「校审开关」页签。
pub(crate) fn open_drc_switches(app: &mut OpenCADStudio) {
    app.pid_shell.tag_rules.active_tab = RuleTab::DrcSwitches;
    app.pid_shell.tag_rules.notice = None;
    let _ = app.show_pid_screen(PidScreen::AssetRules);
}

fn read_only_reason(app: &OpenCADStudio) -> Option<&'static str> {
    if app.collab.readonly {
        Some("协作会话只读，请取得编辑权限后再修改规则。")
    } else if app.read_only {
        Some("当前图纸只读，请切换到可编辑图纸后再修改规则。")
    } else {
        None
    }
}

pub(crate) fn update(app: &mut OpenCADStudio, message: Message) -> Task<AppMessage> {
    let read_only = read_only_reason(app);
    let st = &mut app.pid_shell.tag_rules;
    // Browsing and filtering are transient; only effective changes go to disk.
    let edit = match message {
        Message::SwitchTab(tab) => { st.active_tab = tab; st.notice = None; return Task::none(); }
        Message::SelectType(code) => { st.selected_type = code; return Task::none(); }
        Message::QueryChanged(q) => { st.rule_query = q; return Task::none(); }
        Message::GoToValidation => {
            super::validation::run_check_now(app);
            let _ = app.show_pid_screen(PidScreen::Validation);
            return Task::none();
        }
        edit => edit,
    };
    if let Some(reason) = read_only {
        st.notice = None;
        st.error = Some(match st.pending.as_ref().filter(|path| path.exists()) {
            Some(path) => format!("{reason} 另有待完成的保存，请保留 {}", path.display()),
            None => reason.into(),
        });
        return Task::none();
    }
    let known = match &edit {
        Message::ToggleRule { id, .. } => builtin_rules::builtin().rule(id).is_some(),
        Message::BumpTagStart { type_code, .. } | Message::BumpTagStep { type_code, .. } => {
            TypeLib::embedded().get(type_code).is_some()
        }
        Message::ResetDefaults => true,
        _ => false,
    };
    if !known {
        st.notice = None;
        st.error = Some("未找到对应的内置规则或类型，请重新选择。".into());
        return Task::none();
    }
    let mut next = st.profile();
    let active_type = category_type(app.pid_shell.properties.category);
    let (notice, update_start, update_step) = match edit {
        Message::ToggleRule { id, enabled } => {
            if enabled { next.disabled_rules.remove(&id); } else { next.disabled_rules.insert(id.clone()); }
            let action = if enabled { "启用" } else { "停用" };
            (format!("已{action}检查项 {id}，返回「工程校审」将按新配置重算。"), false, false)
        }
        Message::BumpTagStart { type_code, delta } => {
            let base = next.tag_start_override.get(&type_code).copied().unwrap_or_else(|| library_defaults(&type_code).0);
            let value = base.saturating_add(delta).max(1);
            next.tag_start_override.insert(type_code.clone(), value);
            (format!("类型「{type_code}」起始序号已保存为 {value}。"), type_code == active_type, false)
        }
        Message::BumpTagStep { type_code, delta } => {
            let base = next.tag_step_override.get(&type_code).copied().unwrap_or_else(|| library_defaults(&type_code).1);
            let value = base.saturating_add(delta).clamp(1, 20);
            next.tag_step_override.insert(type_code.clone(), value);
            (format!("类型「{type_code}」编号步长已保存为 {value}。"), false, type_code == active_type)
        }
        Message::ResetDefaults => {
            next = RuleProfile::default();
            ("已恢复并保存全库默认规则配置与校审开关。".to_owned(), true, true)
        }
        _ => unreachable!("transient actions returned above"),
    };
    if let Err(error) = st.file.save(&next) {
        st.notice = None;
        st.error = Some(error);
        return Task::none();
    }
    st.install(next);
    st.error = None;
    st.notice = Some(notice);
    if update_start || update_step {
        let props = &mut app.pid_shell.properties;
        let (start, step) = st.renum_defaults(props.category);
        if update_start { props.renum_start = start; }
        if update_step { props.renum_step = step; }
    }
    Task::none()

}

pub(crate) fn view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let st = &app.pid_shell.tag_rules;
    let reason = read_only_reason(app);
    let radius = NumberToken::RadiusSm.value(theme);

    let mut tabs_row = row![].spacing(6);
    for tab in RuleTab::ALL {
        let active = st.active_tab == tab;
        tabs_row = tabs_row.push(
            button(
                container(
                    text(tab.label())
                        .size(12)
                        .font(ui_font(
                            theme,
                            if active {
                                font::Weight::Semibold
                            } else {
                                font::Weight::Normal
                            },
                        ))
                        .color(
                            if active {
                                ColorToken::Accent
                            } else {
                                ColorToken::TextSecondary
                            }
                            .ui(theme),
                        ),
                )
                .padding([6, 12])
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
            .padding(0)
            .style(bare_button)
            .on_press(send(Message::SwitchTab(tab))),
        );
    }

    let header = container(
        column![
            row![
                column![
                    text("工程规则中心")
                        .size(23)
                        .font(ui_font(theme, font::Weight::Bold))
                        .color(ColorToken::TextPrimary.ui(theme)),
                    text(reason.unwrap_or("集中管理位号格式、管线色板、工程校审规则与项目主数据"))
                        .size(12)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.ui(theme)),
                ]
                .spacing(3)
                .width(Fill),
                pid_tooltip(
                    theme,
                    action_button(
                        theme,
                        "恢复默认规则",
                        None,
                        ButtonTone::Secondary,
                        reason.is_none().then(|| send(Message::ResetDefaults)),
                    ),
                    reason.unwrap_or("重置全部校审规则开关与位号起始号段为内置默认"),
                    Position::Bottom,
                ),
                PosReport::owned(
                    "PID_ASSETS:rules:validation".to_owned(),
                    pid_tooltip(
                        theme,
                        action_button(
                            theme,
                            "前往工程校审 →",
                            Some(include_bytes!("../../../assets/icons/ui/verify.svg")),
                            ButtonTone::Primary,
                            Some(send(Message::GoToValidation)),
                        ),
                        "按当前规则开关立即重算并跳转工程校审",
                        Position::Bottom,
                    )
                ),
            ]
            .spacing(10)
            .align_y(alignment::Vertical::Center),
            tabs_row.wrap(),
        ]
        .spacing(10),
    )
    .width(Fill)
    .padding([8, 18]);

    let body: Element<'_, AppMessage> = match st.active_tab {
        RuleTab::TagRules => tag_rules_tab(theme, st, reason),
        RuleTab::PipeColors => pipe_colors_tab(theme),
        RuleTab::DrcSwitches => drc_switches_tab(theme, st, reason),
        RuleTab::MasterData => master_data_tab(theme),
    };

    let mut content = column![].spacing(14).padding(24).width(Fill);
    let feedback = st.error.as_ref()
        .map(|msg| (msg, ColorToken::Danger, ColorToken::DangerSoft))
        .or_else(|| st.notice.as_ref().map(|msg| (msg, ColorToken::Success, ColorToken::SuccessSoft)));
    if let Some((msg, ink, fill)) = feedback {
        content = content.push(
            container(
                text(msg)
                    .size(12)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ink.ui(theme)),
            )
            .width(Fill)
            .padding([10, 14])
            .style(move |_| card_style(theme, fill, ink)),
        );
    }
    content = content.push(body);

    PosReport::owned(
        "PID_ASSETS:rules".to_owned(),
        column![header, scrollable(content).width(Fill).height(Fill)]
            .width(Fill)
            .height(Fill),
    )
    .into()
}

fn tag_rules_tab<'a>(
    theme: crate::ui::style::pid_tokens::PidTheme,
    st: &State,
    reason: Option<&'static str>,
) -> Element<'a, AppMessage> {
    let adjust = |label: &'static str, action: Message| {
        let button = action_button(
            theme,
            label,
            None,
            ButtonTone::Subtle,
            reason.is_none().then(|| send(action)),
        );
        match reason {
            Some(tip) => pid_tooltip(theme, button, tip, Position::Bottom),
            None => button,
        }
    };
    let lib = TypeLib::embedded();
    let mut rows = column![].spacing(10).width(Fill);
    let mut nodes: Vec<_> = lib.types().collect();
    nodes.sort_by(|a, b| a.type_code.cmp(&b.type_code));

    for node in nodes {
        let resolved = lib.resolve_tag_rule(&node.type_code);
        let (pattern, def_start, def_step, source) = match resolved {
            Some((rule, from)) => (rule.pattern, rule.start.max(1), rule.step.max(1), from),
            None => ("{PREFIX}-{SEQ:3}".to_owned(), 101, 1, node.type_code.clone()),
        };
        let cur_start = st
            .tag_start_override
            .get(&node.type_code)
            .copied()
            .unwrap_or(def_start);
        let cur_step = st
            .tag_step_override
            .get(&node.type_code)
            .copied()
            .unwrap_or(def_step);
        let active = st.selected_type == node.type_code;
        let code_sel = node.type_code.clone();
        let code_s_dec = node.type_code.clone();
        let code_s_inc = node.type_code.clone();
        let code_st_dec = node.type_code.clone();
        let code_st_inc = node.type_code.clone();
        let title_str = if node.label.is_empty() {
            node.type_code.clone()
        } else {
            format!("{} ({})", node.label, node.type_code)
        };

        rows = rows.push(
            button(
                container(
                    row![
                        column![
                            text(title_str)
                                .size(13)
                                .font(ui_font(theme, font::Weight::Semibold))
                                .color(ColorToken::TextPrimary.ui(theme)),
                            text(format!("拼装模板：{pattern} · 规则继承自 {source}"))
                                .size(11.5)
                                .font(ui_font(theme, font::Weight::Normal))
                                .color(ColorToken::TextSecondary.ui(theme)),
                        ]
                        .spacing(3)
                        .width(Fill),
                        row![
                            badge(
                                theme,
                                format!("起始 {cur_start}"),
                                ColorToken::Accent,
                                ColorToken::AccentSoft,
                                false,
                            ),
                            adjust(
                                "-",
                                Message::BumpTagStart {
                                    type_code: code_s_dec,
                                    delta: -10,
                                },
                            ),
                            adjust(
                                "+",
                                Message::BumpTagStart {
                                    type_code: code_s_inc,
                                    delta: 10,
                                },
                            ),
                            badge(
                                theme,
                                format!("步长 {cur_step}"),
                                ColorToken::TextSecondary,
                                ColorToken::BgRaised,
                                false,
                            ),
                            adjust(
                                "-1",
                                Message::BumpTagStep {
                                    type_code: code_st_dec,
                                    delta: -1,
                                },
                            ),
                            adjust(
                                "+1",
                                Message::BumpTagStep {
                                    type_code: code_st_inc,
                                    delta: 1,
                                },
                            ),
                        ]
                        .spacing(6)
                        .align_y(alignment::Vertical::Center),
                    ]
                    .spacing(12)
                    .align_y(alignment::Vertical::Center),
                )
                .width(Fill)
                .padding([12, 16])
                .style(move |_| {
                    card_style(
                        theme,
                        ColorToken::BgPanel,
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
            .on_press(send(Message::SelectType(code_sel))),
        );
    }
    rows.into()
}

fn pipe_colors_tab<'a>(theme: crate::ui::style::pid_tokens::PidTheme) -> Element<'a, AppMessage> {
    let entries = [
        ("主工艺管线", "常规工艺介质主管道，标准粗线宽呈现", ColorToken::LineProcess),
        ("辅助与公用工程线", "冷却水、蒸汽、氮气、压缩空气等公用介质", ColorToken::Success),
        ("仪表与信号回路线", "控制信号、联锁虚线、调节阀控制信号", ColorToken::LineSignal),
        ("高亮选中与连通追踪", "流路分析或选中对象在深浅双主题下的高亮轮廓", ColorToken::Accent),
    ];
    let mut col = column![].spacing(10).width(Fill);
    for (name, desc, tok) in entries {
        col = col.push(
            container(
                row![
                    container(Space::new().width(42).height(8))
                        .padding(2)
                        .style(move |_| surface_style(theme, tok, None, 4.0)),
                    column![
                        text(name)
                            .size(13)
                            .font(ui_font(theme, font::Weight::Semibold))
                            .color(ColorToken::TextPrimary.ui(theme)),
                        text(desc)
                            .size(11.5)
                            .font(ui_font(theme, font::Weight::Normal))
                            .color(ColorToken::TextSecondary.ui(theme)),
                    ]
                    .spacing(3)
                    .width(Fill),
                    badge(
                        theme,
                        "自动随主题适配",
                        ColorToken::Success,
                        ColorToken::SuccessSoft,
                        false
                    ),
                ]
                .spacing(14)
                .align_y(alignment::Vertical::Center),
            )
            .width(Fill)
            .padding([14, 18])
            .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border)),
        );
    }
    col.into()
}

fn drc_switches_tab<'a>(
    theme: crate::ui::style::pid_tokens::PidTheme,
    st: &State,
    reason: Option<&'static str>,
) -> Element<'a, AppMessage> {
    let ruleset = st.effective_ruleset();
    let q = st.rule_query.trim().to_ascii_lowercase();
    let total = ruleset.rules.len();
    let enabled_count = ruleset
        .rules
        .iter()
        .filter(|r| ruleset.is_enabled(r))
        .count();

    let search = container(
        row![
            text_input("按规则编号或名称检索工程校审规则…", &st.rule_query)
                .size(12)
                .padding([7, 10])
                .style(move |general, status| input_style(theme, general, status))
                .on_input(|v| send(Message::QueryChanged(v)))
                .width(Length::Fixed(340.0)),
            Space::new().width(Fill),
            badge(
                theme,
                format!("已启用 {enabled_count} / 共 {total} 条"),
                ColorToken::Accent,
                ColorToken::AccentSoft,
                false,
            ),
        ]
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([12, 16])
    .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border));

    let mut list = column![search].spacing(10).width(Fill);
    for rule in &ruleset.rules {
        if !q.is_empty()
            && !rule.id.to_ascii_lowercase().contains(&q)
            && !rule.name.to_ascii_lowercase().contains(&q)
            && !rule.set.to_ascii_lowercase().contains(&q)
        {
            continue;
        }
        let is_on = !st.disabled_rules.contains(&rule.id);
        let rule_id = rule.id.clone();
        let toggle = checkbox(is_on)
            .label(format!("{} · {}", rule.id, rule.name))
            .size(15)
            .text_size(12.5)
            .font(ui_font(theme, font::Weight::Medium))
            .on_toggle_maybe(reason.is_none().then_some(move |enabled| {
                send(Message::ToggleRule {
                    id: rule_id.clone(),
                    enabled,
                })
            }));
        let toggle: Element<'_, AppMessage> = match reason {
            Some(tip) => pid_tooltip(theme, toggle, tip, Position::Bottom),
            None => toggle.into(),
        };
        let (sev_label, sev_fg, sev_bg) = match rule.severity {
            Severity::Error => ("严重阻断", ColorToken::Danger, ColorToken::DangerSoft),
            Severity::Warning => ("一般警告", ColorToken::Amber, ColorToken::AmberSoft),
            Severity::Info => ("检查提示", ColorToken::TextSecondary, ColorToken::BgRaised),
        };
        list = list.push(
            container(
                row![
                    toggle,
                    Space::new().width(Fill),
                    badge(
                        theme,
                        rule.set.clone(),
                        ColorToken::TextMuted,
                        ColorToken::BgRaised,
                        false
                    ),
                    badge(theme, sev_label, sev_fg, sev_bg, false),
                ]
                .spacing(10)
                .align_y(alignment::Vertical::Center),
            )
            .width(Fill)
            .padding([10, 14])
            .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border)),
        );
    }
    list.into()
}

fn master_data_tab<'a>(theme: crate::ui::style::pid_tokens::PidTheme) -> Element<'a, AppMessage> {
    let md = master_data::defaults("HG/T 20519");
    let dn_list = md
        .nominal_diameters
        .iter()
        .take(12)
        .map(|d| d.label.as_str())
        .collect::<Vec<_>>()
        .join(" / ");
    let pipes = md
        .pipe_classes
        .iter()
        .map(|e| e.name.as_str())
        .collect::<Vec<_>>()
        .join("、");
    let insul = md
        .insulation_classes
        .iter()
        .map(|e| e.name.as_str())
        .collect::<Vec<_>>()
        .join("、");
    let fluids = md
        .fluid_codes
        .iter()
        .map(|e| e.name.as_str())
        .collect::<Vec<_>>()
        .join("、");

    let section = |title: &'static str, body: String, count: usize| {
        container(
            column![
                row![
                    text(title)
                        .size(13)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(ColorToken::TextPrimary.ui(theme)),
                    Space::new().width(Fill),
                    badge(
                        theme,
                        format!("{count} 项"),
                        ColorToken::Accent,
                        ColorToken::AccentSoft,
                        false,
                    ),
                ]
                .align_y(alignment::Vertical::Center),
                text(body)
                    .size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.ui(theme)),
            ]
            .spacing(8),
        )
        .width(Fill)
        .padding([14, 18])
        .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border))
    };

    column![
        section(
            "公称直径系列（HG/T 20519 默认序列）",
            dn_list,
            md.nominal_diameters.len(),
        ),
        section(
            "管道等级表",
            if pipes.is_empty() { "内置基准等级序列" .to_owned() } else { pipes },
            md.pipe_classes.len(),
        ),
        section(
            "绝热与伴热等级",
            if insul.is_empty() { "内置常规保温/保冷/伴热分类".to_owned() } else { insul },
            md.insulation_classes.len(),
        ),
        section(
            "工艺流体介质代号",
            if fluids.is_empty() { "内置工艺与公用流体介质".to_owned() } else { fluids },
            md.fluid_codes.len(),
        ),
    ]
    .spacing(12)
    .width(Fill)
    .into()
}
