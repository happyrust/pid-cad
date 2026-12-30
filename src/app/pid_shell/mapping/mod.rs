//! S11 · Review source instances before changing any author records.
use super::{batch_convert, export_modal, review, Message as Shell, PidScreen};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::io::pid_convert::mapping::*;
use crate::pid::symbols::SymbolLibrary;
use document::{Document, Handle};
use iced::{Element, Task};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};
mod parts;
use parts::{Change, Parts, Pending};
mod view;
pub(crate) use view::view;

#[derive(Clone, Debug)]
pub enum Message {
    FromReview,
    FromBatch,
    Select(usize),
    Filter(String),
    FindSource(String),
    ExcludeText,
    RestoreText,
    Query(String),
    Pick(usize),
    Range(Scope),
    Intent(String),
    Reason(String),
    Zoom(f32),
    ToggleReference,
    CompareRows(bool),
    FindGroup(String),
    InspectGroup(usize),
    Locate,
    Preview,
    Ignore,
    Missing,
    RequestPart,
    DraftPart,
    PartStatus,
    MarkPart,
    ClearParts,
    PreviewParts,
    /// From the trusted workshop integration only. Never deserialize a
    /// mapping file or a palette parameter into a current approval.
    WorkshopResult(Box<workshop::Workshop>),
    Restore,
    Cancel,
    Commit,
    Undo,
    Save,
    Refresh,
    Csv,
    Preset,
    UsePreset,
    ClearPreset,
    Reload,
    Revert,
}

type TabVersion = (u64, u64, u64, u64, bool);

fn tab_version(app: &OpenCADStudio, i: usize) -> TabVersion {
    let t = &app.tabs[i];
    (
        t.id,
        t.edit_revision,
        t.scene.geometry_epoch,
        t.scene.block_epoch,
        t.dirty,
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Stamp {
    batch: u64,
    tab: u64,
    inputs: u64,
    versions: Vec<TabVersion>,
    catalogue: Vec<Target>,
}
fn stamp(app: &OpenCADStudio) -> Stamp {
    Stamp {
        batch: app.pid_shell.batch_convert.generation,
        tab: app.tabs.get(app.active_tab).map_or(0, |t| t.id),
        inputs: app.pid_shell.input_generation,
        versions: app
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.is_start)
            .map(|(i, _)| tab_version(app, i))
            .collect(),
        catalogue: targets(&app.pid_symbols),
    }
}

#[derive(Default)]
pub struct State {
    rows: Vec<Source>,
    book: Book,
    store: Store,
    ts: Vec<Target>,
    project_choices: BTreeMap<String, Target>,
    filter: String,
    find_source: String,
    query: String,
    pos: usize,
    pick: Option<usize>,
    scope: Option<Scope>,
    intent: String,
    reason: String,
    zoom: f32,
    reference_open: bool,
    rows_view: bool,
    group_query: String,
    note: String,
    pending: Option<(Stamp, Box<Pending>)>,
    parts: Parts,
    undo: Option<Undo>,
    versions: BTreeMap<PathBuf, String>,
    documents: BTreeMap<PathBuf, Arc<Document>>,
    live: BTreeMap<PathBuf, LiveReview>,
    pub(super) serial: u64,
    pub(super) locate: Option<(PathBuf, u64)>,
    generation: u64,
    library_error: Option<String>,
    restore_error: Option<String>,
    batch: bool,
}
// Keep the pre-mapping state of open drawings, including unsaved manual tags
// and topology. Replaying from disk here would silently discard those edits.
#[derive(Clone)]
struct LiveReview {
    version: TabVersion,
    base: Arc<Document>,
    dirty: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Replay {
    Open,
    Apply,
    Switch,
}

fn author_choice<'a>(book: &'a Book, s: &Source) -> Option<&'a Decision> {
    book.get(s)
        .filter(|d| matches!(d.choice, Choice::Ignore(_) | Choice::Bound(_)))
}

struct StagedSheet {
    base: Option<Arc<Document>>,
    path: PathBuf,
    tab: Option<usize>,
    mapped: Option<Arc<Document>>,
}

struct Undo {
    paths: BTreeSet<PathBuf>,
    live: BTreeMap<PathBuf, LiveReview>,
    book: Book,
    documents: BTreeMap<PathBuf, Arc<Document>>,
    originals: Vec<(usize, Document, bool)>,
    drafts: BTreeMap<String, Draft>,
    stamp: Stamp,
}
impl State {
    pub(super) fn invalidate(&mut self) {
        *self = Self {
            serial: self.serial.wrapping_add(1),
            ..Self::default()
        };
    }
    fn check_store(&self) -> Result<(), String> {
        if let Some(error) = &self.restore_error {
            return Err(error.clone());
        }
        if self.rows.is_empty() && self.store.path.as_os_str().is_empty() {
            return Ok(());
        }
        self.store.check_version()
    }

    fn checked_tab(&self, app: &OpenCADStudio, path: &Path) -> Result<Option<usize>, String> {
        self.check(app, path)?;
        let tab = export_modal::matching_tab(app, path);
        if let (Some(i), Some(live)) = (tab, self.live.get(path)) {
            if live.version != tab_version(app, i) {
                return Err("图纸已变更，不覆盖后续编辑，请重新核对".into());
            }
        }
        Ok(tab)
    }

    fn import_source_bindings(&self, app: &OpenCADStudio, book: &mut Book) {
        let mut tabs = BTreeMap::new();
        for s in self
            .rows
            .iter()
            .filter(|s| !self.batch || s.is_review_valve())
        {
            let tab = *tabs
                .entry(&s.path)
                .or_insert_with(|| export_modal::matching_tab(app, &s.path));
            if let Some(i) = tab {
                let base = self
                    .live
                    .get(&s.path)
                    .map_or(&app.tabs[i].scene.document, |v| v.base.as_ref());
                book.import_binding(base, s);
            } else {
                book.import_frozen_binding(s);
            }
        }
    }

