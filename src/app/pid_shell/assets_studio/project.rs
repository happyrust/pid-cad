use super::{send, Message};
use crate::app::pid_shell::style::{action_button, ui_font, ButtonTone};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::pid::engineering::{self, Pin};
use crate::pid::symbols::SymbolLibrary;
use crate::ui::style::pid_tokens::ColorToken;
use crate::ui::window::pid_palette::symbol_icon;
use iced::widget::{button, column, container, row, scrollable, text, text_input, Space};
use iced::{font, Element, Fill, Length, Task};
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub(super) struct Project {
    dir: Option<PathBuf>,
    preview: Option<(PathBuf, Option<Pin>, Pin)>,
    pub(super) notice: String,
    pub(super) browsing: bool,
    selected: Option<String>,
    role: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Action {
    Browse,
    Pick,
    Export,
    Exported(PathBuf, Option<PathBuf>),
    Chosen(Option<PathBuf>, Option<PathBuf>),
    Confirm,
    Revert,
    Cancel,
    Refresh,
    Role(Option<String>),
    Select(String),
}

fn directory(app: &OpenCADStudio) -> Option<PathBuf> {
    tab_directory(app, app.active_tab)
}

fn tab_directory(app: &OpenCADStudio, index: usize) -> Option<PathBuf> {
    let tab = app.tabs.get(index)?;
    tab.current_path
        .as_deref()
        .and_then(Path::parent)
        .or_else(|| crate::io::drawing_dir(&tab.scene.document))
        .filter(|dir| dir.is_absolute())
        .map(Path::to_owned)
}

fn in_use(app: &OpenCADStudio, dir: &Path) -> bool {
    app.tabs
        .iter()
        .filter(|t| {
            t.current_path.as_deref().and_then(Path::parent) == Some(dir)
                || crate::io::drawing_dir(&t.scene.document) == Some(dir)
        })
        .any(|t| app.pid_symbols.symbol_instance_count(&t.scene.document) > 0)
}

fn sync(app: &mut OpenCADStudio) {
    // The palette follows the front tab. A live link stays with its own drawing.
    if app.collab.document.is_some_and(|id| {
        !app.collab.server_url.is_empty() && app.tabs.get(app.active_tab).map(|t| t.id) != Some(id)
    }) {
        return;
    }
    let revision = loaded_revision(app);
    publish(app, revision);
}

fn loaded_revision(app: &OpenCADStudio) -> Option<String> {
    app.pid_symbols
        .catalogue()
        .map(|c| c.revision.clone())
        .or_else(|| {
            app.pid_symbols
                .unavailable
                .as_ref()
                .map(|_| "unavailable".into())
        })
}

/// Recheck the bound drawing before answering the transport's hello question.
/// Never reload the foreground palette on behalf of a background tab.
pub(crate) fn check_session_library(app: &mut OpenCADStudio, index: usize) {
    let dir = tab_directory(app, index);
    let revision = if index == app.active_tab {
        if dir
            .as_deref()
            .is_some_and(|d| engineering::verify(d, &app.pid_symbols).is_err())
        {
            Some("unavailable".into())
        } else {
            loaded_revision(app)
        }
    } else {
        match dir.as_deref().map(engineering::resolve).transpose() {
            Ok(Some(Some(lib))) => lib.catalogue().map(|c| c.revision.clone()),
            Ok(_) => SymbolLibrary::load_from_env()
                .catalogue()
                .map(|c| c.revision.clone()),
            Err(_) => Some("unavailable".into()),
        }
    };
    publish(app, revision);
}

fn publish(app: &mut OpenCADStudio, revision: Option<String>) {
    if app.collab.symbol_revision != revision {
        app.collab.symbol_revision = revision;
        if !app.collab.server_url.is_empty() {
            app.collab.sync_client_config();
        }
    }
}

pub(crate) fn follow(app: &mut OpenCADStudio, force: bool) {
    let dir = directory(app);
    if !force && app.pid_shell.assets_studio.project.dir == dir {
        return;
    }
    let project = &mut app.pid_shell.assets_studio.project;
    let previous = project.dir.take();
    project.dir = dir.clone();
    project.preview = None;
    project.selected = None;
    project.browsing = false;
    project.notice.clear();
    let next = dir.as_deref().map(engineering::resolve).transpose();
    match next {
        Ok(Some(Some(lib))) => app.pid_symbols = lib,
        Ok(_) => {
            if app.pid_symbols.unavailable.is_some()
                || (previous.is_some() && app.pid_symbols.catalogue().is_some())
                || force
            {
                let mut library = SymbolLibrary::load_from_env();
                app.pid_shell.assets_studio.install_custom(&mut library);
                app.pid_symbols = library;
            }
        }
        Err(reason) => {
            project.notice = reason.clone();
            app.pid_symbols = SymbolLibrary::blocked(reason);
        }
    }
    sync(app);
}

pub(super) fn update(app: &mut OpenCADStudio, action: Action) -> Task<AppMessage> {
    let dir = directory(app);
    let state = &mut app.pid_shell.assets_studio.project;
    match action {
        Action::Browse => {
            state.browsing = !state.browsing;
            state.selected = None;
            return Task::none();
        }
        Action::Select(k) => {
            state.selected = Some(k);
            return Task::none();
        }
        Action::Role(k) => {
            state.role = k;
            state.selected = None;
            return Task::none();
        }
        Action::Cancel => {
            state.preview = None;
            state.notice.clear();
            return Task::none();
        }
        Action::Refresh => {
            follow(app, true);
            return Task::none();
        }
        _ => {}
    }
    let Some(dir) = dir else {
        state.notice = "请先保存图纸，再为所在项目选择元件库".into();
        return Task::none();
    };
    if app.read_only
        || app.collab.readonly
        || app.collab.session_id.is_some()
        || app.pid_shell.batch_convert.running
        || app.pid_shell.export_modal.running
        || app.tabs[app.active_tab].history.pending.is_some()
    {
        state.notice = "只读或任务进行中，当前不能切换元件库".into();
        return Task::none();
    }
    #[cfg(not(target_arch = "wasm32"))]
    if matches!(action, Action::Export) {
        return Task::perform(
            async {
                rfd::AsyncFileDialog::new()
                    .set_title("导出当前项目元件库")
                    .set_file_name("catalog.json")
                    .add_filter("JSON", &["json"])
                    .save_file()
                    .await
                    .map(|f| f.path().to_owned())
            },
            move |file| send(Message::Library(Action::Exported(dir.clone(), file))),
        );
    }
    if let Action::Exported(origin, target) = &action {
        if origin == &dir {
            if let Some(path) = target {
                state.notice = match engineering::verify(&dir, &app.pid_symbols)
                    .and_then(|_| engineering::export_to(&dir, path))
                {
                    Ok(()) => "已导出当前项目元件库".into(),
                    Err(e) => format!("未导出，请选用新文件名并核对版本 · {e}"),
                };
            }
        }
        return Task::none();
    }
    if matches!(action, Action::Pick) {
        state.preview = None;
        #[cfg(not(target_arch = "wasm32"))]
        return Task::perform(
            async {
                rfd::AsyncFileDialog::new()
                    .set_title("选择项目元件库")
                    .add_filter("JSON", &["json"])
                    .pick_file()
                    .await
                    .map(|f| f.path().to_owned())
            },
            move |path| send(Message::Library(Action::Chosen(Some(dir.clone()), path))),
        );
    }
    let used = in_use(app, &dir);
    let state = &mut app.pid_shell.assets_studio.project;
    let file = match action {
        Action::Chosen(origin, Some(file)) if origin.as_ref() == Some(&dir) => Ok(file),
        Action::Revert => engineering::previous(&dir),
        Action::Confirm => {
            if let Some((path, old, new)) = state.preview.take() {
                if state.dir.as_ref() != Some(&dir) {
                    state.notice = "项目已切换，请重新选择".into();
                    return Task::none();
                }
                match engineering::install(&dir, &path, used, &(old, new)) {
                    Ok(lib) => {
                        app.pid_symbols = lib;
                        state.browsing = true;
                        state.notice = "已锁定项目版本，已有图例映射请复核".into();
                        state.selected = None;
                        app.pid_shell.assets_studio.selected_symbol = None;
                        app.pid_shell.assets_studio.selected_category = None;
                        sync(app);
                    }
                    Err(e) => state.notice = e,
                }
            }
            return Task::none();
        }
        _ => return Task::none(),
    };
    state.preview = None;
    match file.and_then(|p| engineering::preview(&dir, &p, used).map(|(a, b)| (p, a, b))) {
        Ok((path, a, b)) => {
            state.notice = format!(
                "{} → {} · 保留旧图，换版后需复核映射",
                a.as_ref()
                    .map_or("未选用", |v| v.revision.get(..12).unwrap_or("无效")),
                &b.revision[..12]
            );
            state.preview = Some((path, a, b));
        }
        Err(e) => state.notice = e,
    }
    Task::none()
}

pub(super) fn toolbar(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let s = &app.pid_shell.assets_studio.project;
    let button_for = |name: &'static str, action| {
        action_button(
            theme,
            name,
            None,
            ButtonTone::Secondary,
            Some(send(Message::Library(action))),
        )
    };
    let mut tools = row![
        button_for("选择项目库", Action::Pick),
        button_for("重新加载", Action::Refresh),
        button_for("回退预览", Action::Revert)
    ]
    .spacing(8);
    if let Some(c) = app.pid_symbols.catalogue() {
        tools = tools
            .push(button_for("导出库", Action::Export))
            .push(button_for(
                if s.browsing {
                    "可放置规格"
                } else {
                    "完整目录"
                },
                Action::Browse,
            ))
            .push(text(format!("{} 项 · {}", c.entries.len(), &c.revision[..12])).size(12));
    }
    if s.preview.is_some() {
        tools = tools
            .push(button_for("确认选用", Action::Confirm))
            .push(button_for("取消", Action::Cancel));
    }
    container(column![tools, text(&s.notice).size(12)].spacing(4))
        .padding([6, 24])
        .width(Fill)
        .into()
}

