//! 第二工作区「绘图编辑」· 批量属性台账与批量改值/重编号（E03）。
//! 读取活动图纸的工艺语义对象，支持类别/关键词筛选、多行勾选、修改前影响预览、
//! 原子批量改写及一键撤回。

use crate::app::pid_shell::appearance::InterfaceColor;
use std::collections::{BTreeMap, BTreeSet};

use super::project_index;
use document::{Document, Handle};
use iced::widget::{
    button, checkbox, column, container, row, scrollable, text, text_input, tooltip::Position,
    Space,
};
use iced::{alignment, font, Element, Fill, Length, Task};
use std::hash::{DefaultHasher, Hash, Hasher};

use super::style::{
    action_button, badge, bare_button, card_style, input_style, panel_style, pid_tooltip,
    surface_style, ui_font, ButtonTone,
};
use super::{Message as ShellMessage, PidScreen, ViewFn};
use crate::app::commands::pidprops::PROPS_FIELD_PREFIX;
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
    pub selected: BTreeSet<RowKey>,
    preview_stamp: Option<u64>,
    pub mode: BatchMode,
    pub target_field: String,
    pub target_value: String,
    pub preview_open: bool,
    pub renum_prefix: String,
    pub renum_start: i64,
    pub renum_step: i64,
    pub last_undo: Option<UndoGroup>,
    pub notice: Option<String>,
    pub error: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            category: CategoryFilter::All,
            query: String::new(),
            selected: BTreeSet::new(),
            preview_stamp: None,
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
    ToggleRow(RowKey),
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
    LocateInEditor(RowKey),
    GoToEditor,
}

fn send(msg: Message) -> AppMessage {
    AppMessage::PidShell(ShellMessage::Properties(msg))
}

pub(crate) const VIEW: Option<ViewFn> = Some(view);

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RowKey { tab: Option<u64>, handle: Handle }
#[derive(Debug)]
pub struct UndoGroup { scope:project_index::Scope, origin: u64, steps: Vec<(u64,u64,usize)>, count: usize }
#[derive(Debug)]
pub(super) struct ObjectRow {
    key: RowKey,
    drawing: String,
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

pub(super) fn append_rows(rows: &mut Vec<ObjectRow>, doc: &Document, drawing: &str, tab: Option<u64>) {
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
            key: RowKey {tab,handle}, drawing: drawing.to_owned(),
            kind_label: kind_label_of(&author.type_code),
            type_code: author.type_code,
            tag_display: tv.display,
            raw_tag: author.tag,
            duplicated: author.tag_status == "duplicated",
            props,
        });
    }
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

fn compute_renumber_plan(rows: &[ObjectRow], st: &State) -> (Vec<(RowKey, String, String)>, Option<String>) {
    let mut occupied: BTreeSet<String> = rows
        .iter()
        .filter(|r| !st.selected.contains(&r.key) && !r.raw_tag.trim().is_empty())
        .map(|r| r.raw_tag.trim().to_owned())
        .collect();
    let prefix = st.renum_prefix.trim();
    let step = st.renum_step.max(1);
    let mut plan = Vec::new();
    let mut conflict = None;
    let mut idx = 0i64;
    for r in rows {
        if !st.selected.contains(&r.key) {
            continue;
        }
        let Some(next_num) = idx.checked_mul(step).and_then(|v| st.renum_start.checked_add(v)) else {
            return (Vec::new(), Some("编号超出有效范围".into()));
        };
        let new_tag = format!("{prefix}{next_num:03}");
        if !occupied.insert(new_tag.clone()) {
            conflict = Some(format!("重编号试算冲突：位号「{new_tag}」已被其他对象占用。"));
        }
        plan.push((r.key, r.raw_tag.clone(), new_tag));
        idx += 1;
    }
    (plan, conflict)
}

fn available(app: &OpenCADStudio, key: RowKey, tag: &str) -> bool {
    key.tab.is_some_and(|t|project_index::editable(app,t,tag))
}

