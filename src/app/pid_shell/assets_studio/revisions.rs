//! Revisions never enter SymbolLibrary. Only the existing local symbol can be placed.
use super::super::local_settings::{LocalFile, Profile};
use super::custom::{self, Item, Library};
use super::{send, Message, ShapePreset};
use crate::app::pid_shell::style::{action_button, ButtonTone};
use crate::app::{Message as AppMessage, OpenCADStudio};
use iced::widget::{column, row, text, Space};
use iced::{Element, Fill};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Revision {
    source: Item,
    number: u32,
    parent: Option<u32>,
    label: String,
    shape: ShapePreset,
    two_ports: bool,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    revisions: Vec<Revision>,
}

impl Profile for History {
    const FILENAME: &'static str = "custom-revisions.json";

    fn validate(&self) -> Result<(), String> {
        let mut heads = std::collections::HashMap::new();
        for r in &self.revisions {
            let block = r.source.block();
            let previous = heads.insert(block, r);
            if r.parent.is_some() && previous.is_some_and(|prev| prev.source != r.source) {
                return Err("修订的来源与上一版不一致，已保留原文件。".into());
            }
            let previous = previous.map(|prev| prev.number);
            if r.number == 0
                || previous.unwrap_or(0) != r.number - 1
                || r.parent.is_some_and(|p| Some(p) != previous)
                || r.label.trim().is_empty()
                || r.source.category.is_empty()
            {
                return Err("修订编号、来源或名称有误，已保留原文件。".into());
            }
            Library {
                items: vec![r.source.clone()],
            }
            .validate()?;
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
pub(super) struct Store {
    dir: Option<PathBuf>,
    file: LocalFile,
    history: History,
    error: Option<String>,
}

impl Store {
    pub(super) fn open(dir: Option<&Path>) -> Self {
        let (file, result) = LocalFile::open::<History>(dir);
        let (history, error) = match result {
            Ok(history) => (history.unwrap_or_default(), None),
            Err(e) => (History::default(), Some(e)),
        };
        Self {
            dir: dir.map(Path::to_owned),
            file,
            history,
            error,
        }
    }

    // Both kinds of save consult the other file. Hold the same nonblocking OS
    // lock across that check and the atomic LocalFile replacement. Never unlink
    // a live lock or depend on deleting it after a crash.
    pub(super) fn writer(&self) -> Result<std::fs::File, String> {
        let dir = self.dir.as_deref().ok_or("未找到本机符号库目录。")?;
        std::fs::create_dir_all(dir).map_err(|e| format!("无法打开本机符号库：{e}"))?;
        let path = dir.join("custom-symbols.lock");
        if std::fs::symlink_metadata(&path).is_ok_and(|m| !m.file_type().is_file()) {
            return Err("符号库锁定文件异常，请检查目录。".into());
        }
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|e| format!("无法锁定本机符号库：{e}"))?;
        file.try_lock()
            .map_err(|e| format!("无法独占保存符号，请稍后重试。{e}"))?;
        Ok(file)
    }

    pub(super) fn check_local_name(&self, label: &str, source: Option<&str>) -> Result<(), String> {
        let current = Self::open(self.dir.as_deref());
        if let Some(error) = current.error {
            return Err(error);
        }
        if current.conflicts(label, source) {
            return Err("名称已被其他符号的待审修订使用，请更换名称。".into());
        }
        Ok(())
    }

    fn conflicts(&self, label: &str, source: Option<&str>) -> bool {
        let label = label.trim().to_lowercase();
        self.history.revisions.iter().any(|r| {
            r.label.trim().to_lowercase() == label && Some(r.source.block().as_str()) != source
        })
    }

    fn versions(&self, block: &str) -> impl Iterator<Item = &Revision> {
        let key = block.to_owned();
        self.history
            .revisions
            .iter()
            .rev()
            .filter(move |r| r.source.block() == key)
    }
}

pub(super) fn open_editor(app: &mut OpenCADStudio, block: String, number: Option<u32>) {
    let current = custom::source(app, &block).cloned();
    let st = &mut app.pid_shell.assets_studio;
    st.close_editor();
    let Some(mut item) = current else {
        st.notice = Some("请选择自定义符号，标准库保持只读。".into());
        return;
    };
    if let Some(n) = number {
        let Some(r) = st.revisions.versions(&block).find(|r| r.number == n) else {
            st.notice = Some("未找到指定修订，请重新打开符号目录。".into());
            return;
        };
        if r.source != item {
            st.notice = Some("原符号已变更，旧修订保留只读。".into());
            return;
        }
        item.label = r.label.clone();
        item.shape = r.shape;
        item.two_ports = r.two_ports;
    }
    st.edit_block = Some(block);
    st.base_revision = number;
    st.draft_name = item.label;
    st.draft_category = item.category;
    st.draft_preset = item.shape;
    st.draft_two_ports = item.two_ports;
    st.editor_open = true;
    st.notice = None;
}

pub(super) fn save(app: &mut OpenCADStudio) -> Result<u32, String> {
    if let Some(reason) = custom::blocked(app) {
        return Err(reason.into());
    }
    let st = &app.pid_shell.assets_studio;
    let block = st
        .edit_block
        .as_deref()
        .ok_or("请先选择已保存的本机自定义符号。")?;
    let item = custom::source(app, block).ok_or("原符号已变化，请重新选择。")?;
    if item.category != st.draft_category {
        return Err("修订不能变更原符号分类。".into());
    }
    let label = st.draft_name.trim();
    if label.is_empty() {
        return Err("请填写修订名称。".into());
    }
    if app.pid_symbols.categories().iter().any(|cat| {
        cat.symbols.iter().any(|sym| {
            sym.label.trim().to_lowercase() == label.to_lowercase()
                && super::block_name(&cat.id, &sym.id) != block
        })
    }) {
        return Err("名称与其他符号冲突，请更换名称。".into());
    }
    let store = &st.revisions;
    if store.conflicts(label, Some(block)) {
        return Err("名称与另一符号的待审修订冲突，请更换名称。".into());
    }
    if let Some(error) = &store.error {
        return Err(error.clone());
    }
    let _writer = store.writer()?;
    let (_, saved) = LocalFile::open::<Library>(store.dir.as_deref());
    if !saved?.is_some_and(|lib| {
        lib.items.contains(item)
            && !lib.items.iter().any(|other| {
                other != item && other.label.trim().to_lowercase() == label.to_lowercase()
            })
    }) {
        return Err("本机原符号已更改，请重启后再另存修订。".into());
    }
    let head = store.versions(block).next().map(|r| r.number);
    if st.base_revision.is_some() && st.base_revision != head {
        return Err("已有更新修订，请从最新修订继续。".into());
    }
    let number = head.unwrap_or(0).checked_add(1).ok_or("修订编号已用尽。")?;
    let revision = Revision {
        source: item.clone(),
        number,
        parent: st.base_revision,
        label: label.into(),
        shape: st.draft_preset,
        two_ports: st.draft_two_ports,
    };
    let store = &mut app.pid_shell.assets_studio.revisions;
    let mut next = store.history.clone();
    next.revisions.push(revision);
    store.file.save(&next)?;
    store.history = next;
    Ok(number)
}

pub(super) fn history<'a>(app: &'a OpenCADStudio, block: &str) -> Element<'a, AppMessage> {
    let store = &app.pid_shell.assets_studio.revisions;
    let mut items = column![].spacing(6);
    if let Some(error) = &store.error {
        items = items.push(text(error).size(12));
    }
    for r in store.versions(block) {
        let label = format!(
            "修订 {} · 待审 · {} · {} · {} 个连接点",
            r.number,
            r.label,
            r.shape.label(),
            if r.two_ports { 2 } else { 0 }
        );
        items = items.push(
            row![
                text(label).size(12),
                Space::new().width(Fill),
                action_button(
                    app.pid_shell.theme,
                    "查看修订",
                    None,
                    ButtonTone::Subtle,
                    Some(send(Message::OpenRevision(block.into(), r.number)))
                )
            ]
            .spacing(8)
            .align_y(iced::alignment::Vertical::Center),
        );
    }
    items.into()
}