    // An embedded choice predates the first in-memory mapping snapshot.
    // Never guess the original type from the target, or reuse the very
    // decision that the reviewer is clearing as the baseline.
    #[cfg(not(target_arch = "wasm32"))]
    fn clear_embedded(
        &self,
        path: &Path,
        doc: &mut Document,
        sources: &[&Source],
    ) -> Result<(), String> {
        use crate::pid::persist::PidAuthor;
        let (mut source, _) =
            batch_convert::load_version(path, self.versions.get(path).map(String::as_str))?;
        if !crate::io::pid_convert::promote::is_reviewed(&source) {
            crate::io::pid_convert::promote_sheet_to_author(&mut source, &Default::default())?;
        }
        for s in sources {
            let h = Handle::new(s.handle);
            let Some(current) = PidAuthor::load(doc, h) else {
                continue;
            };
            let mut prior =
                PidAuthor::load(&source, h).ok_or("缺少可核对的原图对象，请逐例重新选型")?;
            if has_mapping_evidence(&source, s.handle) {
                return Err("原图含旧映射，缺少未映射版本，请逐例重新选型".into());
            }
            if current.tag_source == "manual" {
                prior.tag = current.tag;
                prior.tag_source = current.tag_source;
            }
            let mut props = if prior.props.trim().is_empty() {
                serde_json::json!({})
            } else {
                serde_json::from_str::<serde_json::Value>(&prior.props)
                    .map_err(|_| "原图属性损坏，已取消恢复")?
            };
            let current = serde_json::from_str::<serde_json::Value>(&current.props)
                .map_err(|_| "对象属性损坏，已取消恢复")?;
            let values = current.as_object().ok_or("对象属性格式无效，已取消恢复")?;
            let target = props
                .as_object_mut()
                .ok_or("原图属性格式无效，已取消恢复")?;
            for (key, value) in values {
                if !key.starts_with('_') {
                    target.insert(key.clone(), value.clone());
                }
            }
            prior.props = props.to_string();
            prior.store(doc, h);
        }
        crate::io::pid_convert::promote::sync_author_after_edit(doc);
        Ok(())
    }

