//! Private symbols are versioned separately from the installed library.
use super::super::local_settings::{LocalFile, Profile};
use super::{ShapePreset, State};
use crate::app::OpenCADStudio;
use crate::pid::symbols::{block_name, SymbolDefinition, SymbolLibrary};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Item {
    pub category: String,
    pub id: String,
    pub label: String,
    pub shape: ShapePreset,
    pub two_ports: bool,
}

impl Item {
    pub fn block(&self) -> String {
        block_name(&self.category, &self.id)
    }
    pub(super) fn definition(&self) -> SymbolDefinition {
        SymbolDefinition {
            id: self.id.clone(),
            label: self.label.clone(),
            default_scale: 1.,
            geometry: self.shape.geometry(),
            ports: self.shape.ports(self.two_ports),
        }
    }

    fn install(&self, lib: &mut SymbolLibrary) -> Result<String, String> {
        let types: &[&str] = match self.category.as_str() {
            "valve" | "valves" => &["VALVE_GATE"],
            "instrument" | "instruments" => &["INSTRUMENT"],
            "fitting" | "fittings" => &["FITTING"],
            _ => &["EQUIPMENT"],
        };
        lib.upsert_custom_symbol(&self.category, self.definition(), types)
            .map_err(|e| e.to_string())
    }
}

#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Library {
    pub items: Vec<Item>,
}

impl Profile for Library {
    const FILENAME: &'static str = "custom-symbols.json";
    fn validate(&self) -> Result<(), String> {
        let mut ids = std::collections::HashSet::new();
        let mut names = std::collections::HashSet::new();
        for item in &self.items {
            if item.label.trim().is_empty()
                || !item
                    .id
                    .strip_prefix("custom_")
                    .is_some_and(|v| v.parse::<usize>().is_ok())
                || !ids.insert(item.block())
                || !names.insert(item.label.trim().to_lowercase())
            {
                return Err("自定义符号的标识或名称冲突，已保留原库。".into());
            }
        }
        Ok(())
    }
}

impl State {
    pub(in crate::app::pid_shell) fn restore_custom(&mut self, dir: Option<&std::path::Path>) {
        self.close_editor();
        *self.revisions = super::revisions::Store::open(dir);
        self.custom = Library::default();
        let (file, result) = LocalFile::open::<Library>(dir);
        self.local = Some(file);
        match result {
            Ok(Some(lib)) => self.custom = lib,
            Ok(None) => {}
            Err(e) => self.notice = Some(e),
        }
    }

    pub(in crate::app) fn install_custom(&mut self, lib: &mut SymbolLibrary) {
        if lib.catalogue().is_some() || lib.unavailable.is_some() {
            return;
        }
        self.custom_conflict = false;
        let mut candidate = lib.clone();
        for item in &self.custom.items {
            if candidate.symbol(&item.block()).is_some()
                || candidate
                    .categories()
                    .iter()
                    .flat_map(|c| c.symbols.iter())
                    .any(|s| s.label.trim().eq_ignore_ascii_case(&item.label))
                || item.install(&mut candidate).is_err()
            {
                self.notice = Some("自定义符号与当前标准冲突，已保留原库。".into());
                self.custom_conflict = true;
                return;
            }
        }
        *lib = candidate;
    }
}

pub(super) fn blocked(app: &OpenCADStudio) -> Option<&'static str> {
    if !super::super::editor::writable(app) {
        Some("当前图纸或协作会话只读，请取得编辑权限后再保存。")
    } else if app.pid_symbols.catalogue().is_some() || app.pid_symbols.unavailable.is_some() {
        Some("项目库已锁定或不可用，请先切回可编辑的本地符号库。")
    } else if app.pid_shell.assets_studio.custom_conflict {
        Some("请先解决自定义库与标准库的冲突。")
    } else {
        None
    }
}

pub(super) fn source<'a>(app: &'a OpenCADStudio, block: &str) -> Option<&'a Item> {
    let st = &app.pid_shell.assets_studio;
    if st.custom_conflict
        || app.pid_symbols.catalogue().is_some()
        || app.pid_symbols.unavailable.is_some()
    {
        return None;
    }
    st.custom.items.iter().find(|item| {
        item.block() == block && app.pid_symbols.symbol(block) == Some(&item.definition())
    })
}

