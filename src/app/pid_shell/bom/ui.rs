use super::*;
use iced::widget::column;

pub(crate) fn view(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let st = &app.pid_shell.bom;
    let current_cat = CATALOG
        .iter()
        .find(|c| c.code == st.selected_code)
        .unwrap_or(&CATALOG[10]);

    let evaluated = preview(app);
    let failure = evaluated
        .as_ref()
        .err()
        .cloned()
        .or_else(|| evaluated.as_ref().ok().and_then(|r| r.gate.clone()));
    let active_scope = app.pid_shell.project_index.scope;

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
                    Some(include_bytes!(
                        "../../../../assets/icons/ui/arrow_long_right.svg"
                    )),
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

    let mut right_col = column![container(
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
                if current_cat.is_safety {
                    "安全底稿"
                } else {
                    "工程清册"
                },
                ColorToken::Accent,
                ColorToken::AccentSoft,
                false,
            ),
        ]
        .align_y(alignment::Vertical::Center),
    )
    .width(Fill)
    .padding([14, 18])
    .style(move |_| card_style(theme, ColorToken::BgPanel, ColorToken::Border)),]
    .spacing(12)
    .padding(24)
    .width(Fill);

    if let Some(reason) = &st.locate_error {
        right_col = right_col.push(status_card(theme, reason.clone(), true));
    }
    if st.result_scope == Some(active_scope) {
        if let Some(msg) = st.package_summary.as_ref() {
            right_col = right_col.push(status_card(theme, format!("上次导出：{msg}"), false));
        }
        if let Some(msg) = st.package_error.as_ref() {
            right_col = right_col.push(status_card(theme, msg.clone(), true));
        }
    }
    match &evaluated {
        Err(err) => right_col = right_col.push(status_card(theme, err.clone(), true)),
        Ok(tables) => {
            right_col = right_col.push(
                text(format!("{} · {} 张图", tables.scope, tables.drawings))
                    .size(12)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(ColorToken::TextSecondary.color(theme)),
            );
            for note in tables.notes.iter().chain(&tables.measurement) {
                right_col = right_col.push(
                    text(note.clone())
                        .size(12)
                        .color(ColorToken::TextPrimary.color(theme)),
                );
            }
            if let Some(book) = tables
                .books
                .iter()
                .find(|b| b.item.code == current_cat.code)
            {
                let page = st
                    .page
                    .filter(|(scope, _)| *scope == active_scope)
                    .map_or(0, |(_, n)| n);
                right_col = right_col.push(table_card(theme, book, page, Arc::downgrade(tables)));
            }
        }
    }
    let root = st.output_root.clone().unwrap_or_else(default_root);
    let label = if st.output_root.is_some() {
        "交付目录"
    } else {
        "交付目录（默认临时目录）"
    };
    let can_ship = failure.is_none() && !cfg!(target_arch = "wasm32");
    let gate_text = match &evaluated {
        Ok(tables) if can_ship => format!("预检{}，导出前将重新校验所选范围。", tables.status),
        _ => failure
            .clone()
            .unwrap_or_else(|| "本地目录导出仅在桌面版可用。".into()),
    };
    let hint = if cfg!(target_arch = "wasm32") {
        "本地目录导出仅在桌面版可用。"
    } else if failure.is_some() {
        "请先处理提示的阻断原因：未识别的图纸需完成识别核对，校审错误需整改后再导出。"
    } else {
        "重新校验所选范围，导出到新的交付子目录；不会覆盖上次结果。"
    };
    let footer = container(
        column![
            row![
                text(format!("{label}：{}", root.display()))
                    .width(Fill)
                    .size(12)
                    .font(ui_font(theme, font::Weight::Normal))
                    .color(ColorToken::TextSecondary.color(theme)),
                pid_tooltip(
                    theme,
                    action_button(
                        theme,
                        "选择目录…",
                        None,
                        ButtonTone::Subtle,
                        (!cfg!(target_arch = "wasm32")).then(|| send(Message::PickOutputRoot))
                    ),
                    "选择清册的交付父目录；取消会保留原选择。",
                    Position::Top
                ),
            ]
            .spacing(8)
            .align_y(alignment::Vertical::Center),
            row![
                text(gate_text)
                    .size(12)
                    .width(Fill)
                    .font(ui_font(theme, font::Weight::Medium))
                    .color(
                        if can_ship {
                            ColorToken::Success
                        } else {
                            ColorToken::Danger
                        }
                        .color(theme)
                    ),
                pid_tooltip(
                    theme,
                    action_button(
                        theme,
                        "导出当前分册",
                        None,
                        ButtonTone::Secondary,
                        can_ship.then(|| send(Message::ExportSelectedVolume))
                    ),
                    hint,
                    Position::Top
                ),
                pid_tooltip(
                    theme,
                    action_button(
                        theme,
                        "打包移交",
                        Some(include_bytes!(
                            "../../../../assets/icons/ui/file_export.svg"
                        )),
                        ButtonTone::Primary,
                        can_ship.then(|| send(Message::DeliverPackage))
                    ),
                    hint,
                    Position::Top
                ),
            ]
            .spacing(10)
            .align_y(alignment::Vertical::Center),
        ]
        .spacing(6),
    )
    .width(Fill)
    .padding([8, 24])
    .style(move |_| panel_style(theme));

    PosReport::owned(
        "PID_EDIT:deliverables".to_owned(),
        column![
            header,
            project_index::scope_bar(app),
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

fn status_card<'a>(
    theme: crate::ui::style::pid_tokens::PidTheme,
    msg: String,
    error: bool,
) -> Element<'a, AppMessage> {
    let (soft, ink) = if error {
        (ColorToken::DangerSoft, ColorToken::Danger)
    } else {
        (ColorToken::SuccessSoft, ColorToken::Success)
    };
    container(
        text(msg)
            .size(12)
            .font(ui_font(theme, font::Weight::Medium))
            .color(ink.color(theme)),
    )
    .padding([10, 14])
    .width(Fill)
    .style(move |_| card_style(theme, soft, ink))
    .into()
}