    // Rebuild only sheets whose effective author choices changed. Text-only
    // actions and unchanged exceptions must not replace a tab or bump its epoch.
    fn stage(
        &self,
        app: &OpenCADStudio,
        next: &Book,
        paths: &BTreeSet<PathBuf>,
        replay: Replay,
    ) -> Result<Vec<StagedSheet>, String> {
        let mut staged = Vec::new();
        for path in paths {
            let tab = self.checked_tab(app, path)?;
            let prior = self.live.get(path);
            let base = tab.map(|i| prior.map_or(&app.tabs[i].scene.document, |v| v.base.as_ref()));
            let mut active = false;
            let mut changed = false;
            let mut clear = Vec::new();
            for s in self.rows.iter().filter(|s| s.path == *path && !s.is_text()) {
                let new = author_choice(next, s);
                let old = author_choice(&self.book, s);
                active |= new.is_some();
                changed |= old != new;
                if replay == Replay::Apply
                    && new.is_none()
                    && next.stale_reason(s).is_none()
                    && (old.is_some() || self.book.stale_reason(s).is_some())
                {
                    if let Some(doc) = base {
                        if has_mapping_evidence(doc, s.handle) {
                            clear.push(s);
                        }
                    } else if s.has_embedded_binding() {
                        return Err("原图含旧映射，缺少未映射版本，请先定位并逐例重新选型".into());
                    }
                }
            }
            if clear.is_empty()
                && !changed
                && !(active && (replay == Replay::Open || !self.documents.contains_key(path)))
            {
                continue;
            }
            if replay == Replay::Switch
                && prior.is_none()
                && tab.is_some_and(|i| {
                    app.tabs[i].dirty
                        && !matches!(batch_convert::review_source(app, i), Some(Some(_)))
                })
            {
                return Err("图纸已变更，不覆盖后续编辑，请重新核对".into());
            }
            let mut restored = None;
            let mapped = if active || !clear.is_empty() {
                let mut doc = if let Some(doc) = base {
                    doc.clone()
                } else {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        batch_convert::load_version(
                            path,
                            self.versions.get(path).map(String::as_str),
                        )?
                        .0
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        return Err("请先打开图纸".into());
                    }
                };
                if !clear.is_empty() {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        self.clear_embedded(path, &mut doc, &clear)?;
                        restored = Some(Arc::new(doc.clone()));
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        return Err("请先打开未映射的原图".into());
                    }
                }
                materialize(&mut doc, path, &self.rows, next, &app.pid_symbols)?;
                Some(Arc::new(doc))
            } else {
                None
            };
            staged.push(StagedSheet {
                path: path.clone(),
                tab,
                mapped,
                base: restored,
            });
        }
        for path in paths {
            self.checked_tab(app, path)?;
        }
        Ok(staged)
    }

    fn install(
        &mut self,
        app: &mut OpenCADStudio,
        staged: Vec<StagedSheet>,
        paths: BTreeSet<PathBuf>,
        next: Book,
    ) {
        let mut undo = Undo {
            paths,
            live: self.live.clone(),
            book: std::mem::replace(&mut self.book, next),
            documents: self.documents.clone(),
            originals: Vec::new(),
            drafts: self.store.data.drafts.clone(),
            stamp: stamp(app),
        };
        for StagedSheet {
            path,
            tab,
            mapped,
            base,
        } in staged
        {
            let prior = self.live.remove(&path);
            self.documents.remove(&path);
            if let Some(doc) = &mapped {
                self.documents.insert(path.clone(), doc.clone());
            }
            let Some(i) = tab else { continue };
            let dirty = app.tabs[i].dirty;
            let (doc, new_dirty) = match (&mapped, &prior) {
                (Some(doc), _) => ((**doc).clone(), true),
                (None, Some(live)) => ((*live.base).clone(), live.dirty),
                (None, None) => continue,
            };
            let original = std::mem::replace(&mut app.tabs[i].scene.document, doc);
            app.tabs[i].scene.bump_geometry();
            app.tabs[i].dirty = new_dirty;
            let (base, original_dirty) = match (base, prior) {
                (Some(base), _) => (base, true),
                (None, Some(v)) => (v.base, v.dirty),
                (None, None) => (Arc::new(original.clone()), dirty),
            };
            self.live.insert(
                path,
                LiveReview {
                    version: tab_version(app, i),
                    base,
                    dirty: original_dirty,
                },
            );
            undo.originals.push((i, original, dirty));
        }
        self.serial = self.serial.wrapping_add(1);
        undo.stamp = stamp(app);
        self.undo = Some(undo);
        app.refresh_properties();
    }

    fn rehydrate(&mut self, app: &OpenCADStudio) -> Result<(), String> {
        let paths = self
            .rows
            .iter()
            .filter(|s| !s.is_text() && self.book.get(s).is_some())
            .map(|s| s.path.clone())
            .collect();
        let staged = self.stage(app, &self.book, &paths, Replay::Open)?;
        self.documents = staged
            .into_iter()
            .filter_map(|v| Some((v.path, v.mapped?)))
            .collect();
        self.serial = self.serial.wrapping_add(1);
        Ok(())
    }

    fn selected(&self) -> Option<&Source> {
        self.rows.get(self.pos)
    }
    fn choose(&mut self, i: usize, lib: &SymbolLibrary) {
        self.pos = i;
        self.query.clear();
        self.reason.clear();
        self.intent.clear();
        self.pending = None;
        self.pick = None;
        self.scope = Some(Scope::Sheet);
        self.zoom = 1.;
        let Some(s) = self.rows.get(i) else { return };
        let key = draft_id(s);
        let decision = self.book.get(s);
        // Drafts carry the editor fields, but the saved exception still
        // determines which instance can be restored without changing peers.
        if s.review.is_some()
            || self.book.stale_reason(s).is_some()
            || decision.is_some_and(|d| d.exception || matches!(d.choice, Choice::Ignore(_)))
        {
            self.scope = Some(Scope::One);
        }
        if self.book.stale_reason(s).is_some() {
            self.intent = s.name.clone();
            return;
        }
        if let Some(d) = self.store.data.drafts.get(&key) {
            self.intent = d.intent.clone();
            self.reason = d.reason.clone();
            self.pick = self.ts.iter().position(|t| Some(t) == d.choice.as_ref());
            return;
        }
        if s.is_text() {
            if let Some(Decision {
                choice: Choice::Ignore(r),
                ..
            }) = decision
            {
                self.reason = r.clone();
            }
            return;
        }
        if let Some(d) = decision {
            self.reason = d.reason.clone();
            match &d.choice {
                Choice::Bound(t) => self.pick = self.ts.iter().position(|v| v == t),
                Choice::Ignore(r) => self.reason = r.clone(),
                Choice::ReviewAgain => {}
                Choice::Missing { intent, reason } => {
                    self.intent = intent.clone();
                    self.reason = reason.clone();
                }
            }
        } else {
            self.intent = if s.family.is_empty() {
                s.name.clone()
            } else {
                label(&s.family).into()
            };
            if let Some(t) = self
                .project_choices
                .get(&s.group())
                .filter(|_| s.review.is_none())
            {
                self.pick = self.ts.iter().position(|candidate| candidate == t);
                if self.pick.is_some() {
                    return;
                }
            }
            if self.book.review_status(s, lib, &self.ts) == "待确认" {
                if let Some(top) = recommend(s, lib, &self.ts, "").first() {
                    self.pick = self.ts.iter().position(|t| t == &top.target);
                }
            }
        }
    }
    fn selected_scope(&self) -> Scope {
        self.scope.unwrap_or(Scope::Sheet)
    }
    fn check(&self, app: &OpenCADStudio, path: &Path) -> Result<(), String> {
        check_library(app, path)?;
        if let Some(hash) = self.versions.get(path) {
            #[cfg(not(target_arch = "wasm32"))]
            if crate::io::recovery::sha256_file(path)? != *hash {
                return Err("源文件已换版，请重新识别".into());
            }
        }
        if let Some(i) = export_modal::matching_tab(app, path) {
            let tab = &app.tabs[i];
            if tab.history.pending.is_some() {
                return Err("请先完成当前图纸编辑".into());
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(fp) = &tab.disk_fingerprint {
                if crate::io::edit_lock::FileFingerprint::capture(path)
                    .ok()
                    .as_ref()
                    != Some(fp)
                {
                    return Err("图纸已换版，请重新打开".into());
                }
            }
        }
        Ok(())
    }
    pub(super) fn error(&self, app: &OpenCADStudio, path: &Path) -> Option<String> {
        if !self.versions.contains_key(path)
            || self.generation != app.pid_shell.batch_convert.generation
        {
            return check_library(app, path).err();
        }
        if let Err(problem) = self.check_store().and_then(|()| self.check(app, path)) {
            return Some(problem);
        }
        let catalogue = targets(&app.pid_symbols);
        let mut active = false;
        for s in self.rows.iter().filter(|s| s.path == path) {
            if let Some(reason) = self.book.stale_reason(s) {
                return Some(format!("图例映射冲突 · {} · {reason}，请逐例核对", s.name));
            }
            if s.is_text() {
                if self.book.get(s).is_some()
                    && export_modal::matching_tab(app, path)
                        .is_some_and(|i| !s.text_matches(&app.tabs[i].scene.document))
                {
                    return Some("图例映射冲突 · 原文已变化，请重新核对".into());
                }
                continue;
            }
            if s.needs_view_review()
                && !self
                    .book
                    .get(s)
                    .is_some_and(|d| matches!(d.choice, Choice::Bound(_)))
            {
                return Some("图例映射冲突 · 型式差异须逐例核对".into());
            }
            if let Some(reason) = &s.valve_hold {
                return Some(format!("图例映射冲突 · {} · {reason}", s.name));
            }
            if self.book.get(s).is_none()
                && !s.ignored
                && status(s, None, &app.pid_symbols, &catalogue) == "冲突"
            {
                return Some(format!("图例映射 · {} 存在候选冲突，请定位并核对", s.name));
            }
            if let Some(d) = self.book.get(s) {
                active = true;
                if let Some(msg) = issue(s, d, &app.pid_symbols, &catalogue) {
                    return Some(format!("图例映射 · {} · {msg}", s.name));
                }
                if matches!(d.choice, Choice::Ignore(_)) && s.is_review_valve() {
                    let tab = export_modal::matching_tab(app, path);
                    let doc = tab
                        .map(|i| &app.tabs[i].scene.document)
                        .or_else(|| self.documents.get(path).map(AsRef::as_ref));
                    if doc.is_none_or(|doc| {
                        crate::pid::persist::PidAuthor::load(doc, Handle::new(s.handle)).is_some()
                    }) {
                        return Some("忽略记录与图纸不一致，请重新核对".into());
                    }
                }
                if let Choice::Bound(t) = &d.choice {
                    if let Some(i) = export_modal::matching_tab(app, path) {
                        let doc = &app.tabs[i].scene.document;
                        if !binding_matches(doc, s, d)
                            || crate::pid::persist::PidAuthor::load(doc, Handle::new(s.handle))
                                .is_none_or(|a| a.type_code != t.kind)
                        {
                            return Some(format!(
                                "{} 的图纸对象与映射版本不一致，请重新核对",
                                s.name
                            ));
                        }
                    } else if self
                        .snapshot(path)
                        .is_none_or(|doc| !binding_matches(&doc, s, d))
                    {
                        return Some("映射尚未应用到当前图纸，请重新核对".into());
                    }
                }
            }
        }
        if active && self.library_error.is_some() {
            return Some("元件库无法读取，请重试".into());
        }
        None
    }
    pub(super) fn warning(&self, path: &Path) -> Option<String> {
        let count = self
            .rows
            .iter()
            .filter(|s| {
                s.path == path
                    && self
                        .book
                        .get(s)
                        .is_some_and(|d| matches!(d.choice, Choice::Missing { .. }))
            })
            .count();
        (count > 0).then(|| format!("{count} 处待补库，保留原有交付语义"))
    }
    pub(super) fn snapshot(&self, path: &Path) -> Option<Arc<Document>> {
        self.documents.get(path).cloned()
    }
    pub(super) fn retire(&mut self) {
        self.pending = None;
        self.invalidate_marked_parts();
    }
    fn writable(app: &OpenCADStudio) -> Result<(), String> {
        if app.read_only || app.collab.readonly {
            return Err("当前只读，请切换至可编辑会话".into());
        }
        if app.pid_shell.batch_convert.running || app.pid_shell.export_modal.running {
            return Err("请等待识别或导出完成".into());
        }
        Ok(())
    }
    fn preview(&mut self, app: &OpenCADStudio, choice: Option<Choice>) -> Result<(), String> {
        Self::writable(app)?;
        self.pending = None;
        self.check_store()?;
        if self.library_error.is_some() && matches!(choice, Some(Choice::Bound(_))) {
            return Err("元件库读取失败，请重试或登记待补库".into());
        }
        let selected = self.selected().ok_or("请先选择来源")?;
        if selected.is_text() {
            if export_modal::matching_tab(app, &selected.path)
                .is_some_and(|i| !selected.text_matches(&app.tabs[i].scene.document))
            {
                return Err("原文已变化，请重新识别".into());
            }
            let excluded = matches!(
                self.book.get(selected).map(|d| &d.choice),
                Some(Choice::Ignore(_))
            );
            if (excluded && choice.is_some())
                || (!excluded && choice.is_none() && self.book.stale_reason(selected).is_none())
            {
                return Err("原文状态已变化，请重新核对".into());
            }
        }
        let preview = self.book.preview(
            &self.rows,
            self.pos,
            self.selected_scope(),
            choice,
            self.reason.clone(),
        )?;
        let now = stamp(app);
        if self.ts != now.catalogue {
            return Err("元件库已变更，请刷新元件库".into());
        }
        let mut paths = BTreeSet::new();
        for &i in &preview.affected {
            let s = &self.rows[i];
            if let Some(d) = &preview.decision {
                validate(s, d, &app.pid_symbols, &self.ts)?;
            }
            if paths.insert(&s.path) {
                self.check(app, &s.path)?;
            }
        }
        self.clear_part_selection();
        self.pending = Some((now, Box::new(preview.into())));
        Ok(())
    }
    fn commit(&mut self, app: &mut OpenCADStudio) -> Result<(), String> {
        Self::writable(app)?;
        let (before, p) = self.pending.take().ok_or("请重新预览")?;
        if before != stamp(app) {
            return Err("图纸、批次或元件库已变更，请重新预览".into());
        }
        self.check_store()?;
        let mut next = self.book.clone();
        match &p.change {
            Change::Mapping(preview) => next.apply(&self.rows, preview)?,
            Change::Parts(plan) => self.apply_parts(app, plan, &mut next)?,
        }
        let affected: BTreeSet<_> = p
            .affected
            .iter()
            .map(|&i| self.rows[i].path.clone())
            .collect();
        let staged = self.stage(app, &next, &affected, Replay::Apply)?;
        self.check_store()?;
        self.install(app, staged, affected, next);
        self.clear_part_selection();
        for &i in &p.affected {
            self.store.data.drafts.remove(&draft_id(&self.rows[i]));
        }
        self.note = format!(
            "已处理 {} 处，保护 {} 处。可撤销或保存映射。",
            p.affected.len(),
            p.protected
        );
        self.filter.clear();
        if p.decision.is_none()
            || self.selected().is_some_and(Source::is_text)
            || (matches!(p.change, Change::Parts(_)) && p.affected.contains(&self.pos))
        {
            self.choose(self.pos, &app.pid_symbols);
        }
        Ok(())
    }
    fn undo(&mut self, app: &mut OpenCADStudio) -> Result<(), String> {
        Self::writable(app)?;
        self.pending = None;
        self.check_store()?;
        let old = self.undo.as_ref().ok_or("没有可撤销的映射")?;
        for path in &old.paths {
            self.check(app, path)?;
        }
        if stamp(app) != old.stamp {
            return Err("图纸或库已变更，不覆盖后续编辑".into());
        }
        let old = self.undo.take().unwrap();
        self.live = old.live;
        for (i, doc, dirty) in old.originals {
            app.tabs[i].scene.document = doc;
            app.tabs[i].scene.bump_geometry();
            app.tabs[i].dirty = dirty;
            if let Some(live) = app.tabs[i]
                .current_path
                .as_ref()
                .and_then(|p| self.live.get_mut(p))
            {
                live.version = tab_version(app, i);
            }
        }
        self.documents = old.documents;
        self.book = old.book;
        self.store.data.drafts = old.drafts;
        self.serial += 1;
        self.choose(self.pos, &app.pid_symbols);
        app.refresh_properties();
        self.note = "已撤销整次映射".into();
        Ok(())
    }
    fn switch_book(
        &mut self,
        app: &mut OpenCADStudio,
        mut next: Store,
        save: bool,
    ) -> Result<(), String> {
        self.pending = None;
        let mut book = next.data.book.clone();
        self.import_source_bindings(app, &mut book);
        let mut paths = BTreeSet::new();
        for s in &self.rows {
            if self.book.get(s).is_some()
                || self.book.stale_reason(s).is_some()
                || book.get(s).is_some()
                || book.stale_reason(s).is_some()
            {
                paths.insert(s.path.clone());
            }
            if save
                && (self.book.get(s) != book.get(s)
                    || self.book.stale_reason(s) != book.stale_reason(s))
            {
                next.data.drafts.remove(&draft_id(s));
            }
        }
        paths.extend(self.documents.keys().cloned());
        let staged = self.stage(app, &book, &paths, Replay::Switch)?;
        if staged.iter().any(|v| v.tab.is_some()) {
            Self::writable(app)?;
        }
        // The only fallible write happens after all sheets passed validation
        // and before changing any tab, undo snapshot or in-memory decision.
        next.check_version()?;
        if save {
            next.save(next.data.clone())?;
        }
        self.install(app, staged, paths, book);
        self.store = next;
        self.parts = Parts::default();
        self.restore_error = None;
        if !save {
            self.undo = None;
        }
        self.filter.clear();
        Ok(())
    }
    fn open_file(&mut self) -> Result<(), String> {
        let Some(first) = self.rows.first() else {
            return Ok(());
        };
        let name = if self.batch {
            ".autopid-batch-mapping.json".to_string()
        } else {
            format!(
                "{}.mapping.json",
                first.path.file_name().unwrap_or_default().to_string_lossy()
            )
        };
        let path = first.path.with_file_name(name);
        self.store.path = path.clone();
        self.store = Store::open(path)?;
        self.book = self.store.data.book.clone();
        self.restore_error = None;
        Ok(())
    }
    fn save(&mut self) -> Result<(), String> {
        if let Some(error) = &self.restore_error {
            return Err(error.clone());
        }
        let s = self.selected().ok_or("请先选择图纸")?;
        let key = draft_id(s);
        if self.store.path.as_os_str().is_empty() {
            return Err("请重新加载映射文件".into());
        }
        let mut file = self.store.data.clone();
        file.drafts.insert(
            key,
            Draft {
                choice: self.pick.and_then(|i| self.ts.get(i).cloned()),
                intent: self.intent.clone(),
                reason: self.reason.clone(),
            },
        );
        if file.book != self.book {
            file.history.push(file.book.clone());
            file.book = self.book.clone();
        }
        self.store.save(file)?;
        self.note = format!("已保存 · {}", self.store.path.display());
        Ok(())
    }
}