fn preview_stamp(app: &OpenCADStudio, rows: &[ObjectRow]) -> u64 {
    let st=&app.pid_shell.properties;
    let mut h=DefaultHasher::new();
    (app.pid_shell.project_index.scope, &st.selected, st.mode==BatchMode::Renumber,
        &st.target_field,&st.target_value,&st.renum_prefix,st.renum_start,st.renum_step).hash(&mut h);
    for r in rows {
        if st.selected.contains(&r.key) || st.mode==BatchMode::Renumber {
            (&r.key,&r.drawing,&r.type_code,&r.raw_tag,&r.props).hash(&mut h);
        }
    }
    h.finish()
}

fn undo_steps(app:&mut OpenCADStudio, steps:&[(u64,u64,usize)]) -> Result<(),String> {
    let original=app.active_tab;
    let mut positions=Vec::new();
    for &(id,rev,len) in steps {
        let i=app.tabs.iter().position(|t|t.id==id && !t.is_start).ok_or("原图纸已关闭，未撤回任何图纸")?;
        app.finish_pending_history(i);
        if app.tabs[i].edit_revision!=rev || app.tabs[i].history.undo_stack.len()!=len
            || len==0 || app.refuses_history_replay(i,"批量撤回") || app.claim_refuses_replay(i,true,1) {
            return Err("原图纸已被后续编辑、锁定或变为只读，未撤回任何图纸。".into());
        }
        positions.push(i);
    }
    for i in positions.into_iter().rev() {app.active_tab=i; app.undo_steps_reported(1,false);}
    app.active_tab=original;
    app.refresh_properties();
    Ok(())
}

