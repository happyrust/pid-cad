//! 第二工作区「绘图编辑」· 工程清册与打包移交（E05）。
//! 聚合 11 套工程清册（00–10）与 4 项安全合规底稿（S1–S4），
//! 并在「打包移交」前执行严重错误与重号发布门禁检查。

use std::time::{SystemTime, UNIX_EPOCH};

use iced::widget::{button, column, container, row, scrollable, text, Space};
use iced::{alignment, font, Element, Fill, Length, Task};

use super::style::{
    action_button, badge, bare_button, card_style, panel_style, ui_font, ButtonTone,
};
use super::{Message as ShellMessage, PidScreen, ViewFn};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::pid::bom::{
    self, csv_bytes, rows as bom_rows, symbol_labels, Bom, BomError, BomOptions, BomScope,
    BomSource, Quantity,
};
use crate::pid::drc::{self, CheckReport, Trigger};
use crate::pid::project_index::{summarize, ObjectKind, SummaryMeta, SummarySource, DEFAULT_TOLERANCE};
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
    CatalogItem { code: "07", title: "07 绝热与伴热清册", desc: "带绝热/保冷/伴热属性管道明细", is_safety: false },
    CatalogItem { code: "08", title: "08 跨图接口清册", desc: "页间连接符来向与去向配对清单", is_safety: false },
    CatalogItem { code: "09", title: "09 变更与豁免清册", desc: "手工覆盖字段与校审豁免审计记录", is_safety: false },
    CatalogItem { code: "10", title: "10 综合材料总表", desc: "全图全部工艺物料与设备总览（同位号去重）", is_safety: false },
    CatalogItem { code: "S1", title: "S1 危险介质与工况底稿", desc: "易燃/有毒工艺介质管线合规摘要", is_safety: true },
    CatalogItem { code: "S2", title: "S2 安全泄放与超压保护", desc: "安全阀、爆破片与泄压旁路核查", is_safety: true },
    CatalogItem { code: "S3", title: "S3 安全联锁信号底稿", desc: "SIS 联锁仪表回路与信号线归集", is_safety: true },
    CatalogItem { code: "S4", title: "S4 合规校审签核底稿", desc: "发布前零阻断校审证明与签核结论", is_safety: true },
];

