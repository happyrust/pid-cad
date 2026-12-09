//! 第二工作区「绘图编辑」· 批量属性台账与批量改值/重编号（E03）。
//! 读取活动图纸的工艺语义对象，支持类别/关键词筛选、多行勾选、修改前影响预览、
//! 原子批量改写及一键撤回。

use std::collections::{BTreeMap, BTreeSet};

use document::Handle;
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
use crate::app::commands::pidprops::{PROPS_FIELD_PREFIX, TAG_FIELD};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::pid::persist::PidAuthor;
use crate::pid::propagate::split_props;
use crate::pid::tag_engine::TagView;
use crate::pid::topology::{TYPE_FITTING, TYPE_PIPE_LINE, TYPE_PIPE_RUN, TYPE_SIGNAL_LINE, TYPE_VALVE};
use crate::ui::style::pid_tokens::{ColorToken, NumberToken};
use crate::ui::wrap_bar::PosReport;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CategoryFilter {
    #[default]
    All,
    Equipment,
    Valve,
    Instrument,
    Pipe,
}

impl CategoryFilter {
    pub const ALL: [CategoryFilter; 5] = [
        CategoryFilter::All,
        CategoryFilter::Equipment,
        CategoryFilter::Valve,
        CategoryFilter::Instrument,
        CategoryFilter::Pipe,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Equipment => "设备",
            Self::Valve => "阀门",
            Self::Instrument => "仪表",
            Self::Pipe => "管线",
        }
    }

    pub fn matches(self, type_code: &str) -> bool {
        match self {
            Self::All => true,
            Self::Equipment => type_code == "EQUIPMENT" || type_code == "VESSEL" || type_code == "PUMP" || type_code == "TANK" || type_code == "HEAT_EXCHANGER",
            Self::Valve => type_code == TYPE_VALVE || type_code.starts_with("VALVE_"),
            Self::Instrument => type_code == "INSTRUMENT" || type_code.starts_with("INSTR"),
            Self::Pipe => type_code == TYPE_PIPE_LINE || type_code == TYPE_PIPE_RUN || type_code == TYPE_SIGNAL_LINE,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BatchMode {
    #[default]
    EditProp,
    Renumber,
}

pub const EDITABLE_FIELDS: [&str; 6] = [
    "名称",
    "规格",
    "管道等级",
    "公称直径",
    "绝热等级",
    "流体介质",
];

#[derive(Debug)]
pub struct State {
    pub category: CategoryFilter,
    pub query: String,
    pub selected: BTreeSet<Handle>,
    pub mode: BatchMode,
    pub target_field: String,
    pub target_value: String,
    pub preview_open: bool,
    pub renum_prefix: String,
    pub renum_start: i64,
    pub renum_step: i64,
    /// `(归属标签页 id, 修改前对象语义快照)`，严格防止跨标签页串写撤销。
    pub last_undo: Option<(u64, Vec<(Handle, PidAuthor)>)>,
    pub notice: Option<String>,
    pub error: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            category: CategoryFilter::All,
            query: String::new(),
            selected: BTreeSet::new(),
            mode: BatchMode::EditProp,
            target_field: "名称".to_owned(),
            target_value: String::new(),
            preview_open: false,
            renum_prefix: "V-".to_owned(),
            renum_start: 101,
            renum_step: 1,
            last_undo: None,
            notice: None,
            error: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    SetCategory(CategoryFilter),
    QueryChanged(String),
    ToggleRow(Handle),
    ToggleSelectAll,
    SetMode(BatchMode),
    SelectField(String),
    ValueChanged(String),
    RenumPrefixChanged(String),
    BumpRenumStart(i64),
    BumpRenumStep(i64),
    TogglePreview(bool),
    ApplyBatch,
    UndoLastBatch,
    LocateInEditor(Handle),
    GoToEditor,
}

fn send(msg: Message) -> AppMessage {
    AppMessage::PidShell(ShellMessage::Properties(msg))
}

pub(crate) const VIEW: Option<ViewFn> = Some(view);

struct ObjectRow {
    handle: Handle,
    type_code: String,
    kind_label: &'static str,
    tag_display: String,
    raw_tag: String,
    duplicated: bool,
    props: BTreeMap<String, String>,
}

fn kind_label_of(type_code: &str) -> &'static str {
    if type_code == TYPE_VALVE || type_code.starts_with("VALVE_") {
        "阀门"
    } else if type_code == "INSTRUMENT" || type_code.starts_with("INSTR") {
        "仪表"
    } else if type_code == TYPE_PIPE_LINE || type_code == TYPE_PIPE_RUN {
        "管线"
    } else if type_code == TYPE_SIGNAL_LINE {
        "信号"
    } else if type_code == TYPE_FITTING {
        "管件"
    } else {
        "设备"
    }
}

fn collect_rows(app: &OpenCADStudio) -> Vec<ObjectRow> {
    let i = app.active_tab;
    if i >= app.tabs.len() || app.tabs[i].is_start {
        return Vec::new();
    }
    let doc = &app.tabs[i].scene.document;
    let mut rows = Vec::new();
    for entity in doc.entities() {
        let handle = entity.common().handle;
        let Some(author) = PidAuthor::load(doc, handle) else {
            continue;
        };
        // 管段隶属管线，不在台账列表重复铺开
        if !author.owner.is_empty() && author.type_code == "PIPE_SEGMENT" {
            continue;
        }
        let (props, _) = split_props(&author.props);
        let tv = TagView::new(
            author.tag.clone(),
            author.tag_source.clone(),
            author.tag_status.clone(),
        );
        rows.push(ObjectRow {
            handle,
            kind_label: kind_label_of(&author.type_code),
            type_code: author.type_code,
            tag_display: tv.display,
            raw_tag: author.tag,
            duplicated: author.tag_status == "duplicated",
            props,
        });
    }
    rows
}

fn filtered_rows<'a>(rows: &'a [ObjectRow], st: &State) -> Vec<&'a ObjectRow> {
    let q = st.query.trim().to_ascii_lowercase();
    rows.iter()
        .filter(|r| st.category.matches(&r.type_code))
        .filter(|r| {
            if q.is_empty() {
                return true;
            }
            r.tag_display.to_ascii_lowercase().contains(&q)
                || r.type_code.to_ascii_lowercase().contains(&q)
                || r.kind_label.to_ascii_lowercase().contains(&q)
                || r.props
                    .values()
                    .any(|v| v.to_ascii_lowercase().contains(&q))
        })
        .collect()
}