pub(super) fn save(app: &mut OpenCADStudio) -> Result<String, String> {
    if let Some(reason) = blocked(app) {
        return Err(reason.into());
    }
    let st = &app.pid_shell.assets_studio;
    if st.base_revision.is_some() {
        return Err("待审修订不能同步到本机符号库，请另存修订。".into());
    }
    let label = st.draft_name.trim().to_owned();
    if label.is_empty() {
        return Err("请填写自定义符号中文名称后再保存".into());
    }
    let old = st.edit_block.as_deref();
    let _writer = st.revisions.writer()?;
    let unchanged_name = old.filter(|block| {
        source(app, block)
            .is_some_and(|item| item.label.trim().to_lowercase() == label.to_lowercase())
    });
    st.revisions.check_local_name(&label, unchanged_name)?;
    let mut custom = st.custom.clone();
    let previous = old.and_then(|name| source(app, name)).cloned();
    if old.is_some() && previous.is_none() {
        return Err("仅能修改本地创建的自定义符号。".into());
    }
    let category = st.draft_category.clone();
    if previous.as_ref().is_some_and(|v| v.category != category) {
        return Err("已有符号不能更换分类，请新建符号。".into());
    }
    let id = previous.as_ref().map(|s| s.id.clone()).unwrap_or_else(|| {
        let mut seq = 1usize;
        while app
            .pid_symbols
            .symbol(&block_name(&category, &format!("custom_{seq}")))
            .is_some()
        {
            seq += 1
        }
        format!("custom_{seq}")
    });
    let item = Item {
        category,
        id,
        label,
        shape: st.draft_preset,
        two_ports: st.draft_two_ports,
    };
    for cat in app.pid_symbols.categories() {
        for symbol in &cat.symbols {
            if symbol.label.trim().eq_ignore_ascii_case(&item.label)
                && old != Some(block_name(&cat.id, &symbol.id).as_str())
            {
                return Err("符号重名，请更换名称或编辑已有自定义符号。".into());
            }
        }
    }
    let mut candidate = app.pid_symbols.clone();
    let block = item.install(&mut candidate)?;
    let mut update = None;
    if let Some(previous) = previous {
        let existing = custom
            .items
            .iter_mut()
            .find(|v| v.block() == block)
            .ok_or("未找到自定义符号")?;
        *existing = item.clone();
        let i = app.active_tab;
        if let Some(tab) = app.tabs.get(i).filter(|t| !t.is_start) {
            let refs: Vec<_> = tab
                .scene
                .document
                .model_space_entities()
                .filter_map(|e| {
                    let document::EntityType::Insert(v) = e else {
                        return None;
                    };
                    v.block_name
                        .eq_ignore_ascii_case(&block)
                        .then_some(e.common().handle)
                })
                .collect();
            if tab.scene.document.block_records.contains(&block) {
                if app.read_only
                    || app.collab.readonly
                    || refs.iter().any(|h| tab.scene.is_layer_locked(*h))
                {
                    return Err("当前图纸或引用已锁定，未同步符号。".into());
                }
                if !refs.is_empty()
                    && previous.shape.ports(previous.two_ports) != item.shape.ports(item.two_ports)
                {
                    return Err("符号已有引用，连接点变化需要另存为新符号。".into());
                }
                if previous.shape != item.shape || previous.two_ports != item.two_ports {
                    let entities = candidate
                        .symbol(&block)
                        .ok_or("找不到符号")?
                        .block_entities();
                    if tab.scene.block_edit_block.is_some() {
                        return Err("请先关闭块编辑器。".into());
                    }
                    update = Some((i, entities));
                }
            }
        }
    } else {
        custom.items.push(item)
    }
    custom.validate()?;
    if let Some(file) = app.pid_shell.assets_studio.local.as_mut() {
        file.save(&custom)?;
    }
    if let Some((i, entities)) = update {
        app.push_undo_snapshot(i, "同步自定义符号");
        if let Err(e) =
            app.tabs[i]
                .scene
                .redefine_block_raw(&block, document::types::Vector3::ZERO, entities)
        {
            app.discard_last_undo_entry(i);
            let st = &mut app.pid_shell.assets_studio;
            if let Some(file) = st.local.as_mut() {
                file.save(&st.custom)?;
            }
            return Err(e);
        }
        app.tabs[i].dirty = true;
        app.refresh_properties();
    }
    app.pid_shell.assets_studio.custom = custom;
    app.pid_symbols = candidate;
    Ok(block)
}