pub(super) fn from_current(app: &mut OpenCADStudio, batch: bool) {
    let bc = &app.pid_shell.batch_convert;
    let mut state = std::mem::take(&mut app.pid_shell.mapping);
    let tab = &app.tabs[app.active_tab];
    let current = tab.current_path.clone();
    let handle = tab
        .scene
        .selected_handles_in_order()
        .first()
        .copied()
        .or(app.pid_shell.review.selected_queue_handle);
    let keep = state.generation == bc.generation
        && !state.rows.is_empty()
        && ((batch && state.batch)
            || (!batch
                && current
                    .as_ref()
                    .is_some_and(|p| state.versions.contains_key(p))));
    if !keep {
        state = State {
            ts: targets(&app.pid_symbols),
            batch,
            generation: bc.generation,
            serial: state.serial + 1,
            ..Default::default()
        };
        if batch {
            state.rows = bc.mapping_sources.clone();
            state.versions = bc.source_versions.clone();
        } else if !tab.is_start {
            if let Some(path) = current.clone() {
                #[cfg(not(target_arch = "wasm32"))]
                match crate::io::recovery::sha256_file(&path) {
                    Ok(hash) => {
                        state.rows = review_scan(&tab.scene.document, &path, &hash);
                        state.versions.insert(path, hash);
                    }
                    Err(e) => state.note = e,
                }
            } else {
                state.note = "请将图纸保存为 DWG 或 DXF 后再建立映射".into();
            }
        }
        if let Some(path) =
            std::env::var_os(crate::pid::symbols::SYMBOLS_ENV).filter(|v| !v.is_empty())
        {
            if SymbolLibrary::from_path(Path::new(&path)).is_err() {
                state.library_error =
                    Some("配置的元件库无法读取，请检查后刷新。现有元件仅供查看。".into());
            }
        }
        if let Err(e) = state.open_file() {
            state.restore_error = Some(e.clone());
            state.note = e
        }
        let mut book = std::mem::take(&mut state.book);
        state.import_source_bindings(app, &mut book);
        state.book = book;
        if state.rows.iter().any(|s| state.book.get(s).is_some()) {
            if let Err(e) = state.rehydrate(app) {
                state.note = format!("已保存的映射需要复核 · {e}");
            }
        }
        if let Some(root) = project_root(&state.rows) {
            match Store::open(root.join("pid-legend-rules.json")) {
                Ok(rules) => {
                    state.project_choices =
                        reusable_rules(&state.rows, &rules.data, &app.pid_symbols, &state.ts)
                            .into_iter()
                            .collect()
                }
                Err(e) => state.note = e,
            }
        }
        state.choose(0, &app.pid_symbols);
    }
    if !batch {
        if let Some(i) = state.rows.iter().position(|s| {
            Some(&s.path) == current.as_ref()
                && handle.is_some_and(|h| {
                    s.members.contains(&h.value()) || s.labels.contains(&h.value())
                })
        }) {
            if state.pos != i {
                state.filter.clear();
                state.find_source.clear();
                state.choose(i, &app.pid_symbols);
            }
        }
    }
    app.pid_shell.mapping = state;
    if !keep && !batch {
        on_review(app);
    }
}

