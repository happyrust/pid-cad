//! 第二工作区「绘图编辑」· 工程清册与打包移交（E05）。
//! 聚合 11 套工程清册（00–10）与 4 项安全合规底稿（S1–S4），
//! 在「打包移交」前执行严重错误与重号发布门禁检查，并写出交付目录到系统临时区或指定输出目录。

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use iced::widget::{button, column, container, row, scrollable, text, tooltip::Position, Space};
use iced::{alignment, font, Element, Fill, Length, Task};

use super::style::{
    action_button, badge, bare_button, card_style, panel_style, pid_tooltip, ui_font, ButtonTone,
};
use super::{Message as ShellMessage, PidScreen, ViewFn};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::pid::bom::{
    self, csv_bytes, pipe_summary_rows, rows as bom_rows, symbol_labels, Bom, BomError,
    BomOptions, BomScope, BomSource, Quantity,
};
use crate::pid::drc::{self, CheckReport, Trigger, Waiver};
use crate::pid::project_index::{
    summarize, DrawingSummary, ObjectKind, PeerKind, SummaryMeta, SummarySource, DEFAULT_TOLERANCE,
};
use crate::ui::style::pid_tokens::ColorToken;
use crate::ui::wrap_bar::PosReport;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogItem {
    pub code: &'static str,
    pub title: &'static str,
    pub desc: &'static str,
    pub is_safety: bool,
}

/// 11 套工程清册（00–10）+ 4 项安全合规底稿（S1–S4）。
pub const CATALOG: [CatalogItem; 15] = [
    CatalogItem { code: "00", title: "00 总图目录与交付清单", desc: "当前图纸索引与发布包清单摘要", is_safety: false },
    CatalogItem { code: "01", title: "01 设备清册", desc: "按位号归并全部容器、泵、换热器与成套设备", is_safety: false },
    CatalogItem { code: "02", title: "02 阀门清册", desc: "全部独立编号与在线阀门台账汇总", is_safety: false },
    CatalogItem { code: "03", title: "03 管线清册", desc: "按管线位号归集管段数量与图面长度（米）", is_safety: false },
    CatalogItem { code: "04", title: "04 仪表清册", desc: "检测元件、变送器、调节阀及控制回路仪表", is_safety: false },
    CatalogItem { code: "05", title: "05 管件与特殊件清册", desc: "变径、盲板、三通等沿管路汇总管件", is_safety: false },
    CatalogItem { code: "06", title: "06 管道材料汇总表", desc: "按管道等级、公称直径与绝热等级统计总长", is_safety: false },
    CatalogItem { code: "07", title: "07 绝热与伴热清册", desc: "带绝热/保冷/伴热属性管道明细与工况摘录", is_safety: false },
    CatalogItem { code: "08", title: "08 跨图接口清册", desc: "页间连接符来向与去向配对清单", is_safety: false },
    CatalogItem { code: "09", title: "09 变更与豁免清册", desc: "手工覆盖字段与校审豁免审计记录", is_safety: false },
    CatalogItem { code: "10", title: "10 综合材料总表", desc: "全图全部工艺物料与设备总览（同位号去重）", is_safety: false },
    CatalogItem { code: "S1", title: "S1 危险介质与工况底稿", desc: "带介质、操作温度或压力参数的工况对象摘要", is_safety: true },
    CatalogItem { code: "S2", title: "S2 安全泄放与超压保护", desc: "安全阀、爆破片与泄压旁路设备阀门核查", is_safety: true },
    CatalogItem { code: "S3", title: "S3 安全联锁信号底稿", desc: "仪表回路、信号线端点与联锁连接关系归集", is_safety: true },
    CatalogItem { code: "S4", title: "S4 合规校审签核底稿", desc: "发布前零阻断校审证明与签核结论", is_safety: true },
];

#[derive(Debug)]
pub struct State {
    pub selected_code: &'static str,
    pub last_export_dir: Option<PathBuf>,
    pub package_summary: Option<String>,
    pub package_error: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            selected_code: "10",
            last_export_dir: None,
            package_summary: None,
            package_error: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    SelectCatalog(&'static str),
    DeliverPackage,
    GoToValidation,
    GoToEditor,
}

fn send(msg: Message) -> AppMessage {
    AppMessage::PidShell(ShellMessage::Bom(msg))
}

pub(crate) const VIEW: Option<ViewFn> = Some(view);

fn unix_seconds_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn kind_text(kind: ObjectKind) -> &'static str {
    bom::kind_label(kind)
}