fn table_card<'a>(
    theme: crate::ui::style::pid_tokens::PidTheme,
    book: &Volume,
    requested: usize,
    source: std::sync::Weak<Registers>,
) -> Element<'a, AppMessage> {
    if book.rows.is_empty() {
        return empty_table_card(
            theme,
            "当前范围暂无符合此分册条件的记录；导出时仍保留分册及标准列标题。",
        );
    }
    const PAGE_SIZE: usize = 50;
    let last_page = (book.rows.len() - 1) / PAGE_SIZE;
    let page = requested.min(last_page);
    let start = page * PAGE_SIZE;
    let end = (start + PAGE_SIZE).min(book.rows.len());
    let mut table = column![].spacing(1);
    for (n, cells) in std::iter::once(&book.header)
        .chain(&book.rows[start..end])
        .enumerate()
    {
        let head = n == 0;
        let mut line = row![].spacing(8);
        if matches!(book.item.code, "01" | "02" | "03" | "04" | "10") {
            let mut actions = column![].spacing(3).width(Length::Fixed(140.0));
            if head {
                actions = actions.push(text("定位图纸").size(12));
            } else if let Some(link) = book
                .links
                .get(start + n - 1)
                .filter(|link| link.supported())
            {
                for drawing in &link.drawings {
                    actions = actions.push(action_button(
                        theme,
                        drawing.clone(),
                        None,
                        ButtonTone::Secondary,
                        Some(send(Message::Locate(locate::Request::new(
                            source.clone(),
                            book.item.code,
                            start + n - 1,
                            drawing,
                        )))),
                    ));
                }
            }
            line = line.push(actions);
        }
        for (i, value) in cells.iter().enumerate() {
            let width = if book.item.code == "00" && i == 3 || book.item.code == "S4" && i == 4 {
                260.0
            } else if i == 0 {
                92.0
            } else {
                120.0
            };
            line = line.push(
                text(if value.is_empty() {
                    "—".to_owned()
                } else {
                    value.clone()
                })
                .size(12)
                .width(Length::Fixed(width))
                .font(ui_font(
                    theme,
                    if head {
                        font::Weight::Semibold
                    } else {
                        font::Weight::Normal
                    },
                ))
                .color(
                    if head {
                        ColorToken::TextPrimary
                    } else {
                        ColorToken::TextSecondary
                    }
                    .color(theme),
                ),
            );
        }
        table = table.push(container(line).padding([7, 10]).style(move |_| {
            card_style(
                theme,
                if head {
                    ColorToken::BgRaised
                } else {
                    ColorToken::BgPanel
                },
                ColorToken::Border,
            )
        }));
    }
    let mut nav = row![text(format!(
        "第 {}–{} 条 / 共 {} 条 · 可向右滚动",
        start + 1,
        end,
        book.rows.len()
    ))
    .size(11)
    .font(ui_font(theme, font::Weight::Normal))
    .color(ColorToken::TextMuted.color(theme))
    .width(Fill)]
    .spacing(6)
    .align_y(alignment::Vertical::Center);
    if last_page > 0 {
        nav = nav.push(pid_tooltip(
            theme,
            action_button(
                theme,
                "上一页",
                None,
                ButtonTone::Subtle,
                (page > 0).then(|| send(Message::Page(page - 1))),
            ),
            if page > 0 {
                "查看前 50 条记录"
            } else {
                "已在第一页"
            },
            Position::Top,
        ));
        nav = nav.push(pid_tooltip(
            theme,
            action_button(
                theme,
                "下一页",
                None,
                ButtonTone::Subtle,
                (page < last_page).then(|| send(Message::Page(page + 1))),
            ),
            if page < last_page {
                "查看后续记录"
            } else {
                "已在最后一页"
            },
            Position::Top,
        ));
    }
    column![
        nav,
        scrollable(table)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::default()
            ))
            .width(Fill),
    ]
    .spacing(5)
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
                .color(
                    if active {
                        ColorToken::Accent
                    } else {
                        ColorToken::TextPrimary
                    }
                    .color(theme),
                ),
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