/// Look for saved decisions when opening a preflight, even on the fast path.
/// Leave documents with no mapping history on their existing conversion path.
pub(super) fn prepare_export(app: &mut OpenCADStudio, scope: &export_modal::ExportScope) {
    let batch = &app.pid_shell.batch_convert;
    let state = &app.pid_shell.mapping;
    match scope {
        export_modal::ExportScope::Batch => {
            if batch.running || batch.mapping_sources.is_empty() {
                return;
            }
            let first = &batch.mapping_sources[0];
            if state.generation == batch.generation && state.batch && !state.rows.is_empty() {
                return;
            }
            if batch
                .mapping_sources
                .iter()
                .any(Source::has_embedded_binding)
                || first
                    .path
                    .with_file_name(".autopid-batch-mapping.json")
                    .try_exists()
                    .unwrap_or(true)
            {
                from_current(app, true);
            }
        }
        export_modal::ExportScope::SingleTab(i) if *i == app.active_tab => {
            let Some(path) = app.tabs.get(*i).and_then(|t| t.current_path.as_deref()) else {
                return;
            };
            if state.versions.contains_key(path) {
                return;
            }
            let Some(name) = path.file_name() else { return };
            let file = path.with_file_name(format!("{}.mapping.json", name.to_string_lossy()));
            let doc = &app.tabs[*i].scene.document;
            if file.try_exists().unwrap_or(true)
                || doc
                    .model_space_entities()
                    .any(|entity| has_mapping_evidence(doc, entity.common().handle.value()))
            {
                from_current(app, false);
            }
        }
        _ => {}
    }
}

