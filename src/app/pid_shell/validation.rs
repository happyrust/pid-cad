//! 第二工作区「绘图编辑」· 工程设计规则校审（E04）。
//! 调用内置规则检查当前图纸工艺对象、支持按严重度分面筛选、
//! 原地跳转编辑器定位问题对象，以及对非阻断警告记录豁免原因并写回图纸。

use super::project_index::{self, Snapshot};
use crate::app::pid_shell::appearance::InterfaceColor;
use std::cell::RefCell;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use iced::widget::{
    button, column, container, row, scrollable, text, text_input, tooltip::Position, Space,
};
use iced::{alignment, font, Element, Fill, Length, Task};

use super::style::{
    action_button, badge, bare_button, card_style, input_style, kpi_card, pid_tooltip, ui_font,
    ButtonTone,
};
use super::{Message as ShellMessage, PidScreen, ViewFn};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::pid::drc::{self, CheckReport, Severity, Trigger, Waiver};
use crate::pid::topology::parse_handle;
use crate::ui::style::pid_tokens::ColorToken;
use crate::ui::wrap_bar::PosReport;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SeverityFilter {
    #[default]
    All,
    Error,
    Warning,
    Waived,
}

impl SeverityFilter {
    pub const ALL: [SeverityFilter; 4] = [
        SeverityFilter::All,
        SeverityFilter::Error,
        SeverityFilter::Warning,
        SeverityFilter::Waived,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Error => "严重错误",
            Self::Warning => "警告与提示",
            Self::Waived => "已豁免",
        }
    }
}

#[derive(Default)]
pub struct State {
    pub filter: SeverityFilter,
    pub last_report: Option<CheckReport>,
    display_report: RefCell<Option<(Arc<Snapshot>, Arc<CheckReport>)>>,
    waiver_tab: Option<u64>,
    pub waiving: Option<(String, String)>,
    pub waiver_reason: String,
    pub notice: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    RunCheck,
    SetFilter(SeverityFilter),
    OpenRuleSettings,
    LocateOn { drawing: String, handle: Option<String> },
    WaiveOn { drawing: String, rule_id: String, object_key: String },
    BeginWaive { rule_id: String, object_key: String },
    WaiverReasonChanged(String),
    SubmitWaiver,
    CancelWaive,
    GoToDeliverables,
}

fn send(msg: Message) -> AppMessage {
    AppMessage::PidShell(ShellMessage::Validation(msg))
}

pub(crate) const VIEW: Option<ViewFn> = Some(view);

fn unix_seconds_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Rendering shares the same immutable drawing set and rules as the ledger and handoff.
pub(super) fn display_report(app: &OpenCADStudio) -> Option<Arc<CheckReport>> {
    let snapshot = project_index::snapshot(app).ok()?;
    if let Some((known, report)) = app.pid_shell.validation.display_report.borrow().as_ref() {
        if Arc::ptr_eq(&snapshot, known) { return Some(Arc::clone(report)); }
    }
    Some(cache_report(app, snapshot, Trigger::OnDemand))
}

fn cache_report(app: &OpenCADStudio, snapshot: Arc<Snapshot>, trigger: Trigger) -> Arc<CheckReport> {
    let report = Arc::new(snapshot.report(app, trigger));
    app.pid_shell.validation.display_report.replace(Some((snapshot, Arc::clone(&report))));
    report
}

pub(super) fn fresh_report(app: &OpenCADStudio, trigger: Trigger) -> Option<Arc<CheckReport>> {
    let snapshot = project_index::fresh_snapshot(app).ok()?;
    Some(cache_report(app, snapshot, trigger))
}

fn owner(app: &OpenCADStudio, drawing: &str) -> Option<usize> {
    let tab = project_index::snapshot(app).ok()?.tab_for(drawing)?;
    app.tabs.iter().position(|t| !t.is_start && t.id == tab)
}

fn start_waiver(app: &mut OpenCADStudio, drawing: &str, rule_id: String, object_key: String) {
    let Some(index) = owner(app, drawing) else {
        app.pid_shell.validation.error = Some("请先打开该结果所属的图纸再登记豁免。".into());
        return;
    };
    let valid = display_report(app).is_some_and(|r| {
        r.results.iter().any(|i| {
            i.object.drawing_id == drawing
                && i.rule_id == rule_id
                && i.object_key == object_key
                && !i.waived
                && i.severity.may_waive()
        })
    });
    if !valid
        || !project_index::editable(app, app.tabs[index].id, "")
        || app.refuses_history_replay(index, "登记校审豁免")
    {
        app.pid_shell.validation.error = Some("该项不可豁免，或所属图纸只读。".into());
        return;
    }
    let st = &mut app.pid_shell.validation;
    st.waiving = Some((rule_id, object_key));
    st.waiver_tab = Some(app.tabs[index].id);
    st.waiver_reason.clear();
    st.error = None;
}