#[derive(Debug)]
pub struct State {
    pub selected_code: &'static str,
    pub package_summary: Option<String>,
    pub package_error: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            selected_code: "10",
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

fn evaluate_drawing_data(
    app: &OpenCADStudio,
) -> Option<(Result<Bom, String>, CheckReport, String)> {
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
        drawing_id.clone()
    };
    let rules = app.pid_shell.tag_rules.effective_ruleset();
    let report = drc::check_drawing(doc, path, &rules, Trigger::BeforePublish);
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
    let bom_res = bom::build(&[summary], &opts).map_err(|err| match err {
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
    Some((bom_res, report, dwg_label))
}

pub(crate) fn update(app: &mut OpenCADStudio, message: Message) -> Task<AppMessage> {
    match message {
        Message::SelectCatalog(code) => {
            app.pid_shell.bom.selected_code = code;
            app.pid_shell.bom.package_error = None;
            Task::none()
        }
        Message::DeliverPackage => {
            let Some((bom_res, report, dwg_id)) = evaluate_drawing_data(app) else {
                app.pid_shell.bom.package_error = Some("当前未打开可移交的图纸。".to_owned());
                return Task::none();
            };
            if report.blocked {
                app.pid_shell.bom.package_error = Some(format!(
                    "发布门禁拦截：当前存在 {} 项未整改的严重错误，请先前往「工程校审」清零严重错误后再打包移交。",
                    report.summary.errors
                ));
                app.pid_shell.bom.package_summary = None;
                return Task::none();
            }
            match bom_res {
                Ok(b) => {
                    let table_rows = bom_rows(&b, None).unwrap_or_default();
                    let csv_len = csv_bytes(&table_rows).len();
                    app.pid_shell.bom.package_error = None;
                    app.pid_shell.bom.package_summary = Some(format!(
                        "发布门禁全项放行！已完成图纸「{dwg_id}」清册与底稿打包校验（共 {} 条清册明细 / 材料表导出载荷 {} 字节）。",
                        b.rows.len(),
                        csv_len
                    ));
                    app.command_line.push_output(&format!(
                        "清册打包移交门禁放行：图纸「{dwg_id}」，共 {} 条明细。",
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
        .is_some_and(|(b_res, rep, _)| rep.blocked || b_res.is_err());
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
            action_button(
                theme,
                "前往工程校审 →",
                None,
                ButtonTone::Secondary,
                Some(send(Message::GoToValidation)),
            ),
            action_button(
                theme,
                "返回编辑器",
                Some(include_bytes!("../../../assets/icons/ui/arrow_long_right.svg")),
                ButtonTone::Subtle,
                Some(send(Message::GoToEditor)),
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
        Some((Err(bom_err), _, _)) => {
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
        Some((Ok(bom_data), report, dwg_id)) => {
            if current_cat.code == "06" {
                if bom_data.pipe_summary.is_empty() {
                    right_col = right_col.push(empty_table_card(theme, "管道材料汇总表暂无可用管线数据"));
                } else {
                    for p in &bom_data.pipe_summary {
                        right_col = right_col.push(
                            container(
                                row![
                                    text(format!(
                                        "等级 {} · {} · 绝热 {}",
                                        if p.pipe_class.is_empty() { "未填" } else { p.pipe_class.as_str() },
                                        if p.nominal_diameter.is_empty() { "—" } else { p.nominal_diameter.as_str() },
                                        if p.insulation_class.is_empty() { "无" } else { p.insulation_class.as_str() }
                                    ))
                                    .size(12.5)
                                    .font(ui_font(theme, font::Weight::Semibold))
                                    .color(ColorToken::TextPrimary.color(theme))
                                    .width(Fill),
                                    badge(
                                        theme,
                                        format!("{:.2} {}", p.length, p.unit),
                                        ColorToken::Accent,
                                        ColorToken::AccentSoft,
                                        false,
                                    ),
                                ]
                                .align_y(alignment::Vertical::Center),
                            )
                            .width(Fill)
                            .padding([10, 14])
                            .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border)),
                        );
                    }
                }
            } else if current_cat.code == "S4" || current_cat.code == "00" {
                right_col = right_col.push(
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
                );
            } else {
                let matched_rows: Vec<_> = bom_data
                    .rows
                    .iter()
                    .filter(|r| match current_cat.code {
                        "01" => r.kind == ObjectKind::Equipment,
                        "02" => r.kind == ObjectKind::Valve,
                        "03" => r.kind == ObjectKind::PipeLine,
                        "04" => r.kind == ObjectKind::Instrument,
                        "05" => r.kind == ObjectKind::Fitting,
                        _ => true,
                    })
                    .collect();

                if matched_rows.is_empty() {
                    right_col = right_col.push(empty_table_card(theme, "该清册分类下暂无已汇总对象，可在绘制并填好位号后自动聚合"));
                } else {
                    for r in matched_rows {
                        let qty_str = match r.quantity {
                            Quantity::Count(n) => format!("{n} {}", r.unit),
                            Quantity::Length(len) => format!("{len:.2} {}", r.unit),
                        };
                        right_col = right_col.push(
                            container(
                                row![
                                    badge(
                                        theme,
                                        kind_text(r.kind),
                                        ColorToken::TextSecondary,
                                        ColorToken::BgRaised,
                                        false,
                                    ),
                                    text(r.tag.clone())
                                        .size(12.5)
                                        .font(ui_font(theme, font::Weight::Semibold))
                                        .color(ColorToken::TextPrimary.color(theme))
                                        .width(Length::Fixed(130.0)),
                                    text(format!("{} · 规格：{}", r.name, if r.spec.is_empty() { "—" } else { r.spec.as_str() }))
                                        .size(12)
                                        .font(ui_font(theme, font::Weight::Normal))
                                        .color(ColorToken::TextSecondary.color(theme))
                                        .width(Fill),
                                    badge(theme, qty_str, ColorToken::Accent, ColorToken::AccentSoft, false),
                                ]
                                .spacing(10)
                                .align_y(alignment::Vertical::Center),
                            )
                            .width(Fill)
                            .padding([10, 14])
                            .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border)),
                        );
                    }
                }
            }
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
        text("发布门禁已通过：无未处理严重错误与重号，可打包生成清册交付物")
            .size(12)
            .font(ui_font(theme, font::Weight::Medium))
            .color(ColorToken::Success.color(theme))
    };

    let footer = container(
        row![
            gate_status,
            Space::new().width(Fill),
            action_button(
                theme,
                "打包移交",
                Some(include_bytes!("../../../assets/icons/ui/file_export.svg")),
                ButtonTone::Primary,
                (has_drawing && !gate_blocked).then(|| send(Message::DeliverPackage)),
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
