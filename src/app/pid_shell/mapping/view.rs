use super::super::appearance::{pair, InterfaceColor};
use super::super::style::{
    action_button, badge, bare_button, card_style, input_style, pid_tooltip, ui_font, ButtonTone,
};
use super::*;
use crate::ui::style::pid_tokens::{ColorToken as C, PidTheme};
use crate::ui::wrap_bar::PosReport;
use iced::widget::{
    button, column, container, row, scrollable, svg, text, text_input, tooltip, Space,
};
use iced::{alignment, font, Fill, Length};
use std::fmt::Write;

fn send(m: Message) -> AppMessage {
    AppMessage::PidShell(Shell::Mapping(m))
}
fn ctrl<'a>(
    theme: PidTheme,
    s: impl Into<String>,
    m: Message,
    primary: bool,
    locked: Option<&str>,
) -> Element<'a, AppMessage> {
    let s = s.into();
    let hint = locked.map(str::to_owned).unwrap_or_else(|| {
        format!(
            "{} · {}",
            s,
            match &m {
                Message::Commit => "仅应用到预览中列出的对象",
                Message::Preview => "查看变更、图纸和受保护的例外",
                Message::Undo => "恢复上次映射和对应对象",
                Message::Locate => "在原图选中来源图元",
                Message::Refresh => "重新读取元件库并检查失效绑定",
                Message::Save => "将草稿与已应用的映射分别保存",
                Message::Missing => "保存意向元件和缺件原因",
                Message::Csv => "在图纸目录生成缺件明细",
                Message::Preset => "只向当前工程保存本组规则",
                Message::UsePreset => "检查已有工程规则",
                Message::Ignore => "记录忽略原因并保留原图",
                Message::Restore => "恢复已忽略的来源",
                Message::Range(_) => "限定应用对象",
                Message::Zoom(_) => "调整原图显示比例",
                Message::ToggleReference => "在当前图例下展开或收起图纸",
                Message::CompareRows(true) => "逐行查看来源与元件",
                Message::CompareRows(false) => "并排查看原图图例与平台元件",
                Message::Select(_) => "切换当前实例",
                _ => "查看或调整当前映射",
            }
        )
    });
    let id = match &m {
        Message::Preview => Some("preview"),
        Message::Commit => Some("commit"),
        Message::Cancel => Some("cancel"),
        Message::Undo => Some("undo"),
        Message::Save => Some("save"),
        Message::Refresh => Some("refresh"),
        Message::Locate => Some("locate"),
        Message::Missing => Some("missing"),
        Message::Csv => Some("csv"),
        Message::ToggleReference => Some("reference"),
        Message::CompareRows(true) => Some("rows"),
        Message::CompareRows(false) => Some("detail"),
        _ => None,
    };
    let control = pid_tooltip(
        theme,
        action_button(
            theme,
            s,
            None,
            if primary {
                ButtonTone::Primary
            } else {
                ButtonTone::Secondary
            },
            locked.is_none().then(|| send(m)),
        ),
        hint,
        tooltip::Position::Bottom,
    );
    if let Some(id) = id {
        crate::ui::wrap_bar::PosReport::owned(format!("PID_MAPPING:{id}"), control).into()
    } else {
        control
    }
}
fn title<'a>(theme: PidTheme, s: impl Into<String>) -> Element<'a, AppMessage> {
    text(s.into())
        .font(ui_font(theme, font::Weight::Semibold))
        .size(15)
        .color(C::TextPrimary.ui(theme))
        .into()
}
fn caption<'a>(theme: PidTheme, s: impl Into<String>) -> Element<'a, AppMessage> {
    text(s.into())
        .font(ui_font(theme, font::Weight::Normal))
        .size(12)
        .color(C::TextSecondary.ui(theme))
        .into()
}
fn hex(color: iced::Color) -> String {
    let [r, g, b, _] = color.into_rgba8();
    format!("#{r:02x}{g:02x}{b:02x}")
}
fn display_span(ink: &[Stroke], ports: &[Point]) -> f64 {
    let Some((l, b, r, t)) = bounds(ink) else {
        return 0.;
    };
    let (cx, cy) = ((l + r) * 0.5, (t + b) * 0.5);
    ports.iter().fold((r - l).max(t - b), |span, (x, y)| {
        span.max(2. * (x - cx).abs()).max(2. * (y - cy).abs())
    })
}

struct DrawingStyle {
    zoom: f32,
    height: f32,
    stroke: C,
    common_span: Option<f64>,
}