pub(crate) fn run_check_now(app: &mut OpenCADStudio) {
    app.pid_shell.validation.last_report =
        fresh_report(app, Trigger::OnDemand).map(|report| (*report).clone());
    if app.pid_shell.validation.last_report.is_none() {
        app.pid_shell.validation.error = project_index::snapshot(app).err();
    }
}

pub(crate) fn update(app: &mut OpenCADStudio, message: Message) -> Task<AppMessage> {
    match message {
        Message::RunCheck => {
            app.pid_shell.validation.error = None;
            run_check_now(app);
            if let Some(ref report) = app.pid_shell.validation.last_report {
                app.pid_shell.validation.notice = Some(format!(
                    "校审完成：检查 {} 个对象、执行 {} 条规则（{} 项严重错误 / {} 项警告）。",
                    report.summary.objects,
                    report.summary.rules_run,
                    report.summary.errors,
                    report.summary.warnings
                ));
            }
            Task::none()
        }
        Message::SetFilter(f) => {
            app.pid_shell.validation.filter = f;
            Task::none()
        }
        Message::OpenRuleSettings => {
            super::tag_rules::open_drc_switches(app);
            Task::none()
        }
        Message::LocateOn { drawing, handle } => {
            if let Some(i) = owner(app, &drawing) {
                let _ = app.update(AppMessage::TabSwitch(i));
                let _ = app.show_pid_screen(PidScreen::Editor);
                if let Some(h) = handle.as_deref().and_then(parse_handle) {
                    app.tabs[i].scene.deselect_all();
                    app.tabs[i].scene.select_entities(&[h]);
                    let _ = app.tabs[i].scene.zoom_to_entities(&[h]);
                    app.refresh_properties();
                }
            } else {
                app.pid_shell.validation.error = Some(format!("图号 {drawing} 仅以只读方式汇总，请先打开原图定位。"));
            }
            Task::none()
        }
        Message::WaiveOn { drawing, rule_id, object_key } => {
            start_waiver(app, &drawing, rule_id, object_key);
            Task::none()
        }
        Message::BeginWaive { rule_id, object_key } => {
            // Legacy single-drawing callers may omit the owner, but an ambiguous key never selects a tab.
            if let Some(report) = display_report(app) {
                let mut matches = report.results.iter().filter(|r|r.rule_id == rule_id && r.object_key == object_key);
                if let (Some(item), None) = (matches.next(), matches.next()) {
                    start_waiver(app, &item.object.drawing_id, rule_id, object_key);
                }
            }
            Task::none()
        }
        Message::WaiverReasonChanged(r) => {
            app.pid_shell.validation.waiver_reason = r;
            app.pid_shell.validation.error = None;
            Task::none()
        }
        Message::CancelWaive => {
            app.pid_shell.validation.waiving = None;
            app.pid_shell.validation.waiver_reason.clear();
            Task::none()
        }
        Message::SubmitWaiver => {
            let Some((rule_id, object_key)) = app.pid_shell.validation.waiving.clone() else {
                return Task::none();
            };
            let Some(id) = app.pid_shell.validation.waiver_tab else {
                return Task::none();
            };
            let Some(ti) = app.tabs.iter().position(|t| !t.is_start && t.id == id) else {
                app.pid_shell.validation.error = Some("所属图纸已关闭，未写入豁免。".into());
                return Task::none();
            };
            let valid = project_index::fresh_snapshot(app).ok().is_some_and(|s| {
                s.report(app, Trigger::OnDemand).results.iter().any(|r| {
                    s.tab_for(&r.object.drawing_id) == Some(id)
                        && r.rule_id == rule_id
                        && r.object_key == object_key
                        && !r.waived
                        && r.severity.may_waive()
                })
            });
            if !valid
                || !project_index::editable(app, id, "")
                || app.refuses_history_replay(ti, "登记校审豁免")
            {
                app.pid_shell.validation.error =
                    Some("图纸范围或结果已变化，或图纸只读；请重新校审。".into());
                return Task::none();
            }
            let operator = if app.collab.user_id.trim().is_empty() {
                "engineer".to_owned()
            } else {
                app.collab.user_id.clone()
            };
            let reason = app.pid_shell.validation.waiver_reason.clone();
            let waiver = match Waiver::new(&rule_id, &object_key, &reason, &operator, unix_seconds_now()) {
                Ok(w) => w,
                Err(_) => {
                    app.pid_shell.validation.error =
                        Some("请填写非空且不超过 200 字的豁免理由后再提交。".to_owned());
                    return Task::none();
                }
            };
            app.push_undo_snapshot(ti, "工程校审豁免");
            let doc = &mut app.tabs[ti].scene.document;
            let mut list = drc::waivers(doc);
            list.retain(|w| !(w.rule_id == waiver.rule_id && w.object_key == waiver.object_key));
            list.push(waiver);
            drc::set_waivers(doc, &list);
            app.tabs[ti].dirty = true;
            app.pid_shell.validation.waiving = None;
            app.pid_shell.validation.waiver_reason.clear();
            app.pid_shell.validation.error = None;
            app.pid_shell.validation.notice = Some(format!(
                "已登记规则 {rule_id} 的豁免原因并写回图纸审计记录。"
            ));
            run_check_now(app);
            Task::none()
        }
        Message::GoToDeliverables => {
            let _ = app.show_pid_screen(PidScreen::Deliverables);
            Task::none()
        }
    }
}