fn sanitize_dir_component(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        "PID-Sheet".to_owned()
    } else {
        trimmed.to_owned()
    }
}

struct DrawingEval {
    bom_res: Result<Bom, String>,
    report: CheckReport,
    summary: DrawingSummary,
    waivers: Vec<Waiver>,
    dwg_id: String,
}

fn evaluate_drawing_data(app: &OpenCADStudio) -> Option<DrawingEval> {
    let i = app.active_tab;
    if i >= app.tabs.len() || app.tabs[i].is_start {
        return None;
    }
    let doc = &app.tabs[i].scene.document;
    let path = doc.source_path.as_deref().map(std::path::Path::new);
    let (drawing_id, pbs) = drc::drawing_of(path);
    let dwg_label = if drawing_id.trim().is_empty() {
        app.tabs[i].tab_display_name()
    } else {
        drawing_id
    };
    let rules = app.pid_shell.tag_rules.effective_ruleset();
    let report = drc::check_drawing(doc, path, &rules, Trigger::BeforePublish);
    let waivers = drc::waivers(doc);
    let summary = summarize(
        doc,
        &app.pid_symbols,
        SummaryMeta {
            drawing_id: dwg_label.clone(),
            file: None,
            pbs,
            source: SummarySource::Open,
            fingerprint: None,
        },
        DEFAULT_TOLERANCE,
    );
    let opts = BomOptions {
        scope: BomScope::drawing(&dwg_label),
        source: BomSource::Live,
        generated_at: unix_seconds_now(),
        symbol_labels: symbol_labels(&app.pid_symbols),
    };
    let bom_res = bom::build(std::slice::from_ref(&summary), &opts).map_err(|err| match err {
        BomError::DuplicateTag(dups) => {
            let keys: Vec<String> = dups
                .iter()
                .map(|d| format!("{} {}", d.type_code, d.tag))
                .collect();
            format!(
                "存在重复位号（{}），请先在「工程校审」或「图纸核对」解决重号后再生成清册。",
                keys.join("、")
            )
        }
        BomError::ColumnUnknown(cols) => format!("清册包含无效列名：{}", cols.join("、")),
    });
    Some(DrawingEval {
        bom_res,
        report,
        summary,
        waivers,
        dwg_id: dwg_label,
    })
}

