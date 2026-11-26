//! P&ID legend list — docked panel.
//!
//! `PIDLEGEND ON` (and `REPORT` / `LIST`) stash the sheet's [`Recognition`] on
//! its tab; this panel lists it: every recognised symbol grouped by class, and
//! every pipe line number with its runs. Clicking a symbol row selects the
//! symbol's group — its entities and its tag lettering, what the SVG export
//! writes as `<g tagName>` — frames it in red and zooms to it (PIDTAG);
//! clicking a pipe row selects the line and zooms to its whole extent — the
//! panel is the index, the drawing stays the document.
//!
//! Within a class the tagged symbols come first, in tag order, then the
//! untagged ones top to bottom, left to right; the filter row under the title
//! narrows the list to the tagged symbols or to the untagged ones
//! ([`PidLegendFilter`]).
//!
//! The panel follows the active tab. A tab that has not run PIDLEGEND yet
//! shows a hint instead of a list. A list whose drawing has moved on since it
//! was read (`stale`) is marked out of date and greyed: its rows may point at
//! entities that moved or went. Clicking a pipe row reads the sheet again
//! before it selects; `PIDLEGEND LIST` refreshes the list itself.

use crate::app::Message;
use crate::io::pid_legend::{Recognition, Recognized};
use crate::t;
use crate::ui::dock::{DockMsg, PanelId};
use iced::widget::{button, column, container, mouse_area, row, scrollable, text, tooltip};
use iced::{Background, Element, Fill, Length, Theme};
use std::collections::BTreeMap;

/// Which symbols the legend list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PidLegendFilter {
    #[default]
    All,
    /// Symbols carrying a tag.
    Tagged,
    /// Symbols carrying none -- those of a class that takes a tag and did not
    /// get one, and those of a class that never takes one (a flow arrow, a
    /// hydrant) alike: every symbol is in one group or the other. The class
    /// header's `位号 m/n` tells the two kinds apart.
    Untagged,
}

impl PidLegendFilter {
    /// Whether `s` is in the group.
    fn admits(self, s: &Recognized) -> bool {
        match self {
            PidLegendFilter::All => true,
            PidLegendFilter::Tagged => s.tag.is_some(),
            PidLegendFilter::Untagged => s.tag.is_none(),
        }
    }
}

/// The rows of one class the list shows for `filter`: the tagged symbols
/// first, in tag order, then the untagged ones as the sheet reads -- top to
/// bottom, left to right. The recognition's own order is the order symbols
/// were found in, which for the exploded family varies from run to run.
fn rows<'a>(symbols: &[&'a Recognized], filter: PidLegendFilter) -> Vec<&'a Recognized> {
    let mut out: Vec<&Recognized> = symbols
        .iter()
        .copied()
        .filter(|s| filter.admits(s))
        .collect();
    out.sort_by(|a, b| match (&a.tag, &b.tag) {
        (Some(x), Some(y)) => x.cmp(y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => b.at.1.total_cmp(&a.at.1).then(a.at.0.total_cmp(&b.at.0)),
    });
    out
}

/// World-space rectangle a row's click should zoom to: the box padded so the
/// target sits well inside the view instead of touching its edges.
///
/// `bbox` is `(min_x, min_y, max_x, max_y)` in drawing units; `units_per_mm`
/// converts the paper-mm floor. Padding is the larger of 120 % of the box's
/// bigger side and 4 paper-mm, each side, so a tiny valve still gets a
/// readable neighbourhood and a long pipe run keeps a proportional margin.
pub fn jump_rect(bbox: (f64, f64, f64, f64), units_per_mm: f64) -> ((f64, f64), (f64, f64)) {
    let (min_x, min_y, max_x, max_y) = bbox;
    let side = (max_x - min_x).max(max_y - min_y);
    let pad = (side * 1.2).max(4.0 * units_per_mm.max(f64::EPSILON));
    ((min_x - pad, min_y - pad), (max_x + pad, max_y + pad))
}

