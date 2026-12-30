use super::super::style::{
    action_button, badge, bare_button, card_style, input_style, panel_style, pid_tooltip, ui_font,
    ButtonTone,
};
use super::*;
use crate::ui::style::pid_tokens::{ColorToken as C, PidTheme};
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
                Message::Locate => "在原图选中来源图元与关联文字",
                Message::ExcludeText => "仅排除所选原文，保留原字和阀体",
                Message::RestoreText => "将原文放回待核队列，不自动配号",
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
        .color(C::TextPrimary.color(theme))
        .into()
}
fn caption<'a>(theme: PidTheme, s: impl Into<String>) -> Element<'a, AppMessage> {
    text(s.into())
        .font(ui_font(theme, font::Weight::Normal))
        .size(12)
        .color(C::TextSecondary.color(theme))
        .into()
}
fn hex(color: iced::Color) -> String {
    let [r, g, b, _] = color.into_rgba8();
    format!("#{r:02x}{g:02x}{b:02x}")
}
fn drawing<'a>(
    theme: PidTheme,
    ink: &[Stroke],
    context: &[Stroke],
    ports: &[Point],
    zoom: f32,
    height: f32,
) -> Element<'a, AppMessage> {
    plot(theme, ink, context, ports, zoom, height, None)
}
fn plot<'a>(
    theme: PidTheme,
    ink: &[Stroke],
    context: &[Stroke],
    ports: &[Point],
    zoom: f32,
    height: f32,
    evidence: Option<&ReviewDetail>,
) -> Element<'a, AppMessage> {
    let mut extent = ink.to_vec();
    if let Some(d) = evidence {
        extent.extend_from_slice(&d.leader_ink);
        extent.extend_from_slice(&d.faces);
        extent.extend(d.anchors.iter().map(|&p| (p, p)));
    }
    let Some((l, b, r, t)) = bounds(&extent) else {
        return caption(theme, "无可用轮廓");
    };
    let span = (r - l).max(t - b).max(0.001);
    let z = if evidence.is_some() || context.is_empty() {
        1.4
    } else {
        3.5
    } / f64::from(zoom);
    let width = span * z;
    let center = ((l + r) * 0.5, (b + t) * 0.5);
    let mut out = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='{} {} {} {}'>",
        -width / 2.,
        -width / 2.,
        width,
        width
    );
    let mut layers = vec![(context, C::LineProcess), (ink, C::Accent)];
    if let Some(d) = evidence {
        layers.extend([
            (d.faces.as_slice(), C::Danger),
            (d.leader_ink.as_slice(), C::Success),
        ]);
    }
    for (lines, color) in layers {
        let _ = write!(
            out,
            "<path stroke='{}' stroke-width='{}' fill='none' d='",
            hex(color.color(theme)),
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
    if let Some(d) = evidence {
        for (&(x, y), raw) in d.anchors.iter().zip(&d.row.raw) {
            let pos = (x - center.0).clamp(-width * 0.45, width * 0.45);
            let side = if pos > width * 0.18 {
                "end"
            } else if pos < -width * 0.18 {
                "start"
            } else {
                "middle"
            };
            let value = raw
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            let _ = write!(
                out,
                "<text x='{}' y='{}' text-anchor='{}' font-size='{}' fill='{}'>{}</text>",
                pos,
                center.1 - y,
                side,
                width / 13.,
                hex(C::TextPrimary.color(theme)),
                value
            );
        }
    }
    for &(x, y) in ports {
        let _ = write!(
            out,
            "<circle cx='{}' cy='{}' r='{}' fill='{}'/>",
            x - center.0,
            center.1 - y,
            width / 42.,
            hex(C::Success.color(theme))
        );
    }
    out.push_str("</svg>");
    svg(svg::Handle::from_memory(out.into_bytes()))
        .width(Fill)
        .height(height)
        .into()
}
fn source_detail<'a>(theme: PidTheme, s: &Source, zoom: f32) -> Element<'a, AppMessage> {
    let Some(d) = &s.review else {
        return drawing(theme, &s.ink, &s.context, &s.ports, zoom, 190.);
    };
    let raw = if d.row.raw.is_empty() {
        "未找到完整原文".into()
    } else {
        d.row.raw.join(" / ")
    };
    if s.is_text() {
        return column![
            caption(theme, format!("原文 · {raw}")),
            caption(theme, d.row.reason),
            caption(
                theme,
                format!(
                    "{} 行原文 · 同位 {} 条 · 引线 {} 条",
                    s.labels.len(),
                    d.row.overlapping_text.len(),
                    d.leaders.len()
                )
            ),
            plot(theme, &[], &[], &[], zoom, 122., Some(d))
        ]
        .spacing(6)
        .into();
    }
    let mut detail = column![
        caption(theme, format!("原文 · {raw} · {}", d.row.reason)),
        caption(
            theme,
            format!(
                "{} 个成员 · {} 条原文 · 同位 {} 条 · 引线 {}",
                s.members.len(),
                s.labels.len(),
                d.row.overlapping_text.len(),
                if d.leaders.is_empty() {
                    "未核实".to_owned()
                } else {
                    format!("{} 条", d.leaders.len())
                }
            )
        ),
    ]
    .spacing(5);
    {
        detail = detail.push(caption(
            theme,
            format!(
                "外侧短线 {} 根 · {} · 仅作视图依据",
                d.row.adjacent_faces.len(),
                if d.row.opposed_faces {
                    "两侧各一根"
                } else {
                    "未见唯一对侧附线"
                }
            ),
        ));
    }
    detail
        .push(plot(
            theme,
            &s.ink,
            &s.context,
            &s.ports,
            zoom,
            176.,
            Some(d),
        ))
        .into()
}

fn flag<'a>(theme: PidTheme, s: &str) -> Element<'a, AppMessage> {
    let (c, b) = match s {
        "冲突" | "已失效" => (C::Danger, C::DangerSoft),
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
    let mut head = row![
        title(theme, "图例映射"),
        caption(
            theme,
            format!(
                "{} 张图纸 · {} 处来源 · {} 条纯文字",
                st.versions.len(),
                st.rows.iter().filter(|s| !s.is_text()).count(),
                st.rows.iter().filter(|s| s.is_text()).count()
            )
        ),
        Space::new().width(Fill),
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
    let mut page = column![head]
        .spacing(10)
        .padding(14)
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
        .map(|s| st.book.review_status(s, lib, &st.ts))
        .collect();
    let mut groups: BTreeMap<_, Vec<usize>> = BTreeMap::new();
    for (i, s) in st.rows.iter().enumerate() {
        if !matches_filter(s, statuses[i], &st.filter, &st.find_source) {
            continue;
        }
        let d = st.book.get(s);
        let extra = d.filter(|d| d.exception).map(|_| i);
        groups
            .entry((s.group(), statuses[i], extra, s.review_state()))
            .or_default()
            .push(i);
    }
    let mut filters = row![].spacing(4);
    for f in [
        "",
        "待确认",
        "冲突",
        "待补库",
        "待复核",
        "已失效",
        "已确认",
        "已忽略",
        "阀门",
        "配对建议",
        "型式待核",
        "缺号",
        "孤号",
        "争用或缺证",
        "型式冲突",
        "断口推断",
        "纯文字",
        "已排除",
        "非位号建议",
    ] {
        let n = st
            .rows
            .iter()
            .zip(&statuses)
            .filter(|(s, status)| matches_filter(s, status, f, &st.find_source))
            .count();
        if n == 0 && !f.is_empty() && st.filter != f {
            continue;
        }
        let label = format!("{} {n}", if f.is_empty() { "全部" } else { f });
        let color = if st.filter == f {
            C::Accent
        } else {
            C::TextSecondary
        };
        filters = filters.push(
            button(text(label).size(12).color(color.color(theme)))
                .padding(5)
                .style(bare_button)
                .on_press(send(Message::Filter(f.into()))),
        );
    }
    let mut list = column![].spacing(6);
    for ((_, status, _, state_name), ids) in &groups {
        let i = ids[0];
        let s = &st.rows[i];
        let active = ids.contains(&st.pos);
        let n = ids
            .iter()
            .map(|&j| &st.rows[j].path)
            .collect::<BTreeSet<_>>()
            .len();
        let state_name = if matches!(*status, "已确认" | "已排除" | "已忽略" | "已失效")
        {
            s.drawing_style()
        } else {
            *state_name
        };
        let inner = row![
            container(if s.is_text() {
                caption(theme, "原文")
            } else {
                drawing(theme, &s.ink, &[], &[], 1., 36.)
            })
            .width(46),
            column![
                caption(
                    theme,
                    if s.is_review_valve() {
                        format!("{} · {} · {}", s.valve_label(), s.drawing_style(), s.name)
                    } else {
                        s.name.clone()
                    }
                ),
                caption(theme, format!("{state_name} · {n} 图 · {} 处", ids.len()))
            ]
            .width(Fill),
            flag(theme, status)
        ]
        .align_y(alignment::Vertical::Center)
        .spacing(6);
        list = list.push(
            button(container(inner).padding(9).style(move |_| {
                card_style(
                    theme,
                    if active { C::AccentSoft } else { C::BgPanel },
                    if active { C::Accent } else { C::Border },
                )
            }))
            .padding(0)
            .width(Fill)
            .style(bare_button)
            .on_press(send(Message::Select(i))),
        );
    }
    let left = container(
        column![
            title(theme, format!("源符号 · {} 组", groups.len())),
            text_input("图幅、阀型、画法、位号或图层", &st.find_source)
                .on_input(|v| send(Message::FindSource(v)))
                .style(move |g, s| input_style(theme, g, s))
                .padding(7),
            filters.wrap(),
            scrollable(list).height(Fill)
        ]
        .spacing(8),
    )
    .padding(10)
    .width(Length::FillPortion(27))
    .height(Fill)
    .style(move |_| panel_style(theme));
    let Some(s) = st.selected() else {
        return page
            .push(row![
                left,
                container(caption(theme, "当前筛选下没有图例")).center(Fill)
            ])
            .into();
    };
    let fallback = [st.pos];
    let ids = groups
        .values()
        .find(|v| v.contains(&st.pos))
        .map(Vec::as_slice)
        .unwrap_or(&fallback);
    let j = ids.iter().position(|&i| i == st.pos).unwrap_or_default();
    let mut middle = column![
        row![
            title(theme, "原图与元件对照"),
            Space::new().width(Fill),
            ctrl(theme, "定位原图", Message::Locate, false, None)
        ]
        .align_y(alignment::Vertical::Center),
        row![
            ctrl(
                theme,
                "上一处",
                Message::Select(ids[(j + ids.len() - 1) % ids.len()]),
                false,
                None
            ),
            caption(theme, format!("{} / {}", j + 1, ids.len())),
            ctrl(
                theme,
                "下一处",
                Message::Select(ids[(j + 1) % ids.len()]),
                false,
                None
            ),
            Space::new().width(Fill),
            ctrl(theme, "−", Message::Zoom(0.8), false, None),
            ctrl(theme, "＋", Message::Zoom(1.25), false, None)
        ]
        .spacing(5)
        .align_y(alignment::Vertical::Center),
        caption(
            theme,
            format!(
                "{} · {} · 图层 {}",
                s.path.file_name().unwrap_or_default().to_string_lossy(),
                if s.is_text() { "原文" } else { &s.tag },
                s.layer
            )
        ),
        source_detail(theme, s, st.zoom),
        caption(
            theme,
            format!(
                "位置 {:.2}, {:.2} · {}{} · {} 个来源连接点",
                s.at.0,
                s.at.1,
                s.review
                    .as_ref()
                    .map(|d| d
                        .row
                        .axis_deg
                        .map_or_else(|| "轴向待核".into(), |a| format!("轴向 {a}°")))
                    .unwrap_or_else(|| format!("{}°", s.angle)),
                if s.mirrored { " · 镜像" } else { "" },
                s.ports.len()
            )
        ),
        caption(
            theme,
            format!(
                "关联管线 {} · 识别置信度 {:.0}%",
                if s.lines.is_empty() {
                    "尚未确定".into()
                } else {
                    s.lines.join("、")
                },
                s.confidence * 100.
            )
        )
    ]
    .spacing(10);
    if s.needs_view_review() {
        middle = middle.push(caption(
            theme,
            "请对照两种视图，逐例填写选型依据。短线和方向无法单独证明连接型式。",
        ));
    }
    if let Some(reason) = st.book.stale_reason(s) {
        middle = middle.push(flag(theme, reason));
        if let Some(prior) = st.book.proofs.get(&s.review_origin()) {
            middle = middle.push(caption(
                theme,
                format!(
                    "原成员 {} 个 → 当前 {} 个 · 旧决定未沿用",
                    prior.members.len(),
                    s.members.len()
                ),
            ));
        }
    }
    if ids.len() > 1 {
        let mut instances = column![].spacing(3);
        for &index in ids {
            let item = &st.rows[index];
            let line = format!(
                "{} · {} · ({:.1}, {:.1})",
                item.path.file_name().unwrap_or_default().to_string_lossy(),
                item.tag,
                item.at.0,
                item.at.1
            );
            instances = instances.push(
                button(caption(theme, line))
                    .style(bare_button)
                    .on_press(send(Message::Select(index))),
            );
        }
        middle = middle.push(scrollable(instances).height(86));
    }
    if let Some(d) = &s.review {
        let mut peers = column![].spacing(3);
        for &h in &d.row.alternatives {
            let candidate = st.rows.iter().enumerate().find(|(idx, other)| {
                *idx != st.pos
                    && other.path == s.path
                    && other.hash == s.hash
                    && if s.is_text() {
                        !other.is_text() && other.handle == h
                    } else {
                        other.labels.contains(&h)
                    }
            });
            let raw = d
                .alternatives
                .iter()
                .find(|(a, _)| *a == h)
                .map(|(_, v)| v.as_str())
                .unwrap_or("");
            if let Some((idx, other)) = candidate {
                peers = peers.push(
                    button(caption(
                        theme,
                        format!(
                            "查看备选 · {raw} {} ({:.1}, {:.1})",
                            other.tag, other.at.0, other.at.1
                        ),
                    ))
                    .style(bare_button)
                    .on_press(send(Message::Select(idx))),
                );
            } else {
                peers = peers.push(caption(theme, format!("备选原文 · {raw} · 归属待核")));
            }
        }
        middle = middle.push(peers);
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
            middle = middle.push(
                row![
                    column![
                        caption(theme, "源符号"),
                        drawing(theme, &s.ink, &[], &s.ports, 1., 90.)
                    ]
                    .width(Fill),
                    column![
                        caption(theme, t.title.clone()),
                        drawing(theme, &symbol_strokes(def), &[], &ports, 1., 90.)
                    ]
                    .width(Fill)
                ]
                .spacing(8),
            );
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
    let middle = container(scrollable(middle))
        .padding(14)
        .width(Length::FillPortion(43))
        .height(Fill)
        .style(move |_| panel_style(theme));
    let mut right = column![
        title(theme, "平台元件"),
        caption(
            theme,
            format!("{} · 选择元件与适用类型", lib.current_standard())
        ),
        text_input("搜索名称、别名、规格或类型", &st.query)
            .on_input(|s| send(Message::Query(s)))
            .style(move |g, s| input_style(theme, g, s))
            .padding(8)
    ]
    .spacing(9);
    if let Some(msg) = &st.library_error {
        right = right.push(caption(theme, msg.clone()));
    }
    if let Some(d) = &s.review {
        if !s.is_text() {
            right = right.push(title(theme, "选型证据")).push(caption(
                theme,
                format!(
                    "{} · {} · {}",
                    if statuses[st.pos] == "已确认" {
                        "已核对"
                    } else {
                        s.review_state()
                    },
                    d.row
                        .variant
                        .as_deref()
                        .and_then(|v| v.rsplit_once('#'))
                        .map(|(_, n)| format!("发布变体 {n}"))
                        .unwrap_or_else(|| "变体待核".to_owned()),
                    s.valve_hold.as_deref().unwrap_or(d.row.reason)
                ),
            ));
            for v in &d.row.views {
                let selected = d
                    .row
                    .symbol
                    .as_deref()
                    .is_some_and(|p| p.replace('\\', "/") == v.path);
                let entry = lib
                    .catalogue()
                    .and_then(|c| c.entries.values().find(|e| e.path == v.path));
                let availability = if !v.variant_supported {
                    "变体不支持"
                } else if entry.is_none() {
                    "未找到项目条目"
                } else if !entry.is_some_and(|e| compatible_view(s, e)) {
                    "用途或点位待核"
                } else {
                    "须核对后确认"
                };
                right = right.push(caption(
                    theme,
                    format!(
                        "{} · {} · {}",
                        if selected { "原选" } else { "备选" },
                        match v.connection_type {
                            10001 => "1 型焊接",
                            10000 => "2 型法兰",
                            _ => "连接型式待核",
                        },
                        availability
                    ),
                ));
            }
        }
    }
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
            36.,
            C::TextPrimary.color(theme),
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
        .spacing(2);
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
        .push(scrollable(choices).height(202))
        .push(
            text_input("意向元件", &st.intent)
                .on_input(|v| send(Message::Intent(v)))
                .style(move |g, s| input_style(theme, g, s))
                .padding(7),
        )
        .push(
            text_input("选型依据、缺件或忽略原因", &st.reason)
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
                ctrl(
                    theme,
                    "忽略",
                    Message::Ignore,
                    false,
                    lock.or(s.valve_hold.as_deref())
                ),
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
    if s.is_text() {
        let excluded = matches!(statuses[st.pos], "已排除" | "已失效");
        right = column![
            title(theme, "原文核对"),
            caption(theme, "原字和阀体保留。恢复后仍须核对归属，不自动配号。"),
            text_input("排除理由", &st.reason)
                .on_input(|v| send(Message::Reason(v)))
                .style(move |g, s| input_style(theme, g, s))
                .padding(8),
            ctrl(
                theme,
                if excluded {
                    "恢复核对"
                } else {
                    "排除为非位号"
                },
                if excluded {
                    Message::RestoreText
                } else {
                    Message::ExcludeText
                },
                false,
                lock.or((!excluded && st.reason.trim().is_empty())
                    .then_some("请先填写本条原文的排除理由"))
            ),
            ctrl(theme, "重读草稿", Message::Reload, false, None),
            ctrl(theme, "恢复旧版", Message::Revert, false, lock)
        ]
        .spacing(10);
    }
    let right = container(scrollable(right))
        .padding(12)
        .width(Length::FillPortion(30))
        .height(Fill)
        .style(move |_| panel_style(theme));
    page = page.push(
        row![left, middle, right]
            .spacing(10)
            .width(Fill)
            .height(Fill),
    );
    if let Some((_, p)) = &st.pending {
        let target = match p.decision.as_ref().map(|d| &d.choice) {
            Some(Choice::Bound(t)) => format!("{} · {}", t.title, label(&t.kind)),
            Some(Choice::Missing { intent, .. }) => format!("待补库 · {intent}"),
            Some(Choice::Ignore(_)) if s.is_text() => "排除原文，保留图形".into(),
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
                    if s.is_text() { &s.name } else { &s.tag },
                    s.at.0,
                    s.at.1,
                    old,
                    target,
                    s.lines.len()
                ),
            ));
        }
        for &(i, reason) in &p.skipped {
            let item = &st.rows[i];
            details = details.push(caption(
                theme,
                format!(
                    "已保护 · {} · {} · ({:.1}, {:.1}) · {reason}",
                    item.path.file_name().unwrap_or_default().to_string_lossy(),
                    item.tag,
                    item.at.0,
                    item.at.1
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
                    scrollable(details).height(82)
                ]
                .width(Fill),
                ctrl(theme, "取消", Message::Cancel, false, None),
                ctrl(theme, "确认应用", Message::Commit, true, lock)
            ]
            .spacing(10)
            .align_y(alignment::Vertical::Center),
        );
    } else if s.is_text() {
        page = page.push(
            row![
                flag(theme, statuses[st.pos]),
                caption(theme, "仅此原文 · 不变更元件及位号")
            ]
            .spacing(8),
        );
    } else {
        let single_only = (s.needs_view_review() || st.book.stale_reason(s).is_some())
            .then_some("该项须逐例核对，请选仅此实例");
        let mut bar = row![flag(theme, statuses[st.pos]), Space::new().width(Fill)]
            .spacing(8)
            .align_y(alignment::Vertical::Center);
        for scope in [Scope::One, Scope::Sheet, Scope::Batch] {
            let label = if scope == st.selected_scope() {
                format!("● {}", scope.title())
            } else {
                scope.title().into()
            };
            bar = bar.push(ctrl(
                theme,
                label,
                Message::Range(scope),
                false,
                if scope == Scope::One {
                    None
                } else {
                    single_only
                },
            ));
        }
        page = page.push(
            bar.push(ctrl(
                theme,
                "预览影响",
                Message::Preview,
                true,
                lock.or(s.valve_hold.as_deref())
                    .or(st.pick.is_none().then_some("请选择元件及适用类型"))
                    .or((s.needs_view_review() && st.reason.trim().is_empty())
                        .then_some("请先填写该实例的选型依据"))
                    .or((s.needs_view_review()
                        && st
                            .pick
                            .and_then(|i| st.ts.get(i))
                            .and_then(|t| lib.reference(&t.block))
                            .is_none_or(|e| !compatible_view(s, e)))
                    .then_some("请先核准并选择本项目的阀门条目")),
            )),
        );
    }
    page.into()
}