fn compute_renumber_plan(rows: &[ObjectRow], st: &State) -> (Vec<(Handle, String, String)>, Option<String>) {
    let mut occupied: BTreeSet<String> = rows
        .iter()
        .filter(|r| !st.selected.contains(&r.handle) && !r.raw_tag.trim().is_empty())
        .map(|r| r.raw_tag.trim().to_owned())
        .collect();
    let prefix = st.renum_prefix.trim();
    let step = st.renum_step.max(1);
    let mut plan = Vec::new();
    let mut conflict = None;
    let mut idx = 0i64;
    for r in rows {
        if !st.selected.contains(&r.handle) {
            continue;
        }
        let next_num = st.renum_start + idx * step;
        let new_tag = format!("{prefix}{next_num:03}");
        if !occupied.insert(new_tag.clone()) {
            conflict = Some(format!("重编号试算冲突：位号「{new_tag}」已被其他对象占用。"));
        }
        plan.push((r.handle, r.raw_tag.clone(), new_tag));
        idx += 1;
    }
    (plan, conflict)
}

pub(crate) fn update(app: &mut OpenCADStudio, message: Message) -> Task<AppMessage> {
    match message {
        Message::SetCategory(cat) => {
            let (def_start, def_step) = app.pid_shell.tag_rules.renum_defaults(cat);
            let st = &mut app.pid_shell.properties;
            st.category = cat;
            st.renum_start = def_start;
            st.renum_step = def_step;
            Task::none()
        }
        Message::QueryChanged(q) => {
            app.pid_shell.properties.query = q;
            Task::none()
        }
        Message::ToggleRow(handle) => {
            let sel = &mut app.pid_shell.properties.selected;
            if !sel.remove(&handle) {
                sel.insert(handle);
            }
            app.pid_shell.properties.preview_open = false;
            app.pid_shell.properties.error = None;
            Task::none()
        }
        Message::ToggleSelectAll => {
            let rows = collect_rows(app);
            let visible: Vec<Handle> = filtered_rows(&rows, &app.pid_shell.properties)
                .into_iter()
                .map(|r| r.handle)
                .collect();
            let sel = &mut app.pid_shell.properties.selected;
            let all_selected = !visible.is_empty() && visible.iter().all(|h| sel.contains(h));
            if all_selected {
                for h in visible {
                    sel.remove(&h);
                }
            } else {
                for h in visible {
                    sel.insert(h);
                }
            }
            app.pid_shell.properties.preview_open = false;
            app.pid_shell.properties.error = None;
            Task::none()
        }
        Message::SetMode(mode) => {
            let cat = app.pid_shell.properties.category;
            let (def_start, def_step) = app.pid_shell.tag_rules.renum_defaults(cat);
            let st = &mut app.pid_shell.properties;
            st.mode = mode;
            if mode == BatchMode::Renumber {
                st.renum_start = def_start;
                st.renum_step = def_step;
            }
            st.preview_open = false;
            st.error = None;
            Task::none()
        }
        Message::SelectField(field) => {
            app.pid_shell.properties.target_field = field;
            app.pid_shell.properties.preview_open = false;
            Task::none()
        }
        Message::ValueChanged(v) => {
            app.pid_shell.properties.target_value = v;
            app.pid_shell.properties.error = None;
            Task::none()
        }
        Message::RenumPrefixChanged(p) => {
            app.pid_shell.properties.renum_prefix = p;
            app.pid_shell.properties.error = None;
            Task::none()
        }
        Message::BumpRenumStart(delta) => {
            let st = &mut app.pid_shell.properties;
            st.renum_start = (st.renum_start + delta).max(1);
            Task::none()
        }
        Message::BumpRenumStep(delta) => {
            let st = &mut app.pid_shell.properties;
            st.renum_step = (st.renum_step + delta).clamp(1, 50);
            Task::none()
        }
        Message::TogglePreview(open) => {
            app.pid_shell.properties.preview_open = open;
            app.pid_shell.properties.error = None;
            Task::none()
        }
        Message::ApplyBatch => {
            if app.refuse_if_readonly("PIDSETPROP") {
                app.pid_shell.properties.error =
                    Some("当前会话为只读模式，禁止批量修改工程属性。".to_owned());
                return Task::none();
            }
            let ti = app.active_tab;
            if ti >= app.tabs.len() || app.tabs[ti].is_start {
                app.pid_shell.properties.error = Some("当前未打开可编辑图纸。".to_owned());
                return Task::none();
            }
            let rows = collect_rows(app);
            let selected_handles: Vec<Handle> = rows
                .iter()
                .filter(|r| app.pid_shell.properties.selected.contains(&r.handle))
                .map(|r| r.handle)
                .collect();
            if selected_handles.is_empty() {
                app.pid_shell.properties.error = Some("请至少勾选 1 个对象后再应用修改。".to_owned());
                return Task::none();
            }

            let backups: Vec<(Handle, PidAuthor)> = selected_handles
                .iter()
                .filter_map(|h| PidAuthor::load(&app.tabs[ti].scene.document, *h).map(|a| (*h, a)))
                .collect();

            match app.pid_shell.properties.mode {
                BatchMode::EditProp => {
                    let field_name = app.pid_shell.properties.target_field.trim().to_owned();
                    let val = app.pid_shell.properties.target_value.trim().to_owned();
                    if field_name.is_empty() || val.is_empty() {
                        app.pid_shell.properties.error =
                            Some("请选择目标属性并输入新值后再应用。".to_owned());
                        return Task::none();
                    }
                    let prop_key = if field_name == "位号" {
                        TAG_FIELD.to_owned()
                    } else {
                        format!("{PROPS_FIELD_PREFIX}{field_name}")
                    };
                    if app.commit_pid_author_property(ti, &selected_handles, &prop_key, &val) {
                        app.refresh_properties();
                        let tab_id = app.tabs[ti].id;
                        let count = backups.len();
                        let st = &mut app.pid_shell.properties;
                        st.last_undo = Some((tab_id, backups));
                        st.preview_open = false;
                        st.error = None;
                        st.notice = Some(format!(
                            "已将 {count} 个对象的「{field_name}」批量更新为「{val}」（支持整批撤回）。"
                        ));
                    } else {
                        app.pid_shell.properties.error =
                            Some("选中的对象当前未携带可改写的属性记录，未产生改动。".to_owned());
                    }
                }
                BatchMode::Renumber => {
                    let (plan, conflict) = compute_renumber_plan(&rows, &app.pid_shell.properties);
                    if let Some(msg) = conflict {
                        app.pid_shell.properties.error = Some(msg);
                        return Task::none();
                    }
                    let count = plan.len();
                    for (handle, _, new_tag) in plan {
                        if let Some(mut author) =
                            PidAuthor::load(&app.tabs[ti].scene.document, handle)
                        {
                            author.tag = new_tag;
                            author.tag_source = "manual".to_owned();
                            author.tag_status = "ok".to_owned();
                            author.store(&mut app.tabs[ti].scene.document, handle);
                        }
                    }
                    app.tabs[ti].dirty = true;
                    app.tabs[ti].scene.bump_geometry();
                    app.refresh_properties();
                    let tab_id = app.tabs[ti].id;
                    let st = &mut app.pid_shell.properties;
                    st.last_undo = Some((tab_id, backups));
                    st.preview_open = false;
                    st.error = None;
                    st.notice = Some(format!(
                        "已按规则完成 {count} 个对象的批量重编号（支持整批撤回）。"
                    ));
                }
            }
            Task::none()
        }
        Message::UndoLastBatch => {
            let ti = app.active_tab;
            if ti >= app.tabs.len() || app.tabs[ti].is_start {
                return Task::none();
            }
            let active_tab_id = app.tabs[ti].id;
            let Some((undo_tab_id, _)) = app.pid_shell.properties.last_undo.as_ref() else {
                return Task::none();
            };
            if *undo_tab_id != active_tab_id {
                app.pid_shell.properties.error = Some(
                    "最近一次批量修改记录属于其他图纸标签页，请切回原图纸后再撤回。".to_owned(),
                );
                return Task::none();
            }
            let Some((_, backups)) = app.pid_shell.properties.last_undo.take() else {
                return Task::none();
            };
            let count = backups.len();
            if count == 0 {
                return Task::none();
            }
            for (handle, prev) in backups {
                prev.store(&mut app.tabs[ti].scene.document, handle);
            }
            app.tabs[ti].dirty = true;
            app.tabs[ti].scene.bump_geometry();
            app.refresh_properties();
            app.pid_shell.properties.notice = Some(format!("已整批撤回最近一次对 {count} 个对象的修改。"));
            app.pid_shell.properties.error = None;
            Task::none()
        }
        Message::LocateInEditor(handle) => {
            let _ = app.show_pid_screen(PidScreen::Editor);
            let ti = app.active_tab;
            if ti < app.tabs.len() && !app.tabs[ti].is_start {
                app.tabs[ti].scene.deselect_all();
                app.tabs[ti].scene.select_entities(&[handle]);
                let _ = app.tabs[ti].scene.zoom_to_entities(&[handle]);
                app.refresh_properties();
            }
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
    let st = &app.pid_shell.properties;
    let radius = NumberToken::RadiusSm.value(theme);
    let active_tab_id = app
        .tabs
        .get(app.active_tab)
        .filter(|t| !t.is_start)
        .map(|t| t.id);
    let can_undo_here = st
        .last_undo
        .as_ref()
        .is_some_and(|(tab_id, rows)| !rows.is_empty() && Some(*tab_id) == active_tab_id);
    let all_rows = collect_rows(app);
    let visible = filtered_rows(&all_rows, st);

    let mut filter_bar = row![].spacing(6);
    for cat in CategoryFilter::ALL {
        let active = st.category == cat;
        filter_bar = filter_bar.push(
            button(badge(
                theme,
                cat.label(),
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
            .on_press(send(Message::SetCategory(cat))),
        );
    }

    let header = container(
        row![
            column![
                text("批量属性")
                    .size(18)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.color(theme)),
                text(format!(
                    "当前图纸工艺台账 · 共 {} 个工艺对象 / 已勾选 {} 项",
                    all_rows.len(),
                    st.selected.len()
                ))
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
                    "撤销上次修改",
                    None,
                    ButtonTone::Secondary,
                    can_undo_here.then(|| send(Message::UndoLastBatch)),
                ),
                if can_undo_here {
                    "将当前图纸最近一次批量改写或重编号整批还原"
                } else if st.last_undo.is_some() {
                    "撤销快照属于其他图纸标签页：请切回原图纸后再撤回"
                } else {
                    "暂无可撤回修改：请先在当前图纸执行一次批量修改"
                },
                Position::Bottom,
            ),
            pid_tooltip(
                theme,
                action_button(
                    theme,
                    "返回编辑器",
                    Some(include_bytes!("../../../assets/icons/ui/arrow_long_right.svg")),
                    ButtonTone::Subtle,
                    Some(send(Message::GoToEditor)),
                ),
                "返回绘图编辑器画布",
                Position::Bottom,
            ),
        ]
        .spacing(10)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([14, 24])
    .style(move |_| panel_style(theme));

    if all_rows.is_empty() {
        let empty = container(
            container(
                column![
                    text("暂无待汇总的工艺对象")
                        .size(16)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(ColorToken::TextPrimary.color(theme)),
                    text("当前图纸尚未识别或绘制设备、阀门、仪表与管线对象。请先前往绘图画布创建对象。")
                        .size(12)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.color(theme)),
                    action_button(
                        theme,
                        "前往绘图画布",
                        None,
                        ButtonTone::Primary,
                        Some(send(Message::GoToEditor)),
                    ),
                ]
                .spacing(12)
                .align_x(alignment::Horizontal::Center),
            )
            .width(Length::Fixed(520.0))
            .padding(28)
            .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border)),
        )
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill);

        return PosReport::owned(
            "PID_EDIT:properties".to_owned(),
            column![header, empty].width(Fill).height(Fill),
        )
        .into();
    }

    let all_checked = !visible.is_empty() && visible.iter().all(|r| st.selected.contains(&r.handle));
    let toolbar = container(
        row![
            checkbox(all_checked)
                .label("全选当前结果")
                .size(14)
                .text_size(12)
                .font(ui_font(theme, font::Weight::Medium))
                .on_toggle(|_| send(Message::ToggleSelectAll)),
            filter_bar,
            Space::new().width(Fill),
            text_input("搜索位号、名称、等级或介质…", &st.query)
                .size(12)
                .padding([6, 10])
                .style(move |general, status| input_style(theme, general, status))
                .on_input(|v| send(Message::QueryChanged(v)))
                .width(Length::Fixed(240.0)),
        ]
        .spacing(12)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([10, 16])
    .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border));

    let mut table = column![toolbar].spacing(8).width(Fill);
    if let Some(ref msg) = st.notice {
        table = table.push(
            container(
                text(msg)
                    .size(12)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::Success.color(theme)),
            )
            .width(Fill)
            .padding([10, 14])
            .style(move |_| card_style(theme, ColorToken::SuccessSoft, ColorToken::Success)),
        );
    }
    if let Some(ref err) = st.error {
        table = table.push(
            container(
                text(err)
                    .size(12)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::Danger.color(theme)),
            )
            .width(Fill)
            .padding([10, 14])
            .style(move |_| card_style(theme, ColorToken::DangerSoft, ColorToken::Danger)),
        );
    }

    for r in &visible {
        let checked = st.selected.contains(&r.handle);
        let h = r.handle;
        let name_val = r.props.get("名称").cloned().unwrap_or_else(|| "—".to_owned());
        let spec_val = r.props.get("规格").cloned().unwrap_or_else(|| {
            r.props
                .get("管道等级")
                .cloned()
                .unwrap_or_else(|| "—".to_owned())
        });
        let dn_val = r
            .props
            .get("公称直径")
            .cloned()
            .unwrap_or_else(|| "—".to_owned());
        let tag_show = if r.tag_display.trim().is_empty() {
            "未命名位号".to_owned()
        } else {
            r.tag_display.clone()
        };

        table = table.push(
            container(
                row![
                    checkbox(checked)
                        .label("")
                        .size(14)
                        .on_toggle(move |_| send(Message::ToggleRow(h))),
                    badge(
                        theme,
                        r.kind_label,
                        ColorToken::TextSecondary,
                        ColorToken::BgRaised,
                        false,
                    ),
                    text(tag_show)
                        .size(12.5)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(if r.duplicated {
                            ColorToken::Danger
                        } else {
                            ColorToken::TextPrimary
                        }
                        .color(theme))
                        .width(Length::Fixed(140.0)),
                    text(format!("名称：{name_val} · 规格/等级：{spec_val} · 直径：{dn_val}"))
                        .size(12)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.color(theme))
                        .width(Fill),
                    action_button(
                        theme,
                        "定位",
                        None,
                        ButtonTone::Subtle,
                        Some(send(Message::LocateInEditor(h))),
                    ),
                ]
                .spacing(10)
                .align_y(alignment::Vertical::Center),
            )
            .width(Fill)
            .padding([10, 14])
            .style(move |_| {
                card_style(
                    theme,
                    ColorToken::BgPanel,
                    if checked {
                        ColorToken::Accent
                    } else {
                        ColorToken::Border
                    },
                )
            }),
        );
    }

    let mut preview_box: Option<Element<'_, AppMessage>> = None;
    let can_apply = match st.mode {
        BatchMode::EditProp => {
            !st.selected.is_empty()
                && !st.target_field.trim().is_empty()
                && !st.target_value.trim().is_empty()
        }
        BatchMode::Renumber => !st.selected.is_empty() && !st.renum_prefix.trim().is_empty(),
    };

    if st.preview_open && !st.selected.is_empty() {
        let mut preview_lines = column![].spacing(4);
        match st.mode {
            BatchMode::EditProp => {
                for r in all_rows.iter().filter(|r| st.selected.contains(&r.handle)).take(6) {
                    let before = if st.target_field == "位号" {
                        r.raw_tag.clone()
                    } else {
                        r.props
                            .get(st.target_field.as_str())
                            .cloned()
                            .unwrap_or_else(|| "（空）".to_owned())
                    };
                    preview_lines = preview_lines.push(
                        text(format!(
                            "{} [{}]：{} → {}",
                            if r.raw_tag.is_empty() { "未编号" } else { r.raw_tag.as_str() },
                            st.target_field,
                            before,
                            st.target_value.trim()
                        ))
                        .size(11.5)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextPrimary.color(theme)),
                    );
                }
            }
            BatchMode::Renumber => {
                let (plan, conflict) = compute_renumber_plan(&all_rows, st);
                if let Some(ref c) = conflict {
                    preview_lines = preview_lines.push(
                        text(c.clone())
                            .size(11.5)
                            .font(ui_font(theme, font::Weight::Semibold))
                            .color(ColorToken::Danger.color(theme)),
                    );
                }
                for (_, old_tag, new_tag) in plan.into_iter().take(6) {
                    preview_lines = preview_lines.push(
                        text(format!(
                            "{} → {}",
                            if old_tag.is_empty() { "（空位号）" } else { old_tag.as_str() },
                            new_tag
                        ))
                        .size(11.5)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextPrimary.color(theme)),
                    );
                }
            }
        }
        preview_box = Some(
            container(
                column![
                    text(format!("改前影响预览（已选 {} 个对象）", st.selected.len()))
                        .size(12)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(ColorToken::Accent.color(theme)),
                    preview_lines,
                ]
                .spacing(6),
            )
            .width(Fill)
            .padding([10, 14])
            .style(move |_| card_style(theme, ColorToken::AccentSoft, ColorToken::Accent))
            .into(),
        );
    }

    let mut field_chips = row![].spacing(6);
    for f in EDITABLE_FIELDS {
        let active = st.target_field == f;
        field_chips = field_chips.push(
            button(badge(
                theme,
                f,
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
            .on_press(send(Message::SelectField(f.to_owned()))),
        );
    }

    let controls = match st.mode {
        BatchMode::EditProp => row![
            field_chips,
            text_input("输入批量目标值…", &st.target_value)
                .size(12)
                .padding([6, 10])
                .style(move |general, status| input_style(theme, general, status))
                .on_input(|v| send(Message::ValueChanged(v)))
                .width(Length::Fixed(200.0)),
        ]
        .spacing(10)
        .align_y(alignment::Vertical::Center),
        BatchMode::Renumber => row![
            text("前缀")
                .size(12)
                .font(ui_font(theme, font::Weight::Medium))
                .color(ColorToken::TextSecondary.color(theme)),
            text_input("例如 V-", &st.renum_prefix)
                .size(12)
                .padding([6, 8])
                .style(move |general, status| input_style(theme, general, status))
                .on_input(|v| send(Message::RenumPrefixChanged(v)))
                .width(Length::Fixed(90.0)),
            badge(
                theme,
                format!("起始 {:03}", st.renum_start),
                ColorToken::Accent,
                ColorToken::AccentSoft,
                false,
            ),
            action_button(theme, "-10", None, ButtonTone::Subtle, Some(send(Message::BumpRenumStart(-10)))),
            action_button(theme, "+10", None, ButtonTone::Subtle, Some(send(Message::BumpRenumStart(10)))),
            badge(
                theme,
                format!("步长 {}", st.renum_step),
                ColorToken::TextSecondary,
                ColorToken::BgRaised,
                false,
            ),
            action_button(theme, "-1", None, ButtonTone::Subtle, Some(send(Message::BumpRenumStep(-1)))),
            action_button(theme, "+1", None, ButtonTone::Subtle, Some(send(Message::BumpRenumStep(1)))),
        ]
        .spacing(8)
        .align_y(alignment::Vertical::Center),
    };

    let mut bottom_col = column![].spacing(10);
    if let Some(p) = preview_box {
        bottom_col = bottom_col.push(p);
    }
    bottom_col = bottom_col.push(
        row![
            button(
                container(
                    text("批量改值")
                        .size(12)
                        .font(ui_font(theme, font::Weight::Medium))
                        .color(if st.mode == BatchMode::EditProp {
                            ColorToken::Accent
                        } else {
                            ColorToken::TextSecondary
                        }
                        .color(theme)),
                )
                .padding([5, 10])
                .style(move |_| surface_style(
                    theme,
                    if st.mode == BatchMode::EditProp {
                        ColorToken::AccentSoft
                    } else {
                        ColorToken::BgRaised
                    },
                    None,
                    radius,
                )),
            )
            .padding(0)
            .style(bare_button)
            .on_press(send(Message::SetMode(BatchMode::EditProp))),
            button(
                container(
                    text("批量重编号")
                        .size(12)
                        .font(ui_font(theme, font::Weight::Medium))
                        .color(if st.mode == BatchMode::Renumber {
                            ColorToken::Accent
                        } else {
                            ColorToken::TextSecondary
                        }
                        .color(theme)),
                )
                .padding([5, 10])
                .style(move |_| surface_style(
                    theme,
                    if st.mode == BatchMode::Renumber {
                        ColorToken::AccentSoft
                    } else {
                        ColorToken::BgRaised
                    },
                    None,
                    radius,
                )),
            )
            .padding(0)
            .style(bare_button)
            .on_press(send(Message::SetMode(BatchMode::Renumber))),
            controls,
            Space::new().width(Fill),
            pid_tooltip(
                theme,
                action_button(
                    theme,
                    if st.preview_open { "收起预览" } else { "预览修改" },
                    None,
                    ButtonTone::Secondary,
                    (!st.selected.is_empty()).then(|| send(Message::TogglePreview(!st.preview_open))),
                ),
                if st.selected.is_empty() {
                    "请先在上方表格至少勾选 1 个工艺对象"
                } else {
                    "展开或收起修改前/后的逐项对比预览"
                },
                Position::Top,
            ),
            pid_tooltip(
                theme,
                action_button(
                    theme,
                    if st.mode == BatchMode::EditProp { "确认应用" } else { "应用重编号" },
                    Some(include_bytes!("../../../assets/icons/ui/save.svg")),
                    ButtonTone::Primary,
                    can_apply.then(|| send(Message::ApplyBatch)),
                ),
                if can_apply {
                    "原子写入全部已勾选对象，并记录可整批撤回快照"
                } else if st.selected.is_empty() {
                    "未勾选任何对象：请至少勾选 1 个对象"
                } else {
                    "请填写有效的目标新值或重编号前缀"
                },
                Position::Top,
            ),
        ]
        .spacing(10)
        .align_y(alignment::Vertical::Center),
    );

    let bottom_bar = container(bottom_col)
        .width(Fill)
        .padding([12, 24])
        .style(move |_| panel_style(theme));

    PosReport::owned(
        "PID_EDIT:properties".to_owned(),
        column![
            header,
            scrollable(table.padding(24)).width(Fill).height(Fill),
            bottom_bar,
        ]
        .width(Fill)
        .height(Fill),
    )
    .into()
}