/// Union of `rects`, or `None` when the iterator is empty.
fn union(rects: impl Iterator<Item = (f64, f64, f64, f64)>) -> Option<(f64, f64, f64, f64)> {
    rects.fold(None, |acc, r| match acc {
        None => Some(r),
        Some(a) => Some((a.0.min(r.0), a.1.min(r.1), a.2.max(r.2), a.3.max(r.3))),
    })
}

fn swatch(color: [u8; 3]) -> Element<'static, Message> {
    container(iced::widget::Space::new())
        .width(Length::Fixed(10.0))
        .height(Length::Fixed(10.0))
        .style(move |_: &Theme| container::Style {
            background: Some(Background::Color(iced::Color::from_rgb8(
                color[0], color[1], color[2],
            ))),
            border: iced::Border {
                color: iced::Color::from_rgb8(60, 60, 60),
                width: 1.0,
                radius: 2.0.into(),
            },
            ..Default::default()
        })
        .into()
}

fn muted(theme: &Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(theme.palette().background.base.text.scale_alpha(0.6)),
    }
}

/// Row text, greyed when `dim` -- an untagged symbol, or every row once the
/// drawing has moved on since the list was read.
fn row_text<'a>(s: impl Into<String>, size: f32, dim: bool) -> iced::widget::Text<'a> {
    let t = text(s.into()).size(size);
    if dim {
        t.style(muted)
    } else {
        t
    }
}

/// The compact marker and tooltip for a symbol supplied by a hand-made DXF
/// GROUP. The marker follows the UI language (`M` / `手`); the tooltip says
/// which group and whether its tag follows lettering or was set by hand.
fn manual_group_badge_text(symbol: &Recognized) -> Option<(String, String)> {
    let group = symbol.group.as_ref()?;
    let manual = t!("Manual");
    let badge = manual.chars().next().unwrap_or('M').to_string();
    let source = match group.tag_source {
        crate::io::pid_legend::TagSource::Auto => t!("Automatic"),
        crate::io::pid_legend::TagSource::Manual => t!("Manual"),
    };
    let tooltip = format!(
        "{} {} · {} {}",
        t!("Manual group"),
        group.name,
        t!("Tag source"),
        source
    );
    Some((badge, tooltip))
}

fn manual_group_badge(symbol: &Recognized, dim: bool) -> Option<Element<'static, Message>> {
    let (badge, tooltip_text) = manual_group_badge_text(symbol)?;
    let chip = container(row_text(badge, 9.0, dim))
        .padding([0, 4])
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.weak.color)),
            border: iced::Border {
                color: theme.palette().background.strong.color,
                width: 1.0,
                radius: 3.0.into(),
            },
            ..Default::default()
        });
    Some(
        tooltip(chip, text(tooltip_text).size(10), tooltip::Position::Left)
            .gap(4)
            .into(),
    )
}

/// One clickable row. `indent` mimics a tree without one.
fn click_row<'a>(
    label: Element<'a, Message>,
    indent: f32,
    message: Message,
) -> Element<'a, Message> {
    mouse_area(container(label).width(Fill).padding(iced::Padding {
        top: 2.0,
        right: 6.0,
        bottom: 2.0,
        left: indent,
    }))
    .interaction(iced::mouse::Interaction::Pointer)
    .on_press(message)
    .into()
}