pub(super) fn browse(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let theme = app.pid_shell.theme;
    let state = &app.pid_shell.assets_studio;
    let s = &state.project;
    let Some(c) = app.pid_symbols.catalogue() else {
        return text("项目库不可用").into();
    };
    let q = state.query.trim().to_lowercase();
    let mut matches: Vec<_> = c
        .entries
        .iter()
        .filter(|(_, r)| s.role.as_ref().is_none_or(|k| k == &r.role) && r.matches_directory(&q))
        .collect();
    matches.sort_by_key(|(_, r)| std::cmp::Reverse(r.usage));
    let mut roles = row![].spacing(6);
    for (k, name) in [
        ("", "全部"),
        ("element", "元件"),
        ("connector", "页间连接符"),
        ("label_template", "标签模板"),
        ("line_style", "线型"),
        ("annotation", "注释"),
        ("placeholder", "空占位"),
    ] {
        let choice = (!k.is_empty()).then(|| k.to_owned());
        let tone = if choice == s.role {
            ButtonTone::Primary
        } else {
            ButtonTone::Subtle
        };
        roles = roles.push(action_button(
            theme,
            name,
            None,
            tone,
            Some(send(Message::Library(Action::Role(choice)))),
        ));
    }
    let chosen = matches
        .iter()
        .find(|(k, _)| s.selected.as_ref() == Some(*k))
        .or_else(|| matches.first());
    let mut list =
        column![text(format!("{} 个结果 · 按图纸引用排序", matches.len())).size(12)].spacing(6);
    for (id, r) in &matches {
        let selected = chosen.is_some_and(|(k, _)| k == id);
        let title = text(format!("{}  ·  {}", r.preview.label, r.usage))
            .size(13)
            .font(ui_font(theme, font::Weight::Medium))
            .color(
                if selected {
                    ColorToken::Accent
                } else {
                    ColorToken::TextPrimary
                }
                .color(theme),
            );
        list = list.push(
            button(column![title, text(&r.note).size(11)])
                .width(Fill)
                .style(super::bare_button)
                .on_press(send(Message::Library(Action::Select((*id).clone())))),
        );
    }
    let mut detail = column![].spacing(12);
    if let Some((_, r)) = chosen {
        detail = detail
            .push(text(&r.preview.label).size(18))
            .push(text(&r.path).size(12))
            .push(text(&r.note).size(13));
        if !r.directory_aliases().is_empty() {
            detail = detail.push(
                text(format!(
                    "检索别名　{}（工程名称以校审结果为准）",
                    r.directory_aliases()
                ))
                .size(12),
            );
        }
        if !r.preview.geometry.is_empty() {
            detail = detail.push(symbol_icon(
                &r.preview.geometry,
                165.,
                ColorToken::LineProcess.color(theme),
            ));
        }
        detail = detail.push(
            text(format!(
                "连接点 {} · 文字锚点 {} · 图纸引用 {} 次",
                r.preview.ports.len(),
                r.anchors,
                r.usage
            ))
            .size(13),
        );
        for (p, info) in r.preview.ports.iter().zip(&r.point_info) {
            detail = detail.push(
                text(format!(
                    "{}  ({:.3}, {:.3}) mm · 编号 / 原类型 / 角度 / 容量  {info}",
                    p.name, p.at[0], p.at[1]
                ))
                .size(12),
            );
        }
    } else {
        detail = detail.push(text("未找到匹配的条目"));
    }
    container(
        column![
            row![
                text_input("搜索名称、别名、编码、路径、类别或用途", &state.query)
                    .on_input(|v| send(Message::QueryChanged(v)))
                    .width(Length::Fixed(320.)),
                Space::new().width(Fill),
                roles
            ]
            .spacing(8),
            row![
                scrollable(list).width(Length::Fixed(345.)).height(Fill),
                scrollable(detail).width(Fill).height(Fill)
            ]
            .spacing(22)
        ]
        .spacing(12),
    )
    .width(Fill)
    .height(Fill)
    .padding([8, 24])
    .into()
}