pub(crate) fn view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let st = &app.pid_shell.validation;
    let snapshot = project_index::snapshot(app);
    let has_drawing =
        app.active_tab < app.tabs.len() && !app.tabs[app.active_tab].is_start;

    let header = container(
        row![
            column![
                text("工程校审")
                    .size(23)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.ui(theme)),
                text("连通性、孤立端、跨图配对与工程必填属性规则校审")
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
                    "规则设置 →",
                    None,
                    ButtonTone::Secondary,
                    Some(send(Message::OpenRuleSettings)),
                ),
                "前往工程规则中心启停检查规则（自动同步校审结果）",
                Position::Bottom,
            ),
            pid_tooltip(
                theme,
                action_button(
                    theme,
                    "前往清册与移交",
                    None,
                    ButtonTone::Subtle,
                    Some(send(Message::GoToDeliverables)),
                ),
                "查看 15 套工程清册汇总并执行发布门禁校验",
                Position::Bottom,
            ),
            pid_tooltip(
                theme,
                action_button(
                    theme,
                    "重新校审",
                    Some(include_bytes!("../../../assets/icons/ui/verify.svg")),
                    ButtonTone::Primary,
                    has_drawing.then(|| send(Message::RunCheck)),
                ),
                if has_drawing {
                    "按当前规则集对活动图纸执行全量工程校审"
                } else {
                    "当前无打开图纸：请先在绘图编辑器中新建或打开图纸"
                },
                Position::Bottom,
            ),
        ]
        .spacing(10)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([8, 16]);

    let header = column![header, project_index::scope_bar(app)].spacing(6);
    if let Err(reason) = &snapshot {
        if has_drawing {
            return column![
                header,
                text(format!("所选范围未能校审：{reason}；不能据此发布。")).size(14)
            ]
            .spacing(10)
            .into();
        }
    }
    if !has_drawing {
        let empty = container(
            container(
                column![
                    text("当前未打开工程图纸")
                        .size(16)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(ColorToken::TextPrimary.ui(theme)),
                    text("请先打开或新建一张工艺流程图，再执行工程校审。")
                        .size(12)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.ui(theme)),
                ]
                .spacing(10)
                .align_x(alignment::Horizontal::Center),
            )
            .width(Length::Fixed(480.0))
            .padding(28)
            .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border)),
        )
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill);

        return PosReport::owned(
            "PID_EDIT:validation".to_owned(),
            column![header, empty].width(Fill).height(Fill),
        )
        .into();
    }

    let report = display_report(app);
    let summary = report.as_ref().map(|r| r.summary).unwrap_or_default();
    let kpis = row![
        kpi_card(
            theme,
            "严重错误（阻断）",
            summary.errors.to_string(),
            "禁止豁免，须整改清零".to_owned(),
            if summary.errors > 0 {
                ColorToken::Danger
            } else {
                ColorToken::Success
            },
        ),
        kpi_card(
            theme,
            "一般警告与提示",
            (summary.warnings + summary.infos).to_string(),
            "可核实后登记原因豁免".to_owned(),
            if summary.warnings > 0 {
                ColorToken::Amber
            } else {
                ColorToken::TextPrimary
            },
        ),
        kpi_card(
            theme,
            "已豁免记录",
            summary.waived.to_string(),
            "已写入图纸审计记录".to_owned(),
            ColorToken::Accent,
        ),
        kpi_card(
            theme,
            "已检规则 / 对象",
            format!("{} / {}", summary.rules_run, summary.objects),
            "实时同步工程规则中心配置".to_owned(),
            ColorToken::TextPrimary,
        ),
    ]
    .spacing(12);

    let mut filter_row = row![].spacing(6);
    for f in SeverityFilter::ALL {
        let active = st.filter == f;
        filter_row = filter_row.push(
            button(badge(
                theme,
                f.label(),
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
            .on_press(send(Message::SetFilter(f))),
        );
    }

    let mut body = column![kpis, filter_row]
        .spacing(14)
        .padding(24)
        .width(Fill);
    if let Some(report) = &report {
        let color = if report.blocked {
            ColorToken::Danger
        } else {
            ColorToken::TextPrimary
        };
        body = body.push(
            text(format!(
                "校审{} · 已执行 {} 条规则",
                report.release_status(),
                report.summary.rules_run
            ))
            .size(13)
            .color(color.color(theme)),
        );
        for note in &report.notices {
            body = body.push(
                text(note.message.clone())
                    .size(12)
                    .color(ColorToken::TextPrimary.ui(theme)),
            );
        }
    }
    if let Some(ref msg) = st.notice {
        body = body.push(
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
        body = body.push(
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

    if let Some((ref rule_id, ref obj_key)) = st.waiving {
        body = body.push(
            container(
                column![
                    text(format!("登记警告豁免原因（规则 {rule_id}）"))
                        .size(13)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(ColorToken::TextPrimary.ui(theme)),
                    text(format!("目标对象标识：{obj_key}"))
                        .size(11.5)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.ui(theme)),
                    row![
                        text_input(
                            "请输入工程豁免事由（必填，最多 200 字）…",
                            &st.waiver_reason
                        )
                        .size(12)
                        .padding([7, 10])
                        .style(move |general, status| input_style(theme, general, status))
                        .on_input(|v| send(Message::WaiverReasonChanged(v)))
                        .on_submit(send(Message::SubmitWaiver))
                        .width(Fill),
                        action_button(
                            theme,
                            "确认豁免",
                            None,
                            ButtonTone::Secondary,
                            Some(send(Message::SubmitWaiver)),
                        ),
                        action_button(
                            theme,
                            "取消",
                            None,
                            ButtonTone::Subtle,
                            Some(send(Message::CancelWaive)),
                        ),
                    ]
                    .spacing(8)
                    .align_y(alignment::Vertical::Center),
                ]
                .spacing(8),
            )
            .width(Fill)
            .padding(14)
            .style(move |_| card_style(theme, ColorToken::AmberSoft, ColorToken::Amber)),
        );
    }

    let items: Vec<_> = report
        .as_ref()
        .map(|rep| {
            rep.results
                .iter()
                .filter(|r| match st.filter {
                    SeverityFilter::All => true,
                    SeverityFilter::Error => !r.waived && r.severity == Severity::Error,
                    SeverityFilter::Warning => !r.waived && r.severity != Severity::Error,
                    SeverityFilter::Waived => r.waived,
                })
                .collect()
        })
        .unwrap_or_default();

    if items.is_empty() && report.as_ref().is_some_and(|r| r.missing_required_checks()) {
        body = body
            .push(text("必检未完成，修复主数据后请重新校审。").color(ColorToken::Danger.ui(theme)));
    } else if items.is_empty() {
        body = body.push(
            container(
                column![
                    text("当前筛选条件下未发现违规")
                        .size(14)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(ColorToken::Success.ui(theme)),
                    text(if summary.errors > 0 {
                        "其他筛选中仍有严重错误；请切换到「严重错误」整改后再打包。"
                    } else if summary.warnings + summary.infos > 0 {
                        "请切换筛选查看其他校审结果。"
                    } else {
                        "当前工程校审没有未处理的严重错误；可前往「清册与移交」查看发布门禁。"
                    })
                    .size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.ui(theme)),
                ]
                .spacing(6),
            )
            .width(Fill)
            .padding(18)
            .style(move |_| card_style(theme, ColorToken::SuccessSoft, ColorToken::Success)),
        );
    } else {
        for r in items {
            let (sev_label, sev_fg, sev_bg, border_tok) = if r.waived {
                ("已豁免", ColorToken::Accent, ColorToken::AccentSoft, ColorToken::Border)
            } else {
                match r.severity {
                    Severity::Error => ("严重错误", ColorToken::Danger, ColorToken::DangerSoft, ColorToken::Danger),
                    Severity::Warning => ("一般警告", ColorToken::Amber, ColorToken::AmberSoft, ColorToken::Amber),
                    Severity::Info => ("检查提示", ColorToken::TextSecondary, ColorToken::BgRaised, ColorToken::Border),
                }
            };
            let target_tag = r
                .object
                .tag
                .as_deref()
                .unwrap_or(r.object.type_code.as_str())
                .to_owned();
            let handle_opt = r.object.handle.clone();
            let open_tab = snapshot
                .as_ref()
                .ok()
                .and_then(|s| s.tab_for(&r.object.drawing_id));
            let can_waive = open_tab.is_some_and(|t| {
                project_index::editable(app, t, r.object.tag.as_deref().unwrap_or(""))
            }) && !r.waived
                && r.severity.may_waive();
            let owner = r.object.drawing_id.clone();
            let waive_rule = r.rule_id.clone();
            let waive_key = r.object_key.clone();

            let mut actions = row![action_button(
                theme,
                "定位",
                None,
                ButtonTone::Secondary,
                open_tab.is_some().then(|| send(Message::LocateOn {
                    drawing: owner.clone(),
                    handle: handle_opt
                })),
            ),]
            .spacing(8);
            if can_waive {
                actions = actions.push(action_button(
                    theme,
                    "豁免",
                    None,
                    ButtonTone::Subtle,
                    Some(send(Message::WaiveOn {
                        drawing: owner.clone(),
                        rule_id: waive_rule,
                        object_key: waive_key,
                    })),
                ));
            }

            let waiver_line = r
                .waiver
                .as_ref()
                .map(|w| {
                    let label = if r.waived {
                        "豁免原因"
                    } else {
                        "历史豁免未生效，须整改"
                    };
                    format!(" · {label}：{}（确认人 {}）", w.reason, w.by)
                })
                .unwrap_or_default();

            body = body.push(
                container(
                    row![
                        column![
                            row![
                                badge(theme, sev_label, sev_fg, sev_bg, false),
                                badge(
                                    theme,
                                    r.rule_id.clone(),
                                    ColorToken::TextSecondary,
                                    ColorToken::BgRaised,
                                    false
                                ),
                                text(format!("{} · {} · 图号 {}", r.rule_name, target_tag, owner))
                                    .size(13)
                                    .font(ui_font(theme, font::Weight::Semibold))
                                    .color(ColorToken::TextPrimary.ui(theme)),
                            ]
                            .spacing(8)
                            .align_y(alignment::Vertical::Center),
                            text(format!("{}{}", r.message, waiver_line))
                                .size(12)
                                .font(ui_font(theme, font::Weight::Normal))
                                .color(ColorToken::TextSecondary.ui(theme)),
                            if r.fix.trim().is_empty() {
                                text("建议核对对象属性与端口连线。")
                                    .size(11)
                                    .font(ui_font(theme, font::Weight::Normal))
                                    .color(ColorToken::TextMuted.ui(theme))
                            } else {
                                text(format!("修复建议：{}", r.fix))
                                    .size(11)
                                    .font(ui_font(theme, font::Weight::Normal))
                                    .color(ColorToken::TextMuted.ui(theme))
                            },
                        ]
                        .spacing(5)
                        .width(Fill),
                        actions,
                    ]
                    .spacing(12)
                    .align_y(alignment::Vertical::Center),
                )
                .width(Fill)
                .padding([12, 16])
                .style(move |_| card_style(theme, ColorToken::BgPanel, border_tok)),
            );
        }
    }

    PosReport::owned(
        "PID_EDIT:validation".to_owned(),
        column![header, scrollable(body).width(Fill).height(Fill)]
            .width(Fill)
            .height(Fill),
    )
    .into()
}