/// A row whose click zooms the camera to `target`.
fn jump_row<'a>(
    label: Element<'a, Message>,
    target: ((f64, f64), (f64, f64)),
) -> Element<'a, Message> {
    click_row(
        label,
        18.0,
        Message::PidLegendJump {
            min: target.0,
            max: target.1,
        },
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct ExceptionCounts {
    unknown_blocks: usize,
    unknown_shapes: usize,
    orphan_tags: usize,
    range_annotations: usize,
    duplicate_tags: usize,
}

impl ExceptionCounts {
    fn of(recognition: &Recognition) -> Self {
        Self {
            unknown_blocks: recognition.unknown_blocks.values().sum(),
            unknown_shapes: recognition
                .unknown_shapes
                .iter()
                .map(|shape| shape.count)
                .sum(),
            orphan_tags: recognition.orphan_tags.values().map(Vec::len).sum(),
            range_annotations: recognition.range_annotations.values().map(Vec::len).sum(),
            duplicate_tags: recognition.duplicate_tags.values().map(Vec::len).sum(),
        }
    }

    fn total(self) -> usize {
        self.unknown_blocks
            + self.unknown_shapes
            + self.orphan_tags
            + self.range_annotations
            + self.duplicate_tags
    }
}

fn exception_location<'a>(
    locations: &'a BTreeMap<String, Vec<crate::io::pid_legend::ExceptionLocation>>,
    group: &str,
    value: Option<&str>,
) -> Option<&'a crate::io::pid_legend::ExceptionLocation> {
    let locations = locations.get(group)?;
    value
        .and_then(|value| locations.iter().find(|location| location.value == value))
        .or_else(|| locations.first())
}

fn exception_row(
    name: String,
    detail: Option<String>,
    location: Option<&crate::io::pid_legend::ExceptionLocation>,
    units_per_mm: f64,
    dim: bool,
) -> Element<'static, Message> {
    let mut label = row![
        row_text(name, 10.0, dim),
        iced::widget::Space::new().width(Fill),
    ]
    .spacing(5)
    .align_y(iced::Center);
    if let Some(detail) = detail {
        label = label.push(text(detail).size(9).style(muted));
    }
    let label: Element<'static, Message> = label.into();
    let Some(location) = location else {
        return container(label)
            .padding(iced::Padding {
                top: 2.0,
                right: 6.0,
                bottom: 2.0,
                left: 28.0,
            })
            .width(Fill)
            .into();
    };
    let target = jump_rect(location.bbox, units_per_mm);
    click_row(
        label,
        28.0,
        Message::PidLegendPickException {
            handles: location
                .handles
                .iter()
                .filter(|handle| !handle.is_null())
                .map(|handle| handle.value())
                .collect(),
            min: target.0,
            max: target.1,
        },
    )
}

fn exception_category(title: String, count: usize, dim: bool) -> Element<'static, Message> {
    container(
        row![
            row_text(title, 11.0, dim),
            iced::widget::Space::new().width(Fill),
            text(count.to_string()).size(10).style(muted),
        ]
        .align_y(iced::Center),
    )
    .padding(iced::Padding {
        top: 4.0,
        right: 6.0,
        bottom: 2.0,
        left: 16.0,
    })
    .width(Fill)
    .into()
}