/// Recolouring invalidates render caches, including scene epochs used by the
/// mapping guard. Only a preview or undo valid *before* this synchronous,
/// display-only refresh may follow the new epochs. Real edits stay stale.
pub(super) fn refresh_canvas_colours(app: &mut OpenCADStudio) {
    let state = &app.pid_shell.mapping;
    if state.pending.is_none() && state.undo.is_none() {
        app.use_pid_canvas();
        return;
    }
    let before = stamp(app);
    app.use_pid_canvas();
    let after = stamp(app);
    let state = &mut app.pid_shell.mapping;
    if let Some((prior, _)) = &mut state.pending {
        if *prior == before {
            *prior = after.clone();
        }
    }
    if let Some(undo) = &mut state.undo {
        if undo.stamp == before {
            undo.stamp = after;
        }
    }
}

pub(super) fn entered(app: &mut OpenCADStudio) {
    let bc = &app.pid_shell.batch_convert;
    let active = app
        .tabs
        .get(app.active_tab)
        .and_then(|t| t.current_path.as_ref());
    let switched = !app.pid_shell.mapping.batch
        && active.is_some_and(|p| !app.pid_shell.mapping.versions.contains_key(p));
    if app.pid_shell.mapping.rows.is_empty()
        || bc.generation != app.pid_shell.mapping.generation
        || switched
    {
        from_current(app, !bc.results.is_empty());
    }
}