fn drawing<'a>(
    theme: PidTheme,
    ink: &[Stroke],
    context: &[Stroke],
    ports: &[Point],
    style: DrawingStyle,
) -> Element<'a, AppMessage> {
    let DrawingStyle {
        zoom,
        height,
        stroke,
        common_span,
    } = style;
    let Some((l, b, r, t)) = bounds(ink) else {
        return caption(theme, "无可用轮廓");
    };
    let span = common_span.unwrap_or_else(|| (r - l).max(t - b)).max(0.001);
    let z = if context.is_empty() { 1.4 } else { 3.5 } / f64::from(zoom);
    let width = span * z;
    let center = ((l + r) * 0.5, (b + t) * 0.5);
    let mut out = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='{} {} {} {}'>",
        -width / 2.,
        -width / 2.,
        width,
        width
    );
    for (lines, color) in [(context, C::LineProcess), (ink, stroke)] {
        let _ = write!(
            out,
            "<path stroke='{}' stroke-width='{}' fill='none' d='",
            hex(color.ui(theme)),
            width / 130.
        );
        for &((x, y), (a, b)) in lines {
            let _ = write!(
                out,
                "M{} {}L{} {} ",
                x - center.0,
                center.1 - y,
                a - center.0,
                center.1 - b
            );
        }
        out.push_str("'/>");
    }
    for &(x, y) in ports {
        let _ = write!(
            out,
            "<circle cx='{}' cy='{}' r='{}' fill='{}'/>",
            x - center.0,
            center.1 - y,
            width / 42.,
            hex(C::Success.ui(theme))
        );
    }
    out.push_str("</svg>");
    svg(svg::Handle::from_memory(out.into_bytes()))
        .width(Fill)
        .height(height)
        .into()
}
fn flag<'a>(theme: PidTheme, s: &str) -> Element<'a, AppMessage> {
    let (c, b) = match s {
        "冲突" => (C::Danger, C::DangerSoft),
        "待补库" => {
            return container(
                text(s.to_owned())
                    .size(11)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(pair(theme, 0x624d9b, 0xc9b3ff)),
            )
            .padding([3, 8])
            .style(move |_| iced::widget::container::Style {
                background: Some(iced::Background::Color(pair(theme, 0xf2ecff, 0x352c50))),
                border: iced::Border {
                    radius: 7.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .into()
        }
        "已确认" => (C::Success, C::SuccessSoft),
        "已忽略" => (C::TextSecondary, C::BgRaised),
        _ => (C::Amber, C::AmberSoft),
    };
    badge(theme, s, c, b, false)
}
pub(crate) fn view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let st = &app.pid_shell.mapping;
    let lib = &app.pid_symbols;
    let bc = &app.pid_shell.batch_convert;
    let lock = if app.read_only || app.collab.readonly {
        Some("当前只读，请进入可编辑会话")
    } else if bc.running || app.pid_shell.export_modal.running {
        Some("请等待识别或导出完成")
    } else {
        None
    };
    let (window, height) = app.pid_shell.window().unwrap_or((1600., 1000.));
    let width = window - app.pid_shell.nav_width_for(PidScreen::LegendMapping);
    let compact = width < 1130.;
    let narrow = width < 900.;
    let gap = if compact { 7 } else { 16 };
    let pad = if compact { 7 } else { 14 };
    let mut head = row![
        text("图例映射")
            .size(if compact { 21 } else { 28 })
            .font(ui_font(theme, font::Weight::Bold))
            .color(C::TextPrimary.ui(theme)),
        caption(
            theme,
            format!("{} 张图纸 · {} 处来源", st.versions.len(), st.rows.len())
        ),
        Space::new().width(if compact {
            4
        } else if width > 1370. {
            200
        } else {
            24
        }),
        ctrl(
            theme,
            "撤销",
            Message::Undo,
            false,
            lock.or(st.undo.is_none().then_some("暂无可撤销的映射"))
        ),
        ctrl(
            theme,
            "暂存草稿",
            Message::Save,
            false,
            lock.or(st.selected().is_none().then_some("请先选择源符号"))
        ),
        ctrl(theme, "刷新元件库", Message::Refresh, false, None)
    ]
    .spacing(8)
    .align_y(alignment::Vertical::Center);
    if st.batch {
        head = head.push(action_button(
            theme,
            "批量结果",
            None,
            ButtonTone::Subtle,
            Some(AppMessage::PidShell(Shell::Show(PidScreen::BatchConvert))),
        ))
    }
    if !st.rows.is_empty() && !bc.running {
        head = head
            .push(ctrl(
                theme,
                "逐行对照",
                Message::CompareRows(true),
                st.rows_view,
                None,
            ))
            .push(ctrl(
                theme,
                "放大核对",
                Message::CompareRows(false),
                !st.rows_view,
                None,
            ));
    }
    let mut page = column![head.wrap()]
        .spacing(if compact { 7 } else { 14 })
        .padding(iced::Padding {
            top: 5.,
            right: if compact { 10. } else { 24. },
            bottom: 8.,
            left: 4.,
        })
        .width(Fill)
        .height(Fill);
    if app.read_only || app.collab.readonly {
        page = page.push(caption(
            theme,
            "当前为只读会话，可查看图例，不能应用或保存映射",
        ));
    }
    if !st.note.is_empty() {
        page = page.push(caption(theme, st.note.clone()));
    }
    if bc.running || st.rows.is_empty() {
        return page
            .push(
                container(
                    column![
                        title(
                            theme,
                            if bc.running {
                                "正在识别图例"
                            } else {
                                "暂无可映射的源符号"
                            }
                        ),
                        caption(
                            theme,
                            if bc.running {
                                "返回队列查看进度或取消转换"
                            } else {
                                "请添加 DWG 或 DXF 图纸并开始识别，也可以从图纸核对页反查。"
                            }
                        ),
                        action_button(
                            theme,
                            "返回批量转换",
                            None,
                            ButtonTone::Primary,
                            Some(AppMessage::PidShell(Shell::Show(PidScreen::BatchConvert)))
                        )
                    ]
                    .spacing(16),
                )
                .center(Fill),
            )
            .into();
    }
    let statuses: Vec<_> = st
        .rows
        .iter()
        .map(|s| status(s, st.book.get(s), lib, &st.ts))
        .collect();
    let mut groups: BTreeMap<_, Vec<usize>> = BTreeMap::new();
    for (i, s) in st.rows.iter().enumerate() {
        let d = st.book.get(s);
        let extra = d.filter(|d| d.exception).map(|_| i);
        groups
            .entry((s.group(), statuses[i], extra))
            .or_default()
            .push(i);
    }
    let mut filters = row![].spacing(4);
    for f in ["", "待确认", "冲突", "待补库", "待复核", "已确认", "已忽略"] {
        let n = groups
            .keys()
            .filter(|(_, k, _)| f.is_empty() || f == *k)
            .count();
        let label = format!("{} {n}", if f.is_empty() { "全部" } else { f });
        let color = if st.filter == f {
            C::Accent
        } else {
            C::TextSecondary
        };
        filters = filters.push(
            button(text(label).size(12).color(color.ui(theme)))
                .padding(5)
                .style(bare_button)
                .on_press(send(Message::Filter(f.into()))),
        );
    }
    let mut list = column![].spacing(5).width(Fill);
    let mut matches = 0;
    let query = st.group_query.trim().to_lowercase();
    for ((_, status, _), ids) in &groups {
        if !st.filter.is_empty() && st.filter != *status {
            continue;
        }
        let i = ids[0];
        let s = &st.rows[i];
        let active = ids.contains(&st.pos);
        let n = ids
            .iter()
            .map(|&j| &st.rows[j].path)
            .collect::<BTreeSet<_>>()
            .len();
        let index = if active { st.pos } else { i };
        let row: Element<'_, AppMessage> = if st.rows_view {
            let item = &st.rows[index];
            let choice = if active {
                st.pick.and_then(|idx| st.ts.get(idx))
            } else if let Some(draft) = st.store.data.drafts.get(&item.id()) {
                draft
                    .choice
                    .as_ref()
                    .filter(|target| st.ts.contains(target))
            } else if let Some(d) = st.book.get(item) {
                match &d.choice {
                    Choice::Bound(t) if st.ts.contains(t) => Some(t),
                    _ => None,
                }
            } else {
                st.project_choices
                    .get(&item.group())
                    .filter(|target| st.ts.contains(target))
            };
            if !query.is_empty()
                && !matches_group(item, choice, &query)
                && !ids
                    .iter()
                    .any(|&j| st.rows[j].tag.to_lowercase().contains(&query))
            {
                continue;
            }
            let (target, hint): (Element<'_, AppMessage>, String) = if let Some(t) = choice {
                if let Some(def) = lib.preview(&t.block) {
                    let ports = def
                        .ports
                        .iter()
                        .map(|p| (p.at[0], p.at[1]))
                        .collect::<Vec<_>>();
                    let target = row![
                        container(drawing(
                            theme,
                            &symbol_strokes(def),
                            &[],
                            &ports,
                            DrawingStyle {
                                zoom: 1.,
                                height: 48.,
                                stroke: C::Accent,
                                common_span: None
                            },
                        ))
                        .width(if compact { 50 } else { 78 }),
                        column![
                            caption(theme, t.title.clone()),
                            caption(theme, format!("{} · {} 口", label(&t.kind), ports.len()))
                        ]
                        .width(Fill)
                    ]
                    .spacing(7)
                    .align_y(alignment::Vertical::Center);
                    let hint = if ports.len() != item.ports.len() {
                        "连接点数量不同"
                    } else if *status == "已确认" {
                        "已核对"
                    } else {
                        "核对连接点与方向"
                    };
                    (target.into(), hint.into())
                } else {
                    (caption(theme, "元件不可用"), "刷新元件库".into())
                }
            } else {
                let hint = match *status {
                    "已忽略" => "已保留原图",
                    "冲突" => "检查候选冲突",
                    "待补库" => "缺少标准元件",
                    _ => "打开核对并选择候选",
                };
                (caption(theme, "尚未选择元件"), hint.into())
            };
            row![
                container(drawing(
                    theme,
                    &item.ink,
                    &[],
                    &item.ports,
                    DrawingStyle {
                        zoom: 1.,
                        height: 48.,
                        stroke: C::TextPrimary,
                        common_span: None
                    },
                ))
                .width(if compact { 50 } else { 78 }),
                column![
                    caption(theme, item.name.clone()),
                    caption(theme, format!("{n} 张图纸 · {} 处", ids.len()))
                ]
                .width(Length::FillPortion(3)),
                super::super::style::icon_tinted(
                    include_bytes!("../../../../assets/icons/ui/arrow_long_right.svg"),
                    16.,
                    theme,
                    C::Accent
                ),
                container(target).width(Length::FillPortion(4)),
                container(flag(theme, status)).width(78),
                container(caption(theme, hint)).width(Length::FillPortion(2)),
                super::super::style::icon_tinted(
                    include_bytes!("../../../../assets/icons/ui/tri_right.svg"),
                    11.,
                    theme,
                    C::TextSecondary
                )
            ]
            .spacing(if compact { 5 } else { 14 })
            .align_y(alignment::Vertical::Center)
            .into()
        } else {
            let details = column![
                caption(theme, s.name.clone()),
                caption(theme, format!("{n} 图 · {} 处", ids.len())),
            ]
            .spacing(3)
            .width(Fill);
            let mut inner = row![container(drawing(
                theme,
                &s.ink,
                &[],
                &[],
                DrawingStyle {
                    zoom: 1.,
                    height: if compact { 30. } else { 40. },
                    stroke: if active { C::Accent } else { C::TextPrimary },
                    common_span: None
                },
            ))
            .width(if compact { 32 } else { 50 })]
            .align_y(alignment::Vertical::Center)
            .spacing(6);
            if compact {
                inner = inner.push(details.push(flag(theme, status)));
            } else {
                inner = inner.push(details).push(flag(theme, status));
            }
            inner.into()
        };
        let action = if st.rows_view || active {
            Message::InspectGroup(index)
        } else {
            Message::Select(index)
        };
        matches += 1;
        list = list.push(PosReport::owned(
            format!("PID_MAPPING:group:{index}"),
            button(
                container(row)
                    .padding(if compact { 6 } else { 12 })
                    .width(Fill)
                    .style(move |_| {
                        card_style(
                            theme,
                            if active { C::AccentSoft } else { C::BgPanel },
                            if active { C::BorderStrong } else { C::Border },
                        )
                    }),
            )
            .padding(0)
            .width(Fill)
            .style(bare_button)
            .on_press(send(action)),
        ));
    }
    if matches == 0 {
        list = list.push(caption(theme, "无匹配图例，请调整筛选或搜索条件"));
    }
    if st.rows_view {
        let search = text_input("搜索图例、位号或元件", &st.group_query)
            .on_input(|v| send(Message::FindGroup(v)))
            .width(if compact { 195 } else { 282 })
            .size(13)
            .padding(9)
            .font(ui_font(theme, font::Weight::Normal))
            .style(move |g, s| input_style(theme, g, s));
        let rows = column![
            row![
                title(theme, "图例对照"),
                caption(theme, format!("{matches} 组")),
                Space::new().width(Fill),
                search
            ]
            .align_y(alignment::Vertical::Center)
            .spacing(10),
            filters.wrap(),
            row![
                container(caption(theme, "原图图例与出现次数")).width(Length::FillPortion(4)),
                container(caption(theme, "平台元件")).width(Length::FillPortion(4)),
                container(caption(theme, "映射状态")).width(78),
                container(caption(theme, "核对提示")).width(Length::FillPortion(2))
            ]
            .spacing(12),
            scrollable(list).spacing(4).height(Fill)
        ]
        .spacing(10)
        .height(Fill);
        return page
            .push(
                container(rows)
                    .padding(pad)
                    .width(Fill)
                    .height(Fill)
                    .style(move |_| card_style(theme, C::BgPanel, C::Border)),
            )
            .into();
    }
    let left = container(
        column![
            title(theme, format!("原图图例 · {} 组", groups.len())),
            filters.wrap(),
            scrollable(list).spacing(4).height(Fill)
        ]
        .spacing(7),
    )
    .padding(pad)
    .width(Length::FillPortion(if narrow { 24 } else { 22 }))
    .height(Fill)
    .style(move |_| card_style(theme, C::BgPanel, C::Border));
    let Some(s) = st.selected() else {
        return page
            .push(row![
                left,
                container(caption(theme, "当前筛选下没有图例")).center(Fill)
            ])
            .into();
    };
    let ids = groups.values().find(|v| v.contains(&st.pos)).unwrap();
    let j = ids.iter().position(|&i| i == st.pos).unwrap_or_default();
    let focus_height = if height < 660. {
        85.
    } else if compact {
        120.
    } else {
        190.
    };
    let selected = st.pick.and_then(|i| st.ts.get(i));
    let symbol = selected.and_then(|t| {
        lib.preview(&t.block).map(|def| {
            let ports = def
                .ports
                .iter()
                .map(|p| (p.at[0], p.at[1]))
                .collect::<Vec<_>>();
            (t, symbol_strokes(def), ports)
        })
    });
    let source_span = display_span(&s.ink, &s.ports);
    let span = symbol.as_ref().map_or(source_span, |(_, ink, ports)| {
        source_span.max(display_span(ink, ports))
    });
    let source = container(
        column![
            caption(theme, "原图图例"),
            title(theme, s.name.clone()),
            drawing(
                theme,
                &s.ink,
                &[],
                &s.ports,
                DrawingStyle {
                    zoom: 1.,
                    height: focus_height,
                    stroke: C::TextPrimary,
                    common_span: Some(span)
                },
            ),
            caption(theme, format!("{} 个连接点", s.ports.len())),
        ]
        .spacing(7)
        .align_x(alignment::Horizontal::Center)
        .width(Fill),
    )
    .padding(pad)
    .width(Fill)
    .style(move |_| card_style(theme, C::BgRaised, C::Border));
    let target: Element<'_, AppMessage> = if let Some((t, ink, ports)) = symbol {
        column![
            caption(theme, "平台元件"),
            text(t.title.clone())
                .size(15)
                .font(ui_font(theme, font::Weight::Bold))
                .color(C::Accent.ui(theme)),
            drawing(
                theme,
                &ink,
                &[],
                &ports,
                DrawingStyle {
                    zoom: 1.,
                    height: focus_height,
                    stroke: C::Accent,
                    common_span: Some(span)
                },
            ),
            caption(theme, format!("{} · {} 口", t.spec, ports.len()))
        ]
        .spacing(7)
        .align_x(alignment::Horizontal::Center)
        .width(Fill)
        .into()
    } else {
        column![
            caption(theme, "平台元件"),
            container(caption(
                theme,
                if selected.is_some() {
                    "元件已失效，请刷新元件库"
                } else {
                    "请在右栏选择元件"
                }
            ))
            .center_x(Fill)
            .center_y(focus_height + 36.)
        ]
        .spacing(7)
        .align_x(alignment::Horizontal::Center)
        .width(Fill)
        .into()
    };
    let target = container(target)
        .width(Fill)
        .padding(pad)
        .style(move |_| card_style(theme, C::BgRaised, C::Border));
    let mut middle = column![
        row![
            title(theme, "图例对照"),
            flag(theme, statuses[st.pos]),
            Space::new().width(Fill),
            caption(theme, s.tag.clone())
        ]
        .align_y(alignment::Vertical::Center)
        .spacing(7),
        PosReport::owned(
            "PID_MAPPING:pair".to_owned(),
            row![
                source,
                super::super::style::icon_tinted(
                    include_bytes!("../../../../assets/icons/ui/arrow_long_right.svg"),
                    if narrow { 12. } else { 19. },
                    theme,
                    C::Accent
                ),
                target
            ]
            .align_y(alignment::Vertical::Center)
            .spacing(if compact { 3 } else { 8 })
        ),
        caption(
            theme,
            format!(
                "原图识别置信度 {:.0}% · 图层 {}",
                s.confidence * 100.,
                s.layer
            )
        )
    ]
    .spacing(if compact { 7 } else { 12 })
    .width(Fill);
    if let Some(reason) = &s.valve_hold {
        middle = middle.push(flag(theme, reason));
    }
    if s.ignored && st.book.get(s).is_none() {
        middle = middle.push(caption(
            theme,
            "已按图层、非业务图块或识别规则忽略。选择恢复可重新核对。",
        ));
    }
    if let Some(d) = st.book.get(s) {
        match &d.choice {
            Choice::Ignore(reason) => {
                middle = middle.push(caption(theme, format!("忽略原因 · {reason}")))
            }
            Choice::Bound(t) if !st.ts.contains(t) => {
                middle = middle.push(flag(theme, "原元件已移除或换版，请重新核对"))
            }
            Choice::Missing { intent, reason } => {
                middle = middle.push(caption(theme, format!("待补库 · {intent} · {reason}")))
            }
            _ => {}
        }
    }
    if let Some(t) = st.pick.and_then(|i| st.ts.get(i)) {
        if let Some(def) = lib.preview(&t.block) {
            let ports: Vec<_> = def.ports.iter().map(|p| (p.at[0], p.at[1])).collect();
            let directions = def
                .ports
                .iter()
                .map(|p| {
                    use crate::pid::symbols::PortDir;
                    match p.direction {
                        PortDir::In => "流入",
                        PortDir::Out => "流出",
                        PortDir::Bidir => "双向",
                        PortDir::Unknown => "待核",
                    }
                })
                .collect::<Vec<_>>()
                .join(" / ");
            middle = middle.push(caption(
                theme,
                format!("目标连接点 {} 个 · {}", ports.len(), directions),
            ));
            let info = recommend(s, lib, std::slice::from_ref(t), "");
            if let Some(candidate) = info.first() {
                middle = middle.push(caption(
                    theme,
                    format!("匹配依据 · {}", candidate.reasons.join("，")),
                ));
                if let Some(msg) = &candidate.conflict {
                    middle = middle.push(flag(theme, msg));
                }
            }
            middle = middle.push(caption(
                theme,
                format!(
                    "{} · {} · {} · 版本 {}",
                    t.standard,
                    label(&t.kind),
                    t.spec,
                    t.revision.chars().take(8).collect::<String>()
                ),
            ));
        }
    }
    if st.project_choices.contains_key(&s.group()) && st.book.get(s).is_none() {
        middle = middle.push(caption(theme, "已有本项目规则 · 核对后可预览应用"));
    }
    let reference = row![
        container(drawing(
            theme,
            &s.ink,
            &s.context,
            &s.ports,
            DrawingStyle {
                zoom: 1.,
                height: 44.,
                stroke: C::TextPrimary,
                common_span: None
            },
        ))
        .width(if compact { 40 } else { 78 }),
        column![
            caption(theme, "原图参考"),
            caption(
                theme,
                format!(
                    "{} · 第 {} 处，共 {} 处",
                    s.path.file_name().unwrap_or_default().to_string_lossy(),
                    j + 1,
                    ids.len()
                )
            )
        ]
        .spacing(3)
        .width(Fill),
        ctrl(
            theme,
            if st.reference_open {
                "收起图纸"
            } else {
                "展开图纸"
            },
            Message::ToggleReference,
            false,
            None
        )
    ]
    .spacing(6)
    .align_y(alignment::Vertical::Center);
    middle = middle.push(reference);
    if st.reference_open {
        middle = middle
            .push(PosReport::owned(
                "PID_MAPPING:drawing".to_owned(),
                drawing(
                    theme,
                    &s.ink,
                    &s.context,
                    &s.ports,
                    DrawingStyle {
                        zoom: st.zoom,
                        height: 190.,
                        stroke: C::Accent,
                        common_span: None,
                    },
                ),
            ))
            .push(
                row![
                    ctrl(
                        theme,
                        "上一处",
                        Message::Select(ids[(j + ids.len() - 1) % ids.len()]),
                        false,
                        None
                    ),
                    ctrl(
                        theme,
                        "下一处",
                        Message::Select(ids[(j + 1) % ids.len()]),
                        false,
                        None
                    ),
                    ctrl(theme, "定位原图", Message::Locate, false, None),
                    ctrl(theme, "−", Message::Zoom(0.8), false, None),
                    ctrl(theme, "＋", Message::Zoom(1.25), false, None)
                ]
                .spacing(5)
                .wrap(),
            )
            .push(caption(
                theme,
                format!(
                    "位置 {:.2}, {:.2} · {}°{} · 关联管线 {}",
                    s.at.0,
                    s.at.1,
                    s.angle,
                    if s.mirrored { " · 镜像" } else { "" },
                    if s.lines.is_empty() {
                        "尚未确定".into()
                    } else {
                        s.lines.join("、")
                    }
                ),
            ));
    }
    let middle = container(scrollable(middle).spacing(4))
        .padding(pad)
        .width(Length::FillPortion(if narrow { 46 } else { 53 }))
        .height(Fill)
        .style(move |_| card_style(theme, C::BgPanel, C::Border));
    let mut right = column![
        title(theme, "平台元件"),
        caption(
            theme,
            format!("{} · 选择元件与适用类型", lib.current_standard())
        ),
        text_input(
            if narrow {
                "名称、别名或规格"
            } else {
                "搜索名称、别名、规格或类型"
            },
            &st.query
        )
        .size(12)
        .font(ui_font(theme, font::Weight::Normal))
        .on_input(|s| send(Message::Query(s)))
        .style(move |g, s| input_style(theme, g, s))
        .padding(8)
    ]
    .spacing(9);
    if let Some(msg) = &st.library_error {
        right = right.push(caption(theme, msg.clone()));
    }
    // The choices and their parent scroll independently on shorter windows.
    // Each embedded scrollbar needs its own gutter to keep the final glyphs visible.
    let mut choices = column![].spacing(5);
    let available = recommend(s, lib, &st.ts, &st.query);
    if available.is_empty() {
        choices = choices.push(caption(theme, "没有匹配项，可登记待补库"));
    }
    for c in available {
        let Some(i) = st.ts.iter().position(|t| *t == c.target) else {
            continue;
        };
        let t = &st.ts[i];
        let selected = st.pick == Some(i);
        let Some(def) = lib.preview(&t.block) else {
            continue;
        };
        let visual = crate::ui::window::pid_palette::symbol_icon(
            &def.geometry,
            if compact { 27. } else { 40. },
            C::TextPrimary.ui(theme),
        );
        let summary = column![
            caption(theme, format!("{} · {}", t.title, label(&t.kind))),
            caption(
                theme,
                format!(
                    "{} 个连接点 {} {}",
                    def.ports.len(),
                    t.spec,
                    c.conflict.as_deref().unwrap_or("")
                )
            )
        ]
        .spacing(3)
        .width(Fill);
        choices = choices.push(
            button(
                container(row![visual, summary].spacing(7))
                    .padding(8)
                    .width(Fill)
                    .style(move |_| {
                        card_style(
                            theme,
                            if selected { C::AccentSoft } else { C::BgPanel },
                            if selected { C::Accent } else { C::Border },
                        )
                    }),
            )
            .width(Fill)
            .padding(0)
            .style(bare_button)
            .on_press(send(Message::Pick(i))),
        );
    }
    right = right
        .push(scrollable(choices).spacing(4).height(if height < 660. {
            125
        } else if compact {
            190
        } else {
            250
        }))
        .push(
            text_input("意向元件", &st.intent)
                .on_input(|v| send(Message::Intent(v)))
                .style(move |g, s| input_style(theme, g, s))
                .padding(7),
        )
        .push(
            text_input("缺件、改类或忽略原因", &st.reason)
                .on_input(|v| send(Message::Reason(v)))
                .style(move |g, s| input_style(theme, g, s))
                .padding(7),
        )
        .push(
            row![
                ctrl(theme, "登记待补库", Message::Missing, false, lock),
                ctrl(theme, "导出清单", Message::Csv, false, None)
            ]
            .spacing(5)
            .wrap(),
        )
        .push(
            row![
                ctrl(theme, "忽略", Message::Ignore, false, lock),
                ctrl(theme, "恢复", Message::Restore, false, lock)
            ]
            .spacing(5),
        )
        .push(
            row![
                ctrl(theme, "另存项目规则", Message::Preset, false, lock),
                ctrl(theme, "复用规则", Message::UsePreset, false, lock),
                ctrl(theme, "移除规则", Message::ClearPreset, false, lock),
                ctrl(theme, "重读草稿", Message::Reload, false, None),
                ctrl(theme, "恢复旧版", Message::Revert, false, lock)
            ]
            .spacing(5)
            .wrap(),
        );
    let right = container(scrollable(right).spacing(4))
        .padding(pad)
        .width(Length::FillPortion(if narrow { 30 } else { 25 }))
        .height(Fill)
        .style(move |_| card_style(theme, C::BgPanel, C::Border));
    page = page.push(
        row![left, middle, right]
            .spacing(gap)
            .width(Fill)
            .height(Fill),
    );
    if let Some((_, p)) = &st.pending {
        let target = match p.decision.as_ref().map(|d| &d.choice) {
            Some(Choice::Bound(t)) => format!("{} · {}", t.title, label(&t.kind)),
            Some(Choice::Missing { intent, .. }) => format!("待补库 · {intent}"),
            Some(Choice::Ignore(_)) => "忽略".into(),
            Some(Choice::ReviewAgain) => "恢复核对".into(),
            None => "恢复核对".into(),
        };
        let drawing_count = p
            .affected
            .iter()
            .map(|&idx| &st.rows[idx].path)
            .collect::<BTreeSet<_>>()
            .len();
        let mut details = column![].spacing(3);
        for &i in &p.affected {
            let s = &st.rows[i];
            let old = match st.book.get(s).map(|d| &d.choice) {
                Some(Choice::Bound(t)) => t.title.clone(),
                _ => statuses[i].to_owned(),
            };
            details = details.push(caption(
                theme,
                format!(
                    "{}  {}  ({:.1}, {:.1})  {} → {} · {} 条关联管线待核",
                    s.path.file_name().unwrap_or_default().to_string_lossy(),
                    s.tag,
                    s.at.0,
                    s.at.1,
                    old,
                    target,
                    s.lines.len()
                ),
            ));
        }
        page = page.push(
            row![
                column![
                    title(
                        theme,
                        format!(
                            "影响 {drawing_count} 张图纸 · {} 处 · 已保护 {} 处例外",
                            p.affected.len(),
                            p.protected
                        )
                    ),
                    scrollable(details).spacing(4).height(82)
                ]
                .width(Fill),
                ctrl(theme, "取消", Message::Cancel, false, None),
                ctrl(theme, "确认应用", Message::Commit, true, lock)
            ]
            .spacing(10)
            .align_y(alignment::Vertical::Center),
        );
    } else {
        let mut bar = row![caption(theme, "应用范围"), Space::new().width(Fill)]
            .spacing(8)
            .align_y(alignment::Vertical::Center);
        for scope in [Scope::One, Scope::Sheet, Scope::Batch] {
            let label = if scope == st.selected_scope() {
                format!("● {}", scope.title())
            } else {
                scope.title().into()
            };
            bar = bar.push(ctrl(theme, label, Message::Range(scope), false, None));
        }
        page = page.push(bar.push(ctrl(
            theme,
            "预览影响",
            Message::Preview,
            true,
            lock.or(st.pick.is_none().then_some("请选择元件及适用类型")),
        )));
    }
    page.into()
}

fn matches_group(source: &Source, target: Option<&Target>, query: &str) -> bool {
    source.name.to_lowercase().contains(query)
        || target.is_some_and(|t| {
            [t.title.as_str(), t.spec.as_str(), t.block.as_str()]
                .iter()
                .any(|name| name.to_lowercase().contains(query))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparison_includes_off_outline_ports_and_uses_a_common_scale() {
        let a = [((-3., -1.), (3., 1.))];
        let b = [((10., 20.), (18., 22.))];
        assert_eq!(display_span(&a, &[]), 6.);
        assert_eq!(display_span(&a, &[(5., 0.)]), 10.);
        assert_eq!(display_span(&b, &[]), 8.);
        assert_eq!(display_span(&[], &[]), 0.);
    }
}