/// Build the docked panel element from the active tab's recognition. `stale`
/// says the drawing has changed since the recognition was read; `filter` is
/// the group of symbols the list is narrowed to.
pub fn view(
    recognition: Option<&Recognition>,
    stale: bool,
    filter: PidLegendFilter,
    exceptions_open: bool,
    width: f32,
    auto_collapse: bool,
) -> Element<'_, Message> {
    // ── Dock chrome (title, pin, close) — matches the block palette ───────
    let pin_icon = if auto_collapse {
        crate::ui::icons::themed_primary_weak_text(crate::ui::icons::PIN, 12.0)
    } else {
        crate::ui::icons::themed_secondary(crate::ui::icons::PIN, 12.0)
    };
    let pin = button(pin_icon)
        .on_press(Message::Dock(DockMsg::AutoCollapseToggle(
            PanelId::PidLegend,
        )))
        .style(move |theme: &Theme, status| {
            let mut style = button::subtle(theme, status);
            if auto_collapse {
                let palette = theme.palette();
                style.background = Some(Background::Color(palette.primary.weak.color));
                style.text_color = palette.primary.weak.text;
                style.border.color = palette.primary.base.color;
                style.border.width = 1.0;
            }
            style
        })
        .padding([3, 5]);
    let pin = tooltip(pin, text("Auto").size(10), tooltip::Position::Bottom).gap(4);

    let close = button(crate::ui::icons::themed_secondary(
        crate::ui::icons::CLOSE,
        12.0,
    ))
    .on_press(Message::Dock(DockMsg::Close(PanelId::PidLegend)))
    .style(button::subtle)
    .padding([3, 5]);
    let close = tooltip(close, text("Close").size(10), tooltip::Position::Bottom).gap(4);

    let mut title = row![text("P&ID 图例").size(12)]
        .spacing(6)
        .align_y(iced::Center);
    if stale && recognition.is_some() {
        title = title.push(text("已过期").size(10).style(muted));
    }
    let title_bar = mouse_area(
        container(
            row![title, iced::widget::Space::new().width(Fill), pin, close,]
                .spacing(3)
                .align_y(iced::Center),
        )
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.weak.color)),
            ..Default::default()
        })
        .width(Fill)
        .padding([3, 6]),
    )
    .on_press(Message::Dock(DockMsg::DockGrab(PanelId::PidLegend)))
    .interaction(iced::mouse::Interaction::Grab);

    let Some(rec) = recognition else {
        let hint = container(
            text("先运行 PIDLEGEND ON（或 REPORT / LIST）")
                .size(12)
                .style(muted),
        )
        .center_x(Fill)
        .center_y(Fill)
        .width(Fill)
        .height(Fill);
        return container(column![title_bar, hint].spacing(6).padding(6))
            .width(Length::Fixed(width))
            .height(Fill)
            .style(panel_bg)
            .into();
    };

    let mut col = column![].spacing(2);

    // Once the drawing has moved on, every row is greyed: it may point at an
    // entity that moved or went.
    if stale {
        col = col.push(
            container(
                text("图已改动，列表可能不准 — PIDLEGEND LIST 重新读取")
                    .size(11)
                    .style(muted),
            )
            .padding([4, 6]),
        );
    }

    // ── Symbols by class ──────────────────────────────────────────────────
    let groups = rec.by_class();
    let tagged: usize = rec.symbols.iter().filter(|s| s.tag.is_some()).count();
    let untagged: usize = rec
        .symbols
        .iter()
        .filter(|s| PidLegendFilter::Untagged.admits(s))
        .count();
    col = col.push(
        container(row_text(
            format!("符号 {}（带位号 {}）", rec.symbols.len(), tagged),
            12.0,
            stale,
        ))
        .padding([4, 6]),
    );
    // The group filter: all / tagged / untagged.
    let choice = |label: String, tip: &'static str, choose: PidLegendFilter| {
        let selected = filter == choose;
        let b = button(text(label).size(10))
            .on_press(Message::PidLegendFilter(choose))
            .padding([2, 6])
            .style(move |theme: &Theme, status| {
                if selected {
                    button::primary(theme, status)
                } else {
                    button::secondary(theme, status)
                }
            });
        tooltip(b, text(tip).size(10), tooltip::Position::Bottom).gap(4)
    };
    col = col.push(
        container(
            row![
                choice(
                    format!("全部 {}", rec.symbols.len()),
                    "所有识别出的符号",
                    PidLegendFilter::All,
                ),
                choice(
                    format!("有位号 {tagged}"),
                    "带位号的符号",
                    PidLegendFilter::Tagged,
                ),
                choice(
                    format!("无位号 {untagged}"),
                    "没有位号的符号，含不编号的类；类名后的 位号 m/n 区分两者",
                    PidLegendFilter::Untagged,
                ),
            ]
            .spacing(4),
        )
        .padding([0, 6]),
    );
    for ((_, label), symbols) in &groups {
        let shown = rows(symbols, filter);
        if shown.is_empty() {
            continue;
        }
        let color = symbols[0].color;
        let wants_tag = symbols[0].wants_tag;
        let with_tag = symbols.iter().filter(|s| s.tag.is_some()).count();
        let counts = if wants_tag {
            format!("×{}  位号 {}/{}", symbols.len(), with_tag, symbols.len())
        } else {
            format!("×{}", symbols.len())
        };
        col = col.push(
            container(
                row![
                    swatch(color),
                    row_text(label.clone(), 12.0, stale),
                    iced::widget::Space::new().width(Fill),
                    text(counts).size(11).style(muted),
                ]
                .spacing(6)
                .align_y(iced::Center),
            )
            .width(Fill)
            .padding([3, 6]),
        );
        for s in shown {
            let name: String = match &s.tag {
                Some(tag) => tag.clone(),
                None => format!(
                    "({:.0}, {:.0}) mm",
                    s.at.0 / rec.units_per_mm,
                    s.at.1 / rec.units_per_mm
                ),
            };
            let dim = stale || s.tag.is_none();
            let mut label = row![
                row_text(name, 11.0, dim),
                iced::widget::Space::new().width(Fill),
            ]
            .spacing(5)
            .align_y(iced::Center);
            if let Some(badge) = manual_group_badge(s, dim) {
                label = label.push(badge);
            }
            let label: Element<'_, Message> = label.into();
            // A symbol row selects the symbol's group -- its entities and its
            // tag lettering -- frames it in red and zooms to it (PIDTAG). A
            // symbol nothing was drawn for (nothing to select) just zooms.
            let handles: Vec<u64> = s
                .handles
                .iter()
                .chain(&s.tag_handles)
                .filter(|h| !h.is_null())
                .map(|h| h.value())
                .collect();
            if handles.is_empty() {
                col = col.push(jump_row(label, jump_rect(s.bbox, rec.units_per_mm)));
            } else {
                col = col.push(click_row(
                    label,
                    18.0,
                    Message::PidLegendPickSymbol(handles),
                ));
            }
        }
    }

    // ── Pipe lines, grouped into families by the coding rule ──────────────
    // A family (service + sequence number) is one physical line however its
    // size or class changes along the way. Clicking a family (or a lone
    // line) selects every stroke of it in the drawing and zooms to it; a
    // line nested under a family header just zooms.
    let by_line = rec.pipes.by_line();
    let families = rec.pipes.by_family();
    let unnumbered: Vec<_> = rec
        .pipes
        .runs
        .iter()
        .filter(|r| r.lines.is_empty())
        .collect();
    if !families.is_empty() || !unnumbered.is_empty() {
        let header = if families.len() == by_line.len() {
            format!("管线 {} 条", by_line.len())
        } else {
            format!("管线 {} 条 · {} 族", by_line.len(), families.len())
        };
        col = col.push(
            container(row_text(header, 12.0, stale)).padding(iced::Padding {
                top: 10.0,
                right: 6.0,
                bottom: 4.0,
                left: 6.0,
            }),
        );
        for (family, lines) in &families {
            let run_count: usize = lines.values().map(|runs| runs.len()).sum();
            let length_mm: f64 = lines
                .values()
                .flat_map(|runs| runs.iter())
                .map(|r| r.length_mm)
                .sum();
            if let [(line, runs)] = lines.iter().collect::<Vec<_>>().as_slice() {
                // The family is one line: one row, worded as the line.
                let label: Element<'_, Message> = row![
                    row_text(line.to_string(), 11.0, stale),
                    iced::widget::Space::new().width(Fill),
                    text(format!("{} 段 · {:.0} mm", runs.len(), length_mm))
                        .size(10)
                        .style(muted),
                ]
                .spacing(6)
                .into();
                col = col.push(click_row(
                    label,
                    18.0,
                    Message::PidLegendPickFamily(family.clone()),
                ));
            } else {
                let label: Element<'_, Message> = row![
                    row_text(family.clone(), 11.0, stale),
                    iced::widget::Space::new().width(Fill),
                    text(format!(
                        "{} 线号 · {} 段 · {:.0} mm",
                        lines.len(),
                        run_count,
                        length_mm
                    ))
                    .size(10)
                    .style(muted),
                ]
                .spacing(6)
                .into();
                col = col.push(click_row(
                    label,
                    18.0,
                    Message::PidLegendPickFamily(family.clone()),
                ));
                for (line, runs) in lines {
                    let length_mm: f64 = runs.iter().map(|r| r.length_mm).sum();
                    if let Some(bbox) = union(runs.iter().filter_map(|r| r.bbox())) {
                        let label: Element<'_, Message> = row![
                            row_text(line.to_string(), 11.0, stale),
                            iced::widget::Space::new().width(Fill),
                            text(format!("{} 段 · {:.0} mm", runs.len(), length_mm))
                                .size(10)
                                .style(muted),
                        ]
                        .spacing(6)
                        .into();
                        col = col.push(click_row(
                            label,
                            30.0,
                            Message::PidLegendJump {
                                min: jump_rect(bbox, rec.units_per_mm).0,
                                max: jump_rect(bbox, rec.units_per_mm).1,
                            },
                        ));
                    }
                }
            }
        }
        if !unnumbered.is_empty() {
            if let Some(bbox) = union(unnumbered.iter().filter_map(|r| r.bbox())) {
                let label: Element<'_, Message> = row![
                    text("（未编号）").size(11).style(muted),
                    iced::widget::Space::new().width(Fill),
                    text(format!("{} 段", unnumbered.len()))
                        .size(10)
                        .style(muted),
                ]
                .spacing(6)
                .into();
                col = col.push(jump_row(label, jump_rect(bbox, rec.units_per_mm)));
            }
        }
    }

    // ── Recognition exceptions ───────────────────────────────────────────
    // The counts are the same values the command-line report summarises.
    // Rows carry source evidence gathered during recognition, so a click
    // selects the offending entity/text and zooms to it.
    let counts = ExceptionCounts::of(rec);
    let exception_header = button(
        row![
            text(if exceptions_open { "▼" } else { "▶" }).size(10),
            row_text(format!("例外 {}", counts.total()), 12.0, stale),
            iced::widget::Space::new().width(Fill),
        ]
        .spacing(5)
        .align_y(iced::Center),
    )
    .on_press(Message::PidLegendExceptionsToggle)
    .style(button::subtle)
    .padding([4, 6])
    .width(Fill);
    col = col.push(container(exception_header).padding(iced::Padding {
        top: 8.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    }));
    if exceptions_open {
        if counts.total() == 0 {
            col = col.push(container(text("没有例外").size(10).style(muted)).padding(
                iced::Padding {
                    top: 2.0,
                    right: 6.0,
                    bottom: 2.0,
                    left: 28.0,
                },
            ));
        }
        if counts.unknown_blocks > 0 {
            col = col.push(exception_category(
                "未知块".to_string(),
                counts.unknown_blocks,
                stale,
            ));
            for (what, count) in &rec.unknown_blocks {
                col = col.push(exception_row(
                    what.clone(),
                    Some(format!("×{count}")),
                    exception_location(&rec.exceptions.unknown_blocks, what, None),
                    rec.units_per_mm,
                    stale,
                ));
            }
        }
        if counts.unknown_shapes > 0 {
            col = col.push(exception_category(
                "未命名形状".to_string(),
                counts.unknown_shapes,
                stale,
            ));
            for shape in &rec.unknown_shapes {
                col = col.push(exception_row(
                    shape.id.clone(),
                    Some(format!(
                        "×{} · {:.1}×{:.1} mm",
                        shape.count, shape.size_mm.0, shape.size_mm.1
                    )),
                    exception_location(&rec.exceptions.unknown_shapes, &shape.id, None),
                    rec.units_per_mm,
                    stale,
                ));
            }
        }
        if counts.orphan_tags > 0 {
            col = col.push(exception_category(
                "无主位号".to_string(),
                counts.orphan_tags,
                stale,
            ));
            for (class, tags) in &rec.orphan_tags {
                for tag in tags {
                    col = col.push(exception_row(
                        tag.clone(),
                        Some(class.clone()),
                        exception_location(&rec.exceptions.orphan_tags, class, Some(tag)),
                        rec.units_per_mm,
                        stale,
                    ));
                }
            }
        }
        if counts.range_annotations > 0 {
            col = col.push(exception_category(
                "范围标注".to_string(),
                counts.range_annotations,
                stale,
            ));
            for (class, annotations) in &rec.range_annotations {
                for annotation in annotations {
                    let detail = if annotation.missing.is_empty() {
                        class.clone()
                    } else {
                        format!("{class} · 缺 {}", annotation.missing.join(" + "))
                    };
                    col = col.push(exception_row(
                        annotation.value.clone(),
                        Some(detail),
                        exception_location(
                            &rec.exceptions.range_annotations,
                            class,
                            Some(&annotation.value),
                        ),
                        rec.units_per_mm,
                        stale,
                    ));
                }
            }
        }
        if counts.duplicate_tags > 0 {
            col = col.push(exception_category(
                "重复位号".to_string(),
                counts.duplicate_tags,
                stale,
            ));
            for (class, tags) in &rec.duplicate_tags {
                for tag in tags {
                    col = col.push(exception_row(
                        tag.clone(),
                        Some(class.clone()),
                        exception_location(&rec.exceptions.duplicate_tags, class, Some(tag)),
                        rec.units_per_mm,
                        stale,
                    ));
                }
            }
        }
    }

    let body = scrollable(container(col).padding(iced::Padding {
        top: 0.0,
        right: 8.0,
        bottom: 6.0,
        left: 0.0,
    }))
    .width(Fill)
    .height(Fill);

    container(column![title_bar, body].spacing(6).padding(6))
        .width(Length::Fixed(width))
        .height(Fill)
        .style(panel_bg)
        .into()
}