pub(crate) fn update(app: &mut OpenCADStudio, message: Message) -> Task<AppMessage> {
    match message {
        Message::SelectCatalog(code) => {
            app.pid_shell.bom.selected_code = code;
            app.pid_shell.bom.package_error = None;
            Task::none()
        }
        Message::DeliverPackage => {
            let Some(ev) = evaluate_drawing_data(app) else {
                app.pid_shell.bom.package_error = Some("当前未打开可移交的图纸。".to_owned());
                return Task::none();
            };
            if ev.report.blocked {
                app.pid_shell.bom.package_error = Some(format!(
                    "发布门禁拦截：当前存在 {} 项未整改的严重错误，请先前往「工程校审」清零严重错误后再打包移交。",
                    ev.report.summary.errors
                ));
                app.pid_shell.bom.package_summary = None;
                return Task::none();
            }
            match ev.bom_res {
                Ok(b) => {
                    let main_rows = bom_rows(&b, None).unwrap_or_default();
                    let main_csv = csv_bytes(&main_rows);
                    let pipe_csv = csv_bytes(&pipe_summary_rows(&b));
                    let summary_txt = format!(
                        "图纸：{}\n清册总条目：{}\n管道汇总条目：{}\n已登记豁免：{}\n严重错误：0\n警告数：{}\n",
                        ev.dwg_id,
                        b.rows.len(),
                        b.pipe_summary.len(),
                        ev.waivers.len(),
                        ev.report.summary.warnings
                    );
                    let out_dir = std::env::temp_dir()
                        .join("OpenCADStudio-Deliverables")
                        .join(format!(
                            "{}-{}",
                            sanitize_dir_component(&ev.dwg_id),
                            unix_seconds_now()
                        ));
                    if let Err(err) = fs::create_dir_all(&out_dir) {
                        app.pid_shell.bom.package_error =
                            Some(format!("创建交付目录失败：{err}"));
                        app.pid_shell.bom.package_summary = None;
                        return Task::none();
                    }
                    let files = [
                        ("00-总图清册摘要.txt", summary_txt.into_bytes()),
                        ("10-综合材料总表.csv", main_csv),
                        ("06-管道材料汇总.csv", pipe_csv),
                    ];
                    let mut total_bytes = 0usize;
                    for (name, bytes) in files {
                        total_bytes += bytes.len();
                        if let Err(err) = fs::write(out_dir.join(name), &bytes) {
                            app.pid_shell.bom.package_error =
                                Some(format!("写出交付文件「{name}」失败：{err}"));
                            app.pid_shell.bom.package_summary = None;
                            return Task::none();
                        }
                    }

                    let dir_display = out_dir.display().to_string();
                    app.pid_shell.bom.last_export_dir = Some(out_dir);
                    app.pid_shell.bom.package_error = None;
                    app.pid_shell.bom.package_summary = Some(format!(
                        "发布门禁全项放行！已向交付目录「{dir_display}」输出 3 个清册与摘要文件（{} 条明细 / 共 {total_bytes} 字节）。",
                        b.rows.len(),
                    ));
                    app.command_line.push_output(&format!(
                        "清册打包移交完成：目录「{dir_display}」，共 {} 条明细。",
                        b.rows.len()
                    ));
                }
                Err(msg) => {
                    app.pid_shell.bom.package_error = Some(msg);
                    app.pid_shell.bom.package_summary = None;
                }
            }
            Task::none()
        }
        Message::GoToValidation => {
            super::validation::run_check_now(app);
            let _ = app.show_pid_screen(PidScreen::Validation);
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
    let st = &app.pid_shell.bom;
    let current_cat = CATALOG
        .iter()
        .find(|c| c.code == st.selected_code)
        .unwrap_or(&CATALOG[10]);

    let eval = evaluate_drawing_data(app);
    let gate_blocked = eval
        .as_ref()
        .is_some_and(|ev| ev.report.blocked || ev.bom_res.is_err());
    let has_drawing = eval.is_some();

    let header = container(
        row![
            column![
                text("清册与移交")
                    .size(18)
                    .font(ui_font(theme, font::Weight::Semibold))
                    .color(ColorToken::TextPrimary.color(theme)),
                text("11 套工程清册（00–10）与 4 项安全合规底稿（S1–S4）发布前聚合校验")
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
                    "前往工程校审 →",
                    None,
                    ButtonTone::Secondary,
                    Some(send(Message::GoToValidation)),
                ),
                "查看阻断错误或对非阻断警告登记豁免",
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
                "返回绘图编辑器主画布继续编辑",
                Position::Bottom,
            ),
        ]
        .spacing(10)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([14, 24])
    .style(move |_| panel_style(theme));

    let mut left_list = column![].spacing(4).padding(12);
    left_list = left_list.push(
        text("工程清册（00–10）")
            .size(11)
            .font(ui_font(theme, font::Weight::Semibold))
            .color(ColorToken::TextMuted.color(theme)),
    );
    for item in CATALOG.iter().filter(|c| !c.is_safety) {
        let active = st.selected_code == item.code;
        left_list = left_list.push(catalog_button(theme, item, active));
    }
    left_list = left_list.push(
        text("安全合规底稿（S1–S4）")
            .size(11)
            .font(ui_font(theme, font::Weight::Semibold))
            .color(ColorToken::TextMuted.color(theme)),
    );
    for item in CATALOG.iter().filter(|c| c.is_safety) {
        let active = st.selected_code == item.code;
        left_list = left_list.push(catalog_button(theme, item, active));
    }

    let left_panel = container(scrollable(left_list).height(Fill))
        .width(Length::Fixed(256.0))
        .height(Fill)
        .style(move |_| panel_style(theme));

    let mut right_col = column![
        container(
            row![
                column![
                    text(current_cat.title)
                        .size(15)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(ColorToken::TextPrimary.color(theme)),
                    text(current_cat.desc)
                        .size(12)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextSecondary.color(theme)),
                ]
                .spacing(4)
                .width(Fill),
                badge(
                    theme,
                    if current_cat.is_safety { "安全底稿" } else { "工程清册" },
                    ColorToken::Accent,
                    ColorToken::AccentSoft,
                    false,
                ),
            ]
            .align_y(alignment::Vertical::Center),
        )
        .width(Fill)
        .padding([14, 18])
        .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border)),
    ]
    .spacing(12)
    .padding(24)
    .width(Fill);

    if let Some(ref ok_msg) = st.package_summary {
        right_col = right_col.push(
            container(
                text(ok_msg)
                    .size(12)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::Success.color(theme)),
            )
            .width(Fill)
            .padding([10, 14])
            .style(move |_| card_style(theme, ColorToken::SuccessSoft, ColorToken::Success)),
        );
    }
    if let Some(ref err_msg) = st.package_error {
        right_col = right_col.push(
            container(
                text(err_msg)
                    .size(12)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::Danger.color(theme)),
            )
            .width(Fill)
            .padding([10, 14])
            .style(move |_| card_style(theme, ColorToken::DangerSoft, ColorToken::Danger)),
        );
    }

    match eval {
        None => {
            right_col = right_col.push(
                container(
                    text("当前未打开工程图纸，请先在「绘图编辑」中新建或打开图纸。")
                        .size(12)
                        .font(ui_font(theme, font::Weight::Normal))
                        .color(ColorToken::TextMuted.color(theme)),
                )
                .width(Fill)
                .padding(18)
                .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border)),
            );
        }
        Some(DrawingEval {
            bom_res: Err(bom_err),
            ..
        }) => {
            right_col = right_col.push(
                container(
                    row![
                        text(bom_err)
                            .size(12)
                            .font(ui_font(theme, font::Weight::Medium))
                            .color(ColorToken::Danger.color(theme))
                            .width(Fill),
                        action_button(
                            theme,
                            "前往工程校审处理 →",
                            None,
                            ButtonTone::Secondary,
                            Some(send(Message::GoToValidation)),
                        ),
                    ]
                    .spacing(12)
                    .align_y(alignment::Vertical::Center),
                )
                .width(Fill)
                .padding(16)
                .style(move |_| card_style(theme, ColorToken::DangerSoft, ColorToken::Danger)),
            );
        }
        Some(DrawingEval {
            bom_res: Ok(bom_data),
            report,
            summary,
            waivers,
            dwg_id,
        }) => {
            right_col = render_catalog_body(
                theme,
                right_col,
                current_cat.code,
                &bom_data,
                &report,
                &summary,
                &waivers,
                &dwg_id,
            );
        }
    }

    let gate_status = if !has_drawing {
        text("请先打开工程图纸")
            .size(12)
            .font(ui_font(theme, font::Weight::Normal))
            .color(ColorToken::TextMuted.color(theme))
    } else if gate_blocked {
        text("门禁拦截：存在阻断级错误或重复位号，须先前往「工程校审」清零后才可打包移交")
            .size(12)
            .font(ui_font(theme, font::Weight::Medium))
            .color(ColorToken::Danger.color(theme))
    } else {
        text("发布门禁已通过：无未处理严重错误与重号，可生成清册交付包")
            .size(12)
            .font(ui_font(theme, font::Weight::Medium))
            .color(ColorToken::Success.color(theme))
    };

    let deliver_tip = if !has_drawing {
        "未打开工程图纸：请先在绘图编辑器打开图纸"
    } else if gate_blocked {
        "存在未清零严重错误或重复位号：请先前往工程校审处理后才允许打包移交"
    } else {
        "执行发布门禁校验并导出总图摘要、综合材料总表与管道材料汇总表"
    };

    let footer = container(
        row![
            gate_status,
            Space::new().width(Fill),
            pid_tooltip(
                theme,
                action_button(
                    theme,
                    "打包移交",
                    Some(include_bytes!("../../../assets/icons/ui/file_export.svg")),
                    ButtonTone::Primary,
                    (has_drawing && !gate_blocked).then(|| send(Message::DeliverPackage)),
                ),
                deliver_tip,
                Position::Top,
            ),
        ]
        .spacing(12)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([12, 24])
    .style(move |_| panel_style(theme));

    PosReport::owned(
        "PID_EDIT:deliverables".to_owned(),
        column![
            header,
            row![left_panel, scrollable(right_col).width(Fill).height(Fill)]
                .width(Fill)
                .height(Fill),
            footer,
        ]
        .width(Fill)
        .height(Fill),
    )
    .into()
}

