//! The two page-local view switches. Changing layout never navigates or reloads a sheet.
use super::appearance::InterfaceColor;
use super::style::{bare_button, icon_tinted, pid_tooltip, surface_style, ui_font};
use super::{editor, review, AppMessage, Message, OpenCADStudio, PidScreen};
use crate::ui::style::pid_tokens::ColorToken as C;
use crate::ui::wrap_bar::PosReport;
use iced::widget::{button, container, row, text, tooltip};
use iced::{alignment, font, Element, Task};

pub(super) fn control<'a>(
    app: &OpenCADStudio,
    screen: PidScreen,
    available: f32,
) -> Element<'a, AppMessage> {
    let theme = app.pid_shell.theme;
    let (prefix, second, choices) = match screen {
        PidScreen::Editor => (
            "PID_EDITOR:",
            app.pid_shell.editor.wide,
            [
                (
                    "标准绘图",
                    "左侧元件库，右侧对象属性",
                    include_bytes!("../../../assets/icons/ui/pid_panel.svg").as_slice(),
                ),
                (
                    "宽画布",
                    "在画布下方编辑属性",
                    include_bytes!("../../../assets/icons/ui/split_h.svg").as_slice(),
                ),
            ],
        ),
        PidScreen::Review => (
            "PID_REVIEW:",
            app.pid_shell.review.paired,
            [
                (
                    "清单定位",
                    "按问题清单定位到图纸",
                    include_bytes!("../../../assets/icons/ui/list.svg").as_slice(),
                ),
                (
                    "并排对照",
                    "左侧原图，右侧识别结果",
                    include_bytes!("../../../assets/icons/ui/split_v.svg").as_slice(),
                ),
            ],
        ),
        _ => unreachable!("only drawing pages have layout choices"),
    };
    let compact = available < 1080.;
    let width = if compact {
        64.
    } else if available < 1350. {
        96.
    } else {
        127.
    };
    let item = |index: usize| -> Element<'a, AppMessage> {
        let (label, hint, icon) = choices[index];
        let on = second == (index == 1);
        let color = if on { C::Accent } else { C::TextSecondary };
        let mut face = row![].spacing(6).align_y(alignment::Vertical::Center);
        if !compact {
            face = face.push(icon_tinted(icon, 14., theme, color));
        }
        face = face.push(
            text(label)
                .font(ui_font(
                    theme,
                    if on {
                        font::Weight::Semibold
                    } else {
                        font::Weight::Medium
                    },
                ))
                .size(if compact { 11.5 } else { 12. })
                .wrapping(text::Wrapping::None)
                .color(color.ui(theme)),
        );
        let face = container(face)
            .center_x(width)
            .center_y(27)
            .style(move |_| {
                if on {
                    surface_style(theme, C::BgPanel, Some(C::Accent), 6.)
                } else {
                    container::Style::default()
                }
            });
        let btn = button(face).style(bare_button).padding(0).on_press_maybe(
            (!on && !app.dialog_is_up()).then_some(AppMessage::PidShell(Message::SetPageView(
                screen,
                index == 1,
            ))),
        );
        let btn: Element<'a, AppMessage> = if on {
            PosReport::owned(format!("{prefix}view:active"), btn).into()
        } else {
            btn.into()
        };
        let key = if index == 0 { "a" } else { "b" };
        pid_tooltip(
            theme,
            PosReport::owned(format!("{prefix}view:{key}"), btn),
            hint,
            tooltip::Position::Bottom,
        )
    };
    container(row![item(0), item(1)].spacing(3))
        .padding(3)
        .style(move |_| surface_style(theme, C::BgRaised, Some(C::Border), 9.))
        .into()
}

pub(super) fn change(app: &mut OpenCADStudio, screen: PidScreen, second: bool) -> Task<AppMessage> {
    if app.pid_shell.current() != Some(screen) || app.dialog_is_up() {
        return Task::none();
    }
    let focus = match screen {
        PidScreen::Editor if app.pid_shell.editor.wide != second => {
            let ed = &mut app.pid_shell.editor;
            ed.wide = second;
            ed.wide_palette = false;
            crate::ui::wrap_bar::forget_bounds(editor::BOUNDS_PREFIX);
            editor::draft_focus(app)
        }
        PidScreen::Review if app.pid_shell.review.paired != second => {
            app.pid_shell.review.paired = second;
            crate::ui::wrap_bar::forget_bounds("PID_REVIEW:");
            review::sync_original(app);
            review::draft_focus(app)
        }
        _ => return Task::none(),
    };
    if let Some((w, h)) = app.pid_shell.window() {
        let _ = app.update(AppMessage::WindowResized(w, h));
    }
    let restore = focus.map_or_else(Task::none, |id| {
        Task::batch([
            iced::widget::operation::focus(id.clone()),
            reveal(PROPERTIES, id),
        ])
    });
    if screen == PidScreen::Review {
        Task::batch([restore, show_selected_card()])
    } else {
        restore
    }
}

pub(super) const PROPERTIES: &str = "pid-layout-inspector";
pub(super) const QUEUE: &str = "pid-layout-queue";
pub(super) const CURRENT_CARD: &str = "pid-current-review-card";

pub(super) fn show_selected_card() -> Task<AppMessage> {
    reveal(QUEUE, iced::widget::Id::from(CURRENT_CARD))
}

/// Layout changes rebuild the scrollables. Find the real post-layout bounds instead
/// of guessing a row height from the index (labels and validation errors can wrap).
fn reveal(pane: &'static str, target: iced::widget::Id) -> Task<AppMessage> {
    use iced::advanced::widget::{
        operation::{self, Focusable, Outcome, Scrollable},
        Id, Operation,
    };
    use iced::{Rectangle, Vector};
    struct Reveal {
        pane: Id,
        target: Id,
        viewport: Option<(Rectangle, Vector)>,
        bounds: Option<Rectangle>,
    }
    impl Operation for Reveal {
        fn traverse(&mut self, children: &mut dyn FnMut(&mut dyn Operation)) {
            children(self);
        }
        fn scrollable(
            &mut self,
            id: Option<&Id>,
            bounds: Rectangle,
            _: Rectangle,
            translation: Vector,
            _: &mut dyn Scrollable,
        ) {
            if id == Some(&self.pane) {
                self.viewport = Some((bounds, translation));
            }
        }
        fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
            if id == Some(&self.target) {
                self.bounds = Some(bounds);
            }
        }
        fn focusable(&mut self, id: Option<&Id>, bounds: Rectangle, _: &mut dyn Focusable) {
            self.container(id, bounds);
        }
        fn finish(&self) -> Outcome<()> {
            let (Some((pane, offset)), Some(bounds)) = (self.viewport, self.bounds) else {
                return Outcome::None;
            };
            let item = bounds - offset;
            let shift = |start: f32, end: f32, lo: f32, hi: f32| {
                if start < lo {
                    start - lo - 3.
                } else if end > hi {
                    end - hi + 3.
                } else {
                    0.
                }
            };
            let delta = operation::scrollable::AbsoluteOffset {
                x: shift(item.x, item.x + item.width, pane.x, pane.x + pane.width),
                y: shift(item.y, item.y + item.height, pane.y, pane.y + pane.height),
            };
            if delta.x == 0. && delta.y == 0. {
                return Outcome::None;
            }
            Outcome::Chain(Box::new(operation::scrollable::scroll_by(
                self.pane.clone(),
                delta,
            )))
        }
    }
    iced_runtime::task::effect(iced_runtime::Action::widget(Reveal {
        pane: Id::from(pane),
        target,
        viewport: None,
        bounds: None,
    }))
}
