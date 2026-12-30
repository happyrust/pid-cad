// Opened explicitly from the current drawing’s status bar.

use crate::app::Message;
use crate::ui::style::form::dialog_button_styled_opt;
use iced::widget::{button, column, container, row, scrollable, text, text_input, Space};
use iced::{Element, Fill, Length, Shrink, Theme};

fn muted_style(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(theme.palette().background.weak.text),
    }
}

/// Read-only sessions only show the list and local recovery instructions.
pub fn view_window<'a>(
    fonts: &'a [String],
    font_source: &'a str,
    downloading: bool,
    read_only: bool,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let content_width = if matches!(sizing.width, Length::Fill) {
        Fill
    } else {
        Shrink
    };
    let content_height = if matches!(sizing.height, Length::Fill) {
        Fill
    } else {
        Shrink
    };
    let listed: Vec<Element<'a, Message>> = fonts
        .iter()
        .map(|name| text(format!("  {name}")).size(12).into())
        .collect();
    let can_download = !read_only
        && !downloading
        && crate::io::font_repo::FontSource::from_url(font_source).is_some();
    let actions = row![
        Space::new().width(content_width),
        dialog_button_styled_opt(
            "关闭",
            (!downloading).then_some(Message::MissingFontsDismiss),
            button::secondary,
        ),
    ]
    .spacing(8);
    let actions = if read_only {
        actions
    } else {
        actions.push(dialog_button_styled_opt(
            if downloading {
                "正在下载…"
            } else {
                "下载字体"
            },
            can_download.then_some(Message::MissingFontsDownload),
            button::primary,
        ))
    };

    let source_input: Element<'a, Message> = if read_only {
        Space::new().into()
    } else {
        column![
            text("可选字体服务器。仅在点击下载时连接，请使用可信地址。")
                .size(10)
                .style(muted_style),
            text_input("https://server/fonts", font_source)
                .on_input(Message::MissingFontsSourceChanged)
                .size(11)
                .padding([4, 8])
                .width(content_width),
        ]
        .spacing(3)
        .into()
    };
    container(
        column![
            text("缺少字体").size(20),
            text("AutoPID 正在使用替代字体，部分文字可能显示不准确。")
                .size(12),
            text("请将有权使用的 SHX 文件放到图纸所在目录或设置中的字体目录，保存修改后重新打开图纸。")
                .size(11)
                .style(muted_style),
            // The right padding keeps the names clear of the scrollbar, which
            // a list as wide as its longest name would otherwise draw over.
            container(
                scrollable(column(listed).spacing(2).padding(iced::Padding {
                    right: 14.0,
                    ..iced::Padding::ZERO
                }))
                .height(content_height),
            )
                .padding([10, 12])
                .width(content_width)
                .height(content_height)
                .style(container::bordered_box),
            source_input,
            actions,
        ]
        .spacing(10)
        .width(sizing.width)
        .height(sizing.height),
    )
    .padding([12, 16])
    .into()
}