#[allow(clippy::too_many_arguments)]
fn render_catalog_body<'a>(
    theme: crate::ui::style::pid_tokens::PidTheme,
    mut right_col: iced::widget::Column<'a, AppMessage>,
    code: &'static str,
    bom_data: &Bom,
    report: &CheckReport,
    summary: &DrawingSummary,
    waivers: &[Waiver],
    dwg_id: &str,
) -> iced::widget::Column<'a, AppMessage> {
    match code {
        "06" => {
            if bom_data.pipe_summary.is_empty() {
                right_col.push(empty_table_card(theme, "管道材料汇总表暂无可用管线数据"))
            } else {
                for p in &bom_data.pipe_summary {
                    right_col = right_col.push(pipe_summary_card(
                        theme,
                        &p.pipe_class,
                        &p.nominal_diameter,
                        &p.insulation_class,
                        format!("{:.2} {}", p.length, p.unit),
                    ));
                }
                right_col
            }
        }
        "07" => {
            let insulated_pipes: Vec<_> = bom_data
                .pipe_summary
                .iter()
                .filter(|p| !p.insulation_class.trim().is_empty())
                .collect();
            let insulated_objs: Vec<_> = summary
                .objects
                .iter()
                .filter(|o| {
                    o.props
                        .get("绝热等级")
                        .is_some_and(|v| !v.trim().is_empty())
                        || o.props.get("伴热").is_some_and(|v| !v.trim().is_empty())
                })
                .collect();
            if insulated_pipes.is_empty() && insulated_objs.is_empty() {
                right_col.push(empty_table_card(theme, "暂无带绝热等级或伴热属性的对象或管线"))
            } else {
                for p in insulated_pipes {
                    right_col = right_col.push(pipe_summary_card(
                        theme,
                        &p.pipe_class,
                        &p.nominal_diameter,
                        &p.insulation_class,
                        format!("{:.2} {}", p.length, p.unit),
                    ));
                }
                for o in insulated_objs {
                    let ins = o.props.get("绝热等级").map(String::as_str).unwrap_or("伴热");
                    right_col = right_col.push(simple_item_card(
                        theme,
                        kind_text(o.kind),
                        if o.tag.is_empty() { o.type_label.clone() } else { o.tag.clone() },
                        format!("绝热/伴热参数：{ins}"),
                        o.type_code.clone(),
                    ));
                }
                right_col
            }
        }
        "08" => {
            if summary.connectors.is_empty() {
                right_col.push(empty_table_card(theme, "当前图纸未放置页间连接符，无跨图接口数据"))
            } else {
                for c in &summary.connectors {
                    let peer = c.peer_drawing.as_deref().unwrap_or("未绑定对端图纸");
                    let peer_state = match c.peer_kind {
                        PeerKind::None => "待配对",
                        PeerKind::Target => "已指定图号",
                        PeerKind::Server => "协同已配对",
                        PeerKind::Local => "本地已配对",
                    };
                    right_col = right_col.push(simple_item_card(
                        theme,
                        "页间连接",
                        if c.line.trim().is_empty() { "未编号管线".to_owned() } else { c.line.clone() },
                        format!("方向类型：{} · 对端：{peer}", c.kind),
                        peer_state.to_owned(),
                    ));
                }
                right_col
            }
        }
        "09" => {
            let overridden: Vec<_> = summary
                .objects
                .iter()
                .filter(|o| !o.overrides.is_empty())
                .collect();
            if waivers.is_empty() && overridden.is_empty() {
                right_col.push(empty_table_card(theme, "暂无手工字段覆盖或工程校审豁免记录"))
            } else {
                for w in waivers {
                    right_col = right_col.push(simple_item_card(
                        theme,
                        "校审豁免",
                        w.rule_id.clone(),
                        format!("理由：{}（确认人 {}）", w.reason, w.by),
                        "已登记".to_owned(),
                    ));
                }
                for o in overridden {
                    right_col = right_col.push(simple_item_card(
                        theme,
                        "手工覆盖",
                        if o.tag.is_empty() { o.type_label.clone() } else { o.tag.clone() },
                        format!("覆盖字段：{}", o.overrides.join("、")),
                        "已锁定".to_owned(),
                    ));
                }
                right_col
            }
        }
        "S1" => {
            let medium_objs: Vec<_> = summary
                .objects
                .iter()
                .filter(|o| {
                    o.props.get("流体介质").is_some_and(|v| !v.trim().is_empty())
                        || o.props.get("设计压力").is_some_and(|v| !v.trim().is_empty())
                        || o.props.get("设计温度").is_some_and(|v| !v.trim().is_empty())
                })
                .collect();
            if medium_objs.is_empty() {
                right_col.push(empty_table_card(theme, "暂无标注流体介质、设计压力或设计温度的对象"))
            } else {
                for o in medium_objs {
                    let med = o.props.get("流体介质").map(String::as_str).unwrap_or("—");
                    let p = o.props.get("设计压力").map(String::as_str).unwrap_or("—");
                    let t = o.props.get("设计温度").map(String::as_str).unwrap_or("—");
                    right_col = right_col.push(simple_item_card(
                        theme,
                        kind_text(o.kind),
                        if o.tag.is_empty() { o.type_label.clone() } else { o.tag.clone() },
                        format!("流体介质：{med} · 设计压力：{p} · 设计温度：{t}"),
                        "工况核查".to_owned(),
                    ));
                }
                right_col
            }
        }
        "S2" => {
            let safety_objs: Vec<_> = summary
                .objects
                .iter()
                .filter(|o| {
                    let name = o.props.get("名称").map(String::as_str).unwrap_or("");
                    let upper = format!("{} {} {}", o.type_code, o.tag, name).to_ascii_uppercase();
                    upper.contains("PSV")
                        || upper.contains("PRV")
                        || upper.contains("SAFETY")
                        || name.contains("安全阀")
                        || name.contains("爆破片")
                        || name.contains("泄压")
                })
                .collect();
            if safety_objs.is_empty() {
                right_col.push(empty_table_card(theme, "未检测到安全阀、爆破片或超压泄放保护对象"))
            } else {
                for o in safety_objs {
                    let name = o.props.get("名称").map(String::as_str).unwrap_or("安全泄放装置");
                    right_col = right_col.push(simple_item_card(
                        theme,
                        "安全泄放",
                        if o.tag.is_empty() { o.type_label.clone() } else { o.tag.clone() },
                        format!("名称：{name} · 类型：{}", o.type_label),
                        "重点核查".to_owned(),
                    ));
                }
                right_col
            }
        }
        "S3" => {
            let signal_objs: Vec<_> = summary
                .objects
                .iter()
                .filter(|o| matches!(o.kind, ObjectKind::Instrument | ObjectKind::SignalLine))
                .collect();
            if signal_objs.is_empty() && summary.signal_ends.is_empty() {
                right_col.push(empty_table_card(theme, "当前图纸暂无仪表控制回路或安全联锁信号对象"))
            } else {
                for o in signal_objs {
                    let loop_id = o
                        .props
                        .get("仪表回路")
                        .map(String::as_str)
                        .unwrap_or("待分配回路");
                    right_col = right_col.push(simple_item_card(
                        theme,
                        kind_text(o.kind),
                        if o.tag.is_empty() { o.type_label.clone() } else { o.tag.clone() },
                        format!("所属回路：{loop_id} · 类型：{}", o.type_label),
                        "信号联锁".to_owned(),
                    ));
                }
                for end in &summary.signal_ends {
                    right_col = right_col.push(simple_item_card(
                        theme,
                        "信号端点",
                        end.tag.clone(),
                        format!("坐标位置：({:.1}, {:.1})", end.at[0], end.at[1]),
                        if end.joint.is_some() { "已接续" } else { "悬空" }.to_owned(),
                    ));
                }
                right_col
            }
        }
        "S4" | "00" => right_col.push(
            container(
                column![
                    text(format!("图纸「{dwg_id}」发布前门禁签核状态"))
                        .size(13)
                        .font(ui_font(theme, font::Weight::Semibold))
                        .color(ColorToken::TextPrimary.color(theme)),
                    text(format!(
                        "总清册条数：{} 条 · 严重错误：{} 项 · 警告：{} 项 · 已豁免：{} 项",
                        bom_data.rows.len(),
                        report.summary.errors,
                        report.summary.warnings,
                        report.summary.waived
                    ))
                    .size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.color(theme)),
                ]
                .spacing(6),
            )
            .width(Fill)
            .padding(16)
            .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border)),
        ),
        _ => {
            let matched_rows: Vec<_> = bom_data
                .rows
                .iter()
                .filter(|r| match code {
                    "01" => r.kind == ObjectKind::Equipment,
                    "02" => r.kind == ObjectKind::Valve,
                    "03" => r.kind == ObjectKind::PipeLine,
                    "04" => r.kind == ObjectKind::Instrument,
                    "05" => r.kind == ObjectKind::Fitting,
                    _ => true,
                })
                .collect();

            if matched_rows.is_empty() {
                right_col.push(empty_table_card(
                    theme,
                    "该清册分类下暂无已汇总对象，可在绘制并填好位号后自动聚合",
                ))
            } else {
                for r in matched_rows {
                    let qty_str = match r.quantity {
                        Quantity::Count(n) => format!("{n} {}", r.unit),
                        Quantity::Length(len) => format!("{len:.2} {}", r.unit),
                    };
                    right_col = right_col.push(simple_item_card(
                        theme,
                        kind_text(r.kind),
                        r.tag.clone(),
                        format!(
                            "{} · 规格：{}",
                            r.name,
                            if r.spec.is_empty() { "—" } else { r.spec.as_str() }
                        ),
                        qty_str,
                    ));
                }
                right_col
            }
        }
    }
}