pub(super) fn on_review(app: &mut OpenCADStudio) {
    let Some(tab) = app.tabs.get(app.active_tab) else {
        return;
    };
    let Some(path) = tab.current_path.clone() else {
        return;
    };
    let i = app.active_tab;
    if let Some(doc) = app.pid_shell.mapping.snapshot(&path) {
        if !app.read_only
            && !app.collab.readonly
            && app.pid_shell.mapping.generation == app.pid_shell.batch_convert.generation
            && !app.pid_shell.mapping.live.contains_key(&path)
            && app.pid_shell.mapping.check_store().is_ok()
            && app.pid_shell.mapping.check(app, &path).is_ok()
            && (!tab.dirty || matches!(batch_convert::review_source(app, i), Some(Some(_))))
        {
            let dirty = app.tabs[i].dirty;
            let base = Arc::new(std::mem::replace(
                &mut app.tabs[i].scene.document,
                (*doc).clone(),
            ));
            app.tabs[i].scene.bump_geometry();
            app.tabs[i].dirty = true;
            let version = tab_version(app, i);
            app.pid_shell.mapping.live.insert(
                path.clone(),
                LiveReview {
                    version,
                    base,
                    dirty,
                },
            );
        }
    }
    if let Some((p, h)) = app.pid_shell.mapping.locate.take() {
        if p == path {
            let focus = app
                .pid_shell
                .mapping
                .selected()
                .filter(|s| s.path == p && s.handle == h && s.review.is_some())
                .map(Source::focus_handles);
            if let Some(focus) = focus {
                let handles: Vec<_> = focus.into_iter().map(Handle::new).collect();
                app.pid_shell.review.selected_queue_handle = Some(Handle::new(h));
                let scene = &mut app.tabs[i].scene;
                scene.deselect_all();
                scene.select_entities(&handles);
                let _ = scene.zoom_to_entities(&handles);
                app.refresh_properties();
            } else {
                review::select_and_focus_handle(app, Handle::new(h));
            }
        }
    }
}
fn draft_id(s: &Source) -> String {
    if s.is_text() || s.is_review_valve() {
        s.review_key()
    } else {
        s.id()
    }
}
fn matches_filter(s: &Source, status: &str, filter: &str, query: &str) -> bool {
    let visible = filter.is_empty()
        || filter == status
        || (filter == s.review_state()
            && !matches!(status, "已排除" | "已确认" | "已忽略" | "已失效"))
        || (filter == "纯文字" && s.is_text())
        || (filter == "阀门" && s.is_review_valve());
    if !visible || query.trim().is_empty() {
        return visible;
    }
    let file = s.path.file_name().unwrap_or_default().to_string_lossy();
    let content = format!(
        "{file} {} {} {} {} {} {} {} {}",
        s.name,
        s.family,
        s.tag,
        s.layer,
        s.review_state(),
        s.valve_label(),
        s.drawing_style(),
        s.review
            .as_ref()
            .map(|r| r.row.raw.join(" "))
            .unwrap_or_default()
    )
    .to_lowercase();
    query
        .split_whitespace()
        .all(|q| content.contains(&q.to_lowercase()))
}
fn check_library(app: &OpenCADStudio, path: &Path) -> Result<(), String> {
    let Some(dir) = path.parent() else {
        return Ok(());
    };
    crate::pid::engineering::verify(dir, &app.pid_symbols)
}
fn operate(app: &mut OpenCADStudio, state: &mut State, m: Message) -> Result<(), String> {
    if matches!(
        m,
        Message::RequestPart
            | Message::DraftPart
            | Message::PartStatus
            | Message::MarkPart
            | Message::ClearParts
            | Message::PreviewParts
    ) {
        state.pending = None;
        if app.pid_shell.current() != Some(PidScreen::LegendMapping) {
            return Err("请在图例映射页选择来源后再操作".into());
        }
    }
    if matches!(m, Message::Refresh | Message::Undo) {
        state.invalidate_marked_parts();
    }
    if app.pid_shell.batch_convert.generation != state.generation {
        return Err("批次已变化，请重新进入图例映射".into());
    }
    if matches!(
        m,
        Message::Preview
            | Message::Commit
            | Message::Ignore
            | Message::ExcludeText
            | Message::RestoreText
            | Message::Missing
            | Message::Restore
            | Message::Undo
            | Message::Save
            | Message::Preset
            | Message::ClearPreset
            | Message::UsePreset
            | Message::Revert
    ) {
        State::writable(app)?;
    }
    let lib = &app.pid_symbols;
    match m {
        Message::WorkshopResult(result) => state.receive_workshop(app, result)?,
        Message::RequestPart => state.request_part(app)?,
        Message::DraftPart => state.draft_part(app)?,
        Message::PartStatus => state.part_status()?,
        Message::MarkPart => state.mark_part(app)?,
        Message::ClearParts => {
            state.clear_marked_parts();
            state.note = "已清空补绑选择。请逐项选择，或重新指定应用范围。".into();
        }
        Message::PreviewParts => state.preview_parts(app)?,
        Message::CompareRows(rows) => state.rows_view = rows,
        Message::ToggleReference => state.reference_open = !state.reference_open,
        Message::FindGroup(query) => state.group_query = query,
        Message::Select(i) | Message::InspectGroup(i) => {
            let inspect = matches!(m, Message::InspectGroup(_));
            let s = state.rows.get(i).ok_or("来源已变化，请重新选择")?;
            if !matches_filter(
                s,
                state.book.review_status(s, lib, &state.ts),
                &state.filter,
                &state.find_source,
            ) {
                state.filter.clear();
                state.find_source.clear();
            }
            if !inspect || i != state.pos {
                state.choose(i, lib);
            }
            if inspect {
                state.rows_view = false;
            }
        }
        msg @ (Message::Filter(_) | Message::FindSource(_)) => {
            match msg {
                Message::Filter(f) => state.filter = f,
                Message::FindSource(q) => state.find_source = q,
                _ => unreachable!(),
            }
            if let Some(i) = state.rows.iter().position(|s| {
                matches_filter(
                    s,
                    state.book.review_status(s, lib, &state.ts),
                    &state.filter,
                    &state.find_source,
                )
            }) {
                state.choose(i, lib)
            } else {
                state.pos = state.rows.len();
                state.pending = None;
            }
        }
        msg @ (Message::ExcludeText | Message::RestoreText) => {
            if !state.selected().is_some_and(Source::is_text) {
                return Err("请先选择未归属原文".into());
            }
            state.scope = Some(Scope::One);
            state.preview(
                app,
                matches!(msg, Message::ExcludeText)
                    .then(|| Choice::Ignore(state.reason.trim().to_owned())),
            )?
        }
        Message::Query(v) => {
            state.query = v;
            state.pending = None;
        }
        Message::Pick(i) => {
            state.pick = Some(i);
            state.pending = None;
        }
        Message::Range(v) => {
            state.clear_part_selection();
            state.scope = Some(v);
            state.pending = None;
        }
        Message::Reason(v) => {
            state.reason = v;
            state.pending = None;
        }
        Message::Intent(v) => {
            state.intent = v;
            state.pending = None;
        }
        Message::Zoom(z) => state.zoom = (state.zoom * z).clamp(0.25, 8.),
        Message::Preview => {
            let t = state
                .pick
                .and_then(|i| state.ts.get(i))
                .ok_or("请选择具体元件及适用类型")?;
            state.preview(app, Some(Choice::Bound(t.clone())))?
        }
        Message::Missing => state.preview(
            app,
            Some(Choice::Missing {
                intent: state.intent.clone(),
                reason: state.reason.clone(),
            }),
        )?,
        Message::Ignore => state.preview(app, Some(Choice::Ignore(state.reason.clone())))?,
        Message::Restore => state.preview(app, None)?,
        Message::Cancel => state.pending = None,
        Message::Commit => state.commit(app)?,
        Message::Undo => state.undo(app)?,
        Message::Save => {
            State::writable(app)?;
            for path in state
                .rows
                .iter()
                .filter(|s| {
                    state.book.get(s).is_some()
                        || state
                            .selected()
                            .is_some_and(|selected| selected.path == s.path)
                })
                .map(|s| &s.path)
                .collect::<BTreeSet<_>>()
            {
                state.check(app, path)?;
            }
            state.save()?;
        }
        Message::Refresh => {
            state.pending = None;
            let resolved = state
                .rows
                .first()
                .and_then(|r| r.path.parent())
                .map(crate::pid::engineering::resolve)
                .transpose()?
                .flatten();
            if let Some(lib) = resolved {
                app.pid_symbols = lib;
            } else if let Some(p) = std::env::var_os(crate::pid::symbols::SYMBOLS_ENV) {
                match SymbolLibrary::from_path(Path::new(&p)) {
                    Ok(next) => app.pid_symbols = next,
                    Err(e) => {
                        state.library_error = Some(e.to_string());
                        return Err("元件库无法读取，保留旧库，请重试".into());
                    }
                }
            }
            state.library_error = None;
            state.ts = targets(&app.pid_symbols);
            state.serial += 1;
            state.choose(state.pos, &app.pid_symbols);
            state.note = "已刷新，失效绑定及新增候选请逐项复核".into();
        }
        Message::Csv => {
            let dir = state.store.path.parent().ok_or("尚无来源目录")?;
            let path = dir.join(format!(
                "缺件清单-{}.csv",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis()
            ));
            let csv = missing_csv(&state.rows, &state.book, lib, &state.ts);
            use std::io::Write;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .and_then(|mut f| f.write_all(csv.as_bytes()))
                .map_err(|e| e.to_string())?;
            state.note = format!("已导出 · {}", path.display());
        }
        Message::Preset | Message::UsePreset | Message::ClearPreset => {
            State::writable(app)?;
            let root = project_root(&state.rows).ok_or("请先将图纸关联至同一个工程目录")?;
            let mut project = Store::open(root.join("pid-legend-rules.json"))?;
            let s = state.selected().ok_or("请选择符号")?;
            if s.is_text()
                || s.needs_view_review()
                || s.valve_hold.is_some()
                || state.book.stale_reason(s).is_some()
            {
                return Err("该项须逐例核对，不能复用项目规则".into());
            }
            let k = s.group();
            match m {
                Message::Preset => {
                    let Some(Decision {
                        choice: Choice::Bound(t),
                        exception: false,
                        ..
                    }) = state.book.get(s)
                    else {
                        return Err("请先确认本图或本批同组映射".into());
                    };
                    if !state.ts.contains(t) {
                        return Err("元件已失效".into());
                    }
                    let mut f = project.data.clone();
                    f.rules.insert(k.clone(), t.clone());
                    project.save(f)?;
                    state.project_choices.insert(k, t.clone());
                    state.note = "已明确保存到本项目".into()
                }
                Message::ClearPreset => {
                    let mut f = project.data.clone();
                    f.rules.remove(&k);
                    project.save(f)?;
                    state.project_choices.remove(&k);
                    state.note = "已移除本组项目规则".into();
                }
                _ => {
                    let target = project.data.rules.get(&k).ok_or("本组暂无项目预设")?;
                    state.preview(app, Some(Choice::Bound(target.clone())))?;
                }
            }
        }
        Message::Reload => {
            state.pending = None;
            state.parts = Parts::default();
            let next = Store::open(state.store.path.clone())?;
            state.switch_book(app, next, false)?;
            state.choose(state.pos, &app.pid_symbols);
        }
        Message::Revert => {
            State::writable(app)?;
            state.pending = None;
            state.check_store()?;
            let mut file = state.store.data.clone();
            file.book = file.history.pop().ok_or("没有旧版映射记录")?;
            let mut next = state.store.clone();
            next.data = file;
            state.switch_book(app, next, true)?;
            state.choose(state.pos, &app.pid_symbols);
            state.note = "已恢复旧版记录，请复核后重新预检".into();
        }
        _ => {}
    }
    Ok(())
}
pub(crate) fn update(app: &mut OpenCADStudio, m: Message) -> Task<AppMessage> {
    if matches!(m, Message::FromReview | Message::FromBatch) {
        from_current(app, matches!(m, Message::FromBatch));
        app.show_pid_screen(PidScreen::LegendMapping);
    } else if matches!(m, Message::Locate) {
        let state = &mut app.pid_shell.mapping;
        let Some(s) = state.selected().cloned() else {
            return Task::none();
        };
        state.locate = Some((s.path.clone(), s.handle));
        if let Some(i) = app
            .pid_shell
            .batch_convert
            .results
            .iter()
            .position(|r| r.path == s.path)
        {
            return batch_convert::open_sheet_in_review(app, i);
        }
        if let Some(i) = export_modal::matching_tab(app, &s.path) {
            let t = app.update(AppMessage::TabSwitch(i));
            app.show_pid_screen(PidScreen::Review);
            return t;
        }
    } else {
        let mut state = std::mem::take(&mut app.pid_shell.mapping);
        if !matches!(
            m,
            Message::ToggleReference | Message::CompareRows(_) | Message::FindGroup(_)
        ) {
            state.note.clear();
        }
        if let Err(msg) = operate(app, &mut state, m) {
            if state
                .pending
                .as_ref()
                .is_some_and(|(_, p)| matches!(p.change, Change::Parts(_)))
            {
                state.pending = None;
            }
            state.note = msg
        }
        app.pid_shell.mapping = state;
    }
    Task::none()
}