fn panel_bg(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(theme.palette().background.base.color)),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The zoom target keeps a readable margin: never tighter than 4 paper-mm
    /// a side, proportional (120 % of the bigger side) once the target grows.
    #[test]
    fn jump_rect_pads_small_symbols_to_a_readable_window() {
        // A 3×2 drawing-unit valve at 1 unit/mm: pad = 4 mm floor.
        let ((x0, y0), (x1, y1)) = jump_rect((10.0, 20.0, 13.0, 22.0), 1.0);
        assert_eq!((x0, y0), (6.0, 16.0));
        assert_eq!((x1, y1), (17.0, 26.0));

        // A 100-unit pipe run: pad grows with the run (120 mm), floor unused.
        let ((x0, _), (x1, _)) = jump_rect((0.0, 0.0, 100.0, 10.0), 1.0);
        assert_eq!(x0, -120.0);
        assert_eq!(x1, 220.0);
    }

    fn symbol(tag: Option<&str>, wants_tag: bool, at: (f64, f64)) -> Recognized {
        Recognized {
            class: "ball-valve".into(),
            label: "球阀".into(),
            color: [0, 0, 0],
            at,
            bbox: (at.0 - 1.0, at.1 - 1.0, at.0 + 1.0, at.1 + 1.0),
            source: "shape".into(),
            group: None,
            known: true,
            inner_text: Vec::new(),
            tag: tag.map(str::to_string),
            tag_distance_mm: tag.map(|_| 3.0),
            wants_tag,
            report_untagged: wants_tag,
            lines: Vec::new(),
            handles: Vec::new(),
            tag_handles: Vec::new(),
        }
    }

    /// Within a class the tagged symbols lead, in tag order, then the untagged
    /// ones as the sheet reads (top to bottom, left to right) -- whatever
    /// order recognition found them in. The filters take one group each, and
    /// a symbol of a class that never takes a tag counts as untagged.
    #[test]
    fn rows_group_tagged_before_untagged_and_the_filters_take_one_group_each() {
        let found = [
            symbol(None, true, (50.0, 10.0)),
            symbol(Some("BV0302"), true, (20.0, 40.0)),
            symbol(None, true, (10.0, 30.0)),
            symbol(Some("BV0301"), true, (10.0, 40.0)),
            symbol(None, true, (40.0, 30.0)),
            symbol(None, false, (0.0, 0.0)),
        ];
        let refs: Vec<&Recognized> = found.iter().collect();
        let name = |rows: Vec<&Recognized>| -> Vec<String> {
            rows.iter()
                .map(|s| {
                    s.tag
                        .clone()
                        .unwrap_or_else(|| format!("({:.0}, {:.0})", s.at.0, s.at.1))
                })
                .collect()
        };
        assert_eq!(
            name(rows(&refs, PidLegendFilter::All)),
            ["BV0301", "BV0302", "(10, 30)", "(40, 30)", "(50, 10)", "(0, 0)"]
        );
        assert_eq!(
            name(rows(&refs, PidLegendFilter::Tagged)),
            ["BV0301", "BV0302"]
        );
        assert_eq!(
            name(rows(&refs, PidLegendFilter::Untagged)),
            ["(10, 30)", "(40, 30)", "(50, 10)", "(0, 0)"],
            "a symbol of a class that takes no tag is untagged too"
        );
    }

    #[test]
    fn a_manual_group_symbol_gets_a_localised_badge_and_source_tooltip() {
        let mut grouped = symbol(Some("BV0301"), true, (10.0, 20.0));
        grouped.group = Some(crate::io::pid_legend::GroupOrigin {
            name: "*A1".to_string(),
            tag_source: crate::io::pid_legend::TagSource::Auto,
        });
        let (badge, tooltip) = manual_group_badge_text(&grouped).expect("badge");
        assert_eq!(
            badge,
            t!("Manual").chars().next().unwrap_or('M').to_string()
        );
        assert!(tooltip.contains("*A1"), "{tooltip}");
        assert!(tooltip.contains(t!("Automatic").as_ref()), "{tooltip}");
        assert!(manual_group_badge_text(&symbol(None, true, (0.0, 0.0))).is_none());
    }

    #[test]
    fn exception_counts_match_the_five_report_categories_and_locations() {
        use crate::io::pid_legend::{ExceptionLocation, RangeAnnotation, UnknownShape};
        use document::Handle;

        let location = |value: &str, handle: u64| ExceptionLocation {
            value: value.to_string(),
            at: (10.0, 20.0),
            bbox: (10.0, 20.0, 10.0, 20.0),
            handles: vec![Handle::new(handle)],
        };
        let mut recognition = Recognition {
            unknown_blocks: BTreeMap::from([("BLOCK on 0".to_string(), 2)]),
            unknown_shapes: vec![UnknownShape {
                id: "abc".to_string(),
                family: String::new(),
                count: 3,
                size_mm: (2.0, 3.0),
                strokes: 4,
                example_at: (10.0, 20.0),
                nearby: Vec::new(),
            }],
            orphan_tags: BTreeMap::from([(
                "蝶阀".to_string(),
                vec!["BUV-1".to_string(), "BUV-2".to_string()],
            )]),
            range_annotations: BTreeMap::from([(
                "蝶阀".to_string(),
                vec![RangeAnnotation {
                    value: "BUV-1/2".to_string(),
                    members: vec!["BUV-1".to_string(), "BUV-2".to_string()],
                    missing: Vec::new(),
                }],
            )]),
            duplicate_tags: BTreeMap::from([("蝶阀".to_string(), vec!["BUV-1".to_string()])]),
            ..Recognition::default()
        };
        recognition.exceptions.orphan_tags.insert(
            "蝶阀".to_string(),
            vec![location("BUV-1", 0x2A), location("BUV-2", 0x2B)],
        );

        let counts = ExceptionCounts::of(&recognition);
        assert_eq!(counts.unknown_blocks, 2);
        assert_eq!(counts.unknown_shapes, 3);
        assert_eq!(counts.orphan_tags, 2);
        assert_eq!(counts.range_annotations, 1);
        assert_eq!(counts.duplicate_tags, 1);
        assert_eq!(counts.total(), 9);
        assert_eq!(
            exception_location(&recognition.exceptions.orphan_tags, "蝶阀", Some("BUV-2"))
                .unwrap()
                .handles,
            [Handle::new(0x2B)]
        );
    }
}