fn pipe_summary_card<'a>(
    theme: crate::ui::style::pid_tokens::PidTheme,
    pipe_class: &str,
    nominal_diameter: &str,
    insulation_class: &str,
    qty_str: String,
) -> Element<'a, AppMessage> {
    container(
        row![
            text(format!(
                "等级 {} · {} · 绝热 {}",
                if pipe_class.is_empty() { "未填" } else { pipe_class },
                if nominal_diameter.is_empty() { "—" } else { nominal_diameter },
                if insulation_class.is_empty() { "无" } else { insulation_class }
            ))
            .size(12.5)
            .font(ui_font(theme, font::Weight::Semibold))
            .color(ColorToken::TextPrimary.color(theme))
            .width(Fill),
            badge(theme, qty_str, ColorToken::Accent, ColorToken::AccentSoft, false),
        ]
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([10, 14])
    .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border))
    .into()
}

fn simple_item_card<'a>(
    theme: crate::ui::style::pid_tokens::PidTheme,
    kind_badge: &'static str,
    title: String,
    detail: String,
    right_badge: String,
) -> Element<'a, AppMessage> {
    container(
        row![
            badge(theme, kind_badge, ColorToken::TextSecondary, ColorToken::BgRaised, false),
            text(title)
                .size(12.5)
                .font(ui_font(theme, font::Weight::Semibold))
                .color(ColorToken::TextPrimary.color(theme))
                .width(Length::Fixed(130.0)),
            text(detail)
                .size(12)
                .font(ui_font(theme, font::Weight::Normal))
                .color(ColorToken::TextSecondary.color(theme))
                .width(Fill),
            badge(theme, right_badge, ColorToken::Accent, ColorToken::AccentSoft, false),
        ]
        .spacing(10)
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([10, 14])
    .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border))
    .into()
}

fn catalog_button<'a>(
    theme: crate::ui::style::pid_tokens::PidTheme,
    item: &CatalogItem,
    active: bool,
) -> Element<'a, AppMessage> {
    button(
        container(
            text(item.title)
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
        )
        .width(Fill)
        .padding([7, 10])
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
    .on_press(send(Message::SelectCatalog(item.code)))
    .into()
}

fn empty_table_card<'a>(
    theme: crate::ui::style::pid_tokens::PidTheme,
    msg: &'static str,
) -> Element<'a, AppMessage> {
    container(
        text(msg)
            .size(12)
            .font(ui_font(theme, font::Weight::Normal))
            .color(ColorToken::TextMuted.color(theme)),
    )
    .width(Fill)
    .padding(18)
    .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border))
    .into()
}