#[derive(Clone)]
pub(super) struct MappedDocument(pub Arc<Document>);
impl std::fmt::Debug for MappedDocument {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MappedDocument")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_selection_keeps_per_instance_exceptions() {
        let lib = SymbolLibrary::load(include_str!("../../../../assets/pid-symbols.json")).unwrap();
        let mut state = State::default();
        for handle in [1, 2] {
            state.rows.push(Source {
                handle,
                path: PathBuf::from("source.dxf"),
                ..Default::default()
            });
        }
        let first = &state.rows[0];
        assert_eq!(first.group(), state.rows[1].group());
        state.store.data.drafts.insert(
            first.id(),
            Draft {
                intent: "待核用途".into(),
                reason: "草稿说明".into(),
                ..Default::default()
            },
        );
        let mut decision = Decision {
            choice: Choice::Ignore("图例".into()),
            exception: false,
            reason: "已保存说明".into(),
            group: first.group(),
        };
        for (choice, exception, one) in [
            (Choice::Ignore("图例".into()), false, true),
            (
                Choice::Missing {
                    intent: "阀门".into(),
                    reason: "待补".into(),
                },
                true,
                true,
            ),
            (
                Choice::Missing {
                    intent: "阀门".into(),
                    reason: "待补".into(),
                },
                false,
                false,
            ),
        ] {
            decision.choice = choice;
            decision.exception = exception;
            state
                .book
                .items
                .insert(state.rows[0].id(), decision.clone());
            state.choose(0, &lib);
            assert_eq!(state.reason, "草稿说明");
            assert_eq!(state.intent, "待核用途");
            let preview = state
                .book
                .preview(&state.rows, 0, state.selected_scope(), None, String::new())
                .unwrap();
            assert_eq!(preview.affected, if one { vec![0] } else { vec![0, 1] });
            state.choose(1, &lib);
            assert_eq!(state.selected_scope(), Scope::Sheet);
        }
    }
}

#[cfg(test)]
mod comparison_tests {
    use super::*;

    #[test]
    fn comparison_views_keep_draft_and_selection_until_the_batch_changes() {
        let _guard = crate::headless_ui_lock();
        let mut app = OpenCADStudio::new_for_test();
        let mut state = State {
            generation: app.pid_shell.batch_convert.generation,
            rows: vec![Source {
                name: "阀门 A".to_owned(),
                ..Default::default()
            }],
            intent: "手动阀".into(),
            reason: "复查方向".into(),
            scope: Some(Scope::One),
            query: "valve".into(),
            zoom: 1.25,
            ..Default::default()
        };
        assert!(!state.rows_view && !state.reference_open);
        for m in [
            Message::ToggleReference,
            Message::CompareRows(true),
            Message::FindGroup("阀".into()),
            Message::InspectGroup(0),
        ] {
            operate(&mut app, &mut state, m).unwrap();
        }
        assert!(!state.rows_view && state.reference_open);
        assert_eq!(state.pos, 0);
        assert_eq!(state.intent, "手动阀");
        assert_eq!(state.reason, "复查方向");
        assert_eq!(state.query, "valve");
        assert_eq!(state.group_query, "阀");
        assert_eq!(state.zoom, 1.25);
        assert_eq!(state.selected_scope(), Scope::One);
        state.invalidate();
        assert!(!state.rows_view && !state.reference_open);
        assert!(state.group_query.is_empty());
    }

    #[test]
    fn desktop_recolouring_keeps_only_current_mapping_guards() {
        let _guard = crate::headless_ui_lock();
        let mut app = OpenCADStudio::new_for_test();
        assert!(app.show_pid_screen(PidScreen::Editor));
        let active = app.active_tab;
        assert!(!app.tabs[active].is_start);
        let prior = stamp(&app);
        app.pid_shell.mapping.undo = Some(Undo {
            paths: Default::default(),
            live: Default::default(),
            drafts: Default::default(),
            stamp: prior.clone(),
            book: Book::default(),
            documents: BTreeMap::new(),
            originals: Vec::new(),
        });
        let toggle = || AppMessage::PidShell(Shell::ToggleTheme);
        let _ = app.update(toggle());
        let dark = stamp(&app);
        assert_ne!(dark, prior, "theme repainted a real drawing");
        assert_eq!(app.pid_shell.mapping.undo.as_ref().unwrap().stamp, dark);
        app.tabs[active].scene.bump_geometry();
        let _ = app.update(toggle());
        let mut state = std::mem::take(&mut app.pid_shell.mapping);
        assert_eq!(state.undo.as_ref().unwrap().stamp, dark);
        assert!(
            state.undo(&mut app).is_err(),
            "must not overwrite later edits"
        );
    }
}