fn apply_batch(app: &mut OpenCADStudio) -> Result<(), String> {
    let scope = project_index::fresh_snapshot(app)?;
    scope.check_batch_masters()?;
    let rows = &scope.rows;
    let st = &app.pid_shell.properties;
    if !st.preview_open || st.preview_stamp != Some(preview_stamp(app, rows)) {
        return Err("所选对象、范围或值已变化，请先重新预览。".into());
    }
    let selected: Vec<_> = rows
        .iter()
        .filter(|r| st.selected.contains(&r.key))
        .collect();
    if selected.is_empty() || selected.len() != st.selected.len() {
        return Err("所选对象已离开范围或不存在，请重新勾选。".into());
    }
    let origin = app.tabs[app.active_tab].id;
    let mode = st.mode;
    let field = st.target_field.trim().to_owned();
    let value = st.target_value.trim().to_owned();
    if mode == BatchMode::EditProp
        && (value.is_empty() || !EDITABLE_FIELDS.contains(&field.as_str()))
    {
        return Err("请选择允许修改的字段并填写新值。".into());
    }
    let targets: BTreeMap<RowKey, String> = if mode == BatchMode::Renumber {
        if st.renum_prefix.trim().is_empty() {
            return Err("编号前缀不能为空".into());
        }
        let (plan, conflict) = compute_renumber_plan(rows, st);
        if let Some(e) = conflict {
            return Err(e);
        }
        plan.into_iter().map(|(key, _, tag)| (key, tag)).collect()
    } else {
        BTreeMap::new()
    };
    let mut groups = BTreeMap::<usize, Vec<(Handle, String)>>::new();
    for row in selected {
        let next = targets.get(&row.key).map(String::as_str).unwrap_or("");
        if !available(app, row.key, &row.raw_tag) || !available(app, row.key, next) {
            return Err(format!(
                "{} 的对象未打开、只读或被占用；未写入任何图纸。",
                row.drawing
            ));
        }
        let i = app
            .tabs
            .iter()
            .position(|t| Some(t.id) == row.key.tab)
            .ok_or("目标图纸已关闭")?;
        if app.refuses_step(i) {
            return Err(format!("{} 为只读图纸", row.drawing));
        }
        let handle = row.key.handle;
        let actual = PidAuthor::load(&app.tabs[i].scene.document, handle)
            .ok_or("对象已不存在，请重新预览")?;
        if mode == BatchMode::EditProp && split_props(&actual.props).0.get(&field) == Some(&value) {
            continue;
        }
        if mode == BatchMode::Renumber && actual.tag == next && actual.tag_status == "ok" {
            continue;
        }
        groups.entry(i).or_default().push((handle, next.to_owned()));
    }
    if groups.is_empty() {
        return Err("已选对象无实际变化，未写入任何图纸。".into());
    }
    if app.graph_undo_open {
        return Err("请先完成当前编辑命令，再应用批量修改。".into());
    }
    let count = groups.values().map(Vec::len).sum::<usize>();
    let sheets = groups.len();
    // A server may reject a collaboration write after this UI transaction. Never promise an
    // atomic multi-drawing edit across an independently controlled collaboration session.
    if sheets > 1
        && groups.keys().any(|&i| {
            let tid = app.tabs[i].id;
            app.drawing_sessions.iter().any(|s| s.tab == tid)
                || (app.collab.wanted()
                    && (app.collab.document == Some(tid) || app.collab.document.is_none()))
        })
    {
        return Err("协同图纸须按单图应用，不能合并为跨图事务。".into());
    }
    let mut receipts = Vec::new();
    for (i, items) in groups {
        app.finish_pending_history(i);
        let before = app.tabs[i].edit_revision;
        let handles: Vec<_> = items.iter().map(|(h, _)| *h).collect();
        match mode {
            BatchMode::EditProp => {
                app.commit_pid_author_property(
                    i,
                    &handles,
                    &format!("{PROPS_FIELD_PREFIX}{field}"),
                    &value,
                );
            }
            BatchMode::Renumber => {
                app.push_undo_snapshot(i, "批量重编号");
                for (h, tag) in items {
                    let mut a = PidAuthor::load(&app.tabs[i].scene.document, h)
                        .expect("preflighted author");
                    a.tag = tag;
                    a.tag_source = "manual".into();
                    a.tag_status = "ok".into();
                    a.store(&mut app.tabs[i].scene.document, h);
                }
                let _ = crate::io::pid_convert::promote::sync_edited_canvas_tags(
                    &mut app.tabs[i].scene.document,
                    &handles,
                );
                app.tabs[i].dirty = true;
            }
        }
        app.finish_pending_history(i);
        let t = &mut app.tabs[i];
        if t.edit_revision == before || t.history.undo_stack.is_empty() {
            undo_steps(app, &receipts)?;
            return Err("写入未被该图接受，已撤回本批之前的改动。".into());
        }
        t.scene.bump_geometry();
        receipts.push((t.id, t.edit_revision, t.history.undo_stack.len()));
    }
    app.refresh_properties();
    let st = &mut app.pid_shell.properties;
    st.last_undo = Some(UndoGroup {
        scope: scope.scope,
        origin,
        steps: receipts,
        count,
    });
    st.preview_open = false;
    st.preview_stamp = None;
    st.notice=Some(match mode {
        BatchMode::EditProp=>format!("已将 {sheets} 张图的 {count} 个对象的「{field}」批量更新为「{value}」（支持整批撤回）。"),
        BatchMode::Renumber=>format!("已对 {sheets} 张图的 {count} 个对象完成批量重编号（支持整批撤回）。"),
    });
    Ok(())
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
        Message::ToggleRow(key) => {
            let Ok(scope)=project_index::snapshot(app) else {return Task::none();};
            if let Some(row)=scope.rows.iter().find(|r|r.key==key && available(app,r.key,&r.raw_tag)) {
                let sel=&mut app.pid_shell.properties.selected;
                sel.retain(|k|scope.rows.iter().any(|r|r.key==*k));
                if !sel.remove(&row.key) {sel.insert(row.key);}
            }
            app.pid_shell.properties.preview_open=false;
            Task::none()
        }
        Message::ToggleSelectAll => {
            let Ok(scope)=project_index::snapshot(app) else {return Task::none();};
            let visible:Vec<_>=filtered_rows(&scope.rows,&app.pid_shell.properties).into_iter()
                .filter(|r|available(app,r.key,&r.raw_tag)).map(|r|r.key).collect();
            let sel=&mut app.pid_shell.properties.selected;
            sel.retain(|k|scope.rows.iter().any(|r|r.key==*k));
            if !visible.is_empty() && visible.iter().all(|k|sel.contains(k)) {
                for k in visible {sel.remove(&k);}
            } else {sel.extend(visible);}
            app.pid_shell.properties.preview_open=false;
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
            app.pid_shell.properties.preview_open = false;
            app.pid_shell.properties.error = None;
            Task::none()
        }
        Message::RenumPrefixChanged(p) => {
            app.pid_shell.properties.renum_prefix = p;
            app.pid_shell.properties.preview_open = false;
            app.pid_shell.properties.error = None;
            Task::none()
        }
        Message::BumpRenumStart(delta) => {
            let st = &mut app.pid_shell.properties;
            st.renum_start = (st.renum_start + delta).max(1);
            st.preview_open = false;
            Task::none()
        }
        Message::BumpRenumStep(delta) => {
            let st = &mut app.pid_shell.properties;
            st.renum_step = (st.renum_step + delta).clamp(1, 50);
            st.preview_open = false;
            Task::none()
        }
        Message::TogglePreview(open) => {
            let stamp=open.then(||project_index::snapshot(app).ok()).flatten().map(|s|preview_stamp(app,&s.rows));
            let st=&mut app.pid_shell.properties;
            st.preview_open=stamp.is_some();
            st.preview_stamp=stamp;
            st.error=None;
            Task::none()
        }
        Message::ApplyBatch => {
            let error=apply_batch(app).err();
            app.pid_shell.properties.error=error;
            Task::none()
        }
        Message::UndoLastBatch => {
            let Some(group)=app.pid_shell.properties.last_undo.as_ref() else {return Task::none();};
            if app.tabs.get(app.active_tab).map(|t|t.id)!=Some(group.origin) || group.scope!=app.pid_shell.project_index.scope {
                app.pid_shell.properties.error=Some("最近一次批量修改属于其他图纸标签页或范围，请切回操作发起页及原范围。".into());
                return Task::none();
            }
            let steps=group.steps.clone(); let count=group.count;
            match undo_steps(app,&steps) {
                Ok(())=>{let st=&mut app.pid_shell.properties;st.last_undo=None;st.error=None;
                    st.notice=Some(format!("已整批撤回 {} 张图、{count} 个对象的修改。",steps.len()));}
                Err(e)=>app.pid_shell.properties.error=Some(e),
            }
            Task::none()
        }
        Message::LocateInEditor(key) => {
            if let Some(i)=app.tabs.iter().position(|t|Some(t.id)==key.tab && !t.is_start) {
                let _=app.update(AppMessage::TabSwitch(i)); let _=app.show_pid_screen(PidScreen::Editor);
                app.tabs[i].scene.deselect_all();app.tabs[i].scene.select_entities(&[key.handle]);
                let _=app.tabs[i].scene.zoom_to_entities(&[key.handle]);app.refresh_properties();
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
        .is_some_and(|g| !g.steps.is_empty() && Some(g.origin) == active_tab_id && g.scope==app.pid_shell.project_index.scope);
    let snap=match project_index::snapshot(app) {
        Ok(s)=>s,
        Err(reason)=>return column![text("批量属性"),project_index::scope_bar(app),text(format!("范围不可读取：{reason}；未写入任何图纸。"))].spacing(8).into(),
    };
    let all_rows=&snap.rows;
    let visible = filtered_rows(all_rows, st);
    let selected_count=all_rows.iter().filter(|r|st.selected.contains(&r.key)).count();
    let selected_drawings=all_rows.iter().filter(|r|st.selected.contains(&r.key)).map(|r|r.drawing.as_str()).collect::<BTreeSet<_>>().len();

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
                    .size(23)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.ui(theme)),
                text(format!(
                    "{} · {} 张图 / 共 {} 个工艺对象 / 已勾选 {} 项",
                    snap.scope.label(),
                    snap.summaries.len(),
                    all_rows.len(),
                    selected_count
                ))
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
                    "撤销上次修改",
                    None,
                    ButtonTone::Secondary,
                    can_undo_here.then(|| send(Message::UndoLastBatch)),
                ),
                if can_undo_here {
                    "将上次操作明确勾选的图纸与对象整批还原"
                } else if st.last_undo.is_some() {
                    "请回到发起编辑的原图纸和范围后整批撤回"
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
    .padding([8, 16]);

    let header = column![header, project_index::scope_bar(app)].spacing(6);
    if all_rows.is_empty() {
        let empty = container(
            container(
                column![
                    text("暂无待汇总的工艺对象")
                        .size(16)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(ColorToken::TextPrimary.ui(theme)),
                    text("当前图纸尚未识别或绘制设备、阀门、仪表与管线对象。请先前往绘图画布创建对象。")
                        .size(12)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.ui(theme)),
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

    let editable:Vec<_>=visible.iter().filter(|r|available(app,r.key,&r.raw_tag)).collect();
    let all_checked=!editable.is_empty() && editable.iter().all(|r|st.selected.contains(&r.key));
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
                    .color(ColorToken::Success.ui(theme)),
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
                    .color(ColorToken::Danger.ui(theme)),
            )
            .width(Fill)
            .padding([10, 14])
            .style(move |_| card_style(theme, ColorToken::DangerSoft, ColorToken::Danger)),
        );
    }

    for r in &visible {
        let checked = st.selected.contains(&r.key);
        let h = r.key;
        let editable=available(app,h,&r.raw_tag);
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
                        .on_toggle_maybe(editable.then_some(move |_| send(Message::ToggleRow(h)))),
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
                        .color(
                            if r.duplicated {
                                ColorToken::Danger
                            } else {
                                ColorToken::TextPrimary
                            }
                            .color(theme)
                        )
                        .width(Length::Fixed(140.0)),
                    text(format!(
                        "{} · {}名称：{name_val} · 规格/等级：{spec_val} · 直径：{dn_val}",
                        r.drawing,
                        if editable { "" } else { "只读 · " }
                    ))
                    .size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.ui(theme))
                    .width(Fill),
                    action_button(
                        theme,
                        "定位",
                        None,
                        ButtonTone::Subtle,
                        h.tab.map(|_| send(Message::LocateInEditor(h))),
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
            selected_count>0
                && !st.target_field.trim().is_empty()
                && !st.target_value.trim().is_empty()
        }
        BatchMode::Renumber => selected_count>0 && !st.renum_prefix.trim().is_empty(),
    };

    if st.preview_open && selected_count>0 {
        let mut preview_lines = column![].spacing(4);
        match st.mode {
            BatchMode::EditProp => {
                for r in all_rows.iter().filter(|r| st.selected.contains(&r.key)).take(6) {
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
                        .color(ColorToken::TextPrimary.ui(theme)),
                    );
                }
            }
            BatchMode::Renumber => {
                let (plan, conflict) = compute_renumber_plan(all_rows, st);
                if let Some(ref c) = conflict {
                    preview_lines = preview_lines.push(
                        text(c.clone())
                            .size(11.5)
                            .font(ui_font(theme, font::Weight::Semibold))
                            .color(ColorToken::Danger.ui(theme)),
                    );
                }
                for (_, old_tag, new_tag) in plan.into_iter().take(6) {
                    preview_lines = preview_lines.push(
                        text(format!(
                            "{} → {}",
                            if old_tag.is_empty() {
                                "（空位号）"
                            } else {
                                old_tag.as_str()
                            },
                            new_tag
                        ))
                        .size(11.5)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextPrimary.ui(theme)),
                    );
                }
            }
        }
        preview_box = Some(
            container(
                column![
                    text(format!(
                        "改前影响预览（{} 张图 / 已选 {} 个对象）",
                        selected_drawings, selected_count
                    ))
                    .size(12)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::Accent.ui(theme)),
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
                .color(ColorToken::TextSecondary.ui(theme)),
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
                    (selected_count>0).then(|| send(Message::TogglePreview(!st.preview_open))),
                ),
                if selected_count==0 {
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
                    (can_apply && st.preview_open && st.preview_stamp==Some(preview_stamp(app,all_rows))).then(|| send(Message::ApplyBatch)),
                ),
                if can_apply {
                    "原子写入全部已勾选对象，并记录可整批撤回快照"
                } else if selected_count==0 {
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
