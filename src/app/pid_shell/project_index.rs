//! One read-only working set for the properties ledger, engineering checks and handoff.
//! Open tabs win over disk. A failed member rejects the entire scope, never a partial package.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use super::{
    properties,
    style::{action_button, ButtonTone},
    Message,
};
use crate::app::{Message as AppMessage, OpenCADStudio};
use crate::pid::project_index as model;
use crate::pid::type_lib::TypeLib;
use crate::pid::{drc, graph_data, master_data};
use document::Document;
use iced::widget::{row, text};
use iced::{alignment, Element};

const MAX_DRAWINGS: usize = 256;
const MAX_PROJECT_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_MARKER_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Scope { #[default] Current, OpenTabs, AllProject }
impl Scope {
    pub fn label(self) -> &'static str {
        match self { Self::Current => "当前图纸", Self::OpenTabs => "已打开图纸", Self::AllProject => "全项目" }
    }
}

#[derive(Default)]
pub struct State { pub scope: Scope, cache: RefCell<Option<Cache>> }
struct Cache { stamp: u64, watch: Vec<PathBuf>, value: Result<Arc<Snapshot>, String> }

#[derive(Debug)]
pub struct Snapshot {
    pub scope: Scope,
    pub summaries: Vec<model::DrawingSummary>,
    // Captured from the same open/file document as its summary, including cold publication.
    // A CAD sheet with no P&ID records must not be confused with a truly empty drawing.
    pub(super) populated_drawings: BTreeSet<String>,
    pub waivers: Vec<(String, Vec<drc::Waiver>)>,
    pub index: Option<model::ProjectIndex>,
    pub(super) rows: Vec<properties::ObjectRow>,
    tabs: BTreeMap<String, u64>,
    masters: Vec<master_data::Resolved>,
}

impl Snapshot {
    pub(super) fn tab_for(&self, drawing: &str) -> Option<u64> {
        self.tabs.get(drawing).copied()
    }

    // Keep E03's cross-drawing write guard even though E04 now reports damaged data per sheet.
    pub(super) fn check_batch_masters(&self) -> Result<(), String> {
        if self.scope != Scope::Current {
            for (drawing, master) in self.summaries.iter().zip(&self.masters) {
                if let master_data::Resolved::Unreadable { error, .. } = master {
                    return Err(format!("{} 主数据不可读：{error}", drawing.drawing_id));
                }
            }
        }
        Ok(())
    }

    pub fn report(&self, app: &OpenCADStudio, trigger: drc::Trigger) -> drc::CheckReport {
        let rules = app.pid_shell.tag_rules.effective_ruleset();
        let types = app
            .pid_symbols
            .catalogue()
            .map(|c| c.types.clone())
            .unwrap_or_else(TypeLib::embedded);
        let scope = drc::Scope {
            kind: if self.scope == Scope::Current {
                drc::ScopeKind::Drawing
            } else {
                drc::ScopeKind::Project
            },
            drawing_id: (self.scope == Scope::Current)
                .then(|| self.summaries[0].drawing_id.clone()),
            pbs: None,
            cross_drawing: self.index.is_some(),
        };
        let run = |drawings: &[model::DrawingSummary],
                   others: &[model::DrawingSummary],
                   master: &master_data::Resolved| {
            let mut report = drc::check(&drc::CheckInput {
                rules: &rules,
                master,
                types: &types,
                drawings,
                index: self.index.as_ref(),
                others,
                waivers: &self.waivers,
                trigger,
                scope: scope.clone(),
            });
            for notice in &mut report.notices {
                let reason = match notice.code.as_str() {
                    "MASTERDATA_UNREADABLE" => "主数据损坏或不可读，必检缺失",
                    "MASTERDATA_NOT_CONFIGURED" => "主数据未配置",
                    "PROJECT_RULES_SKIPPED" if self.scope == Scope::Current => "当前范围不适用",
                    _ => continue,
                };
                let ids = drawings
                    .iter()
                    .map(|d| d.drawing_id.as_str())
                    .collect::<Vec<_>>()
                    .join("、");
                notice.message = format!("{ids} · {reason}。{}", notice.message);
            }
            report
        };
        if self.masters.iter().all(|m| *m == self.masters[0]) {
            return run(&self.summaries, &[], &self.masters[0]);
        }
        // Explicitly assembled tabs can have different drawing-embedded standards. Do not
        // lend the active drawing's master data to its neighbours; the index is still shared.
        let mut combined = None::<drc::CheckReport>;
        for (i, m) in self.masters.iter().enumerate() {
            let others: Vec<_> = self.summaries.iter().enumerate().filter(|(j, _)| *j != i)
                .map(|(_, s)| s.clone()).collect();
            let next = run(std::slice::from_ref(&self.summaries[i]), &others, m);
            if let Some(report) = combined.as_mut() {
                report.summary.errors += next.summary.errors;
                report.summary.warnings += next.summary.warnings;
                report.summary.infos += next.summary.infos;
                report.summary.waived += next.summary.waived;
                report.summary.objects += next.summary.objects;
                report.summary.rules_run += next.summary.rules_run;
                report.summary.rules_skipped += next.summary.rules_skipped;
                report.blocked |= next.blocked;
                report.elapsed_ms += next.elapsed_ms;
                report.results.extend(next.results);
                report.stale_waivers.extend(next.stale_waivers);
                for n in next.notices { if !report.notices.contains(&n) { report.notices.push(n); } }
            } else { combined = Some(next); }
        }
        let mut report = combined.expect("nonempty working set");
        report.results.sort_by(|a, b| (&a.severity, &a.rule_id, &a.object.drawing_id, &a.object_key)
            .cmp(&(&b.severity, &b.rule_id, &b.object.drawing_id, &b.object_key)));
        report
    }
}

pub fn scope_bar(app: &OpenCADStudio) -> Element<'_, AppMessage> {
    let scope = app.pid_shell.project_index.scope;
    let theme = app.pid_shell.theme;
    let mut line = row![text("范围").size(12)].spacing(6).align_y(alignment::Vertical::Center);
    for choice in [Scope::Current, Scope::OpenTabs, Scope::AllProject] {
        line = line.push(action_button(theme, choice.label(), None,
            if choice == scope { ButtonTone::Secondary } else { ButtonTone::Subtle },
            Some(AppMessage::PidShell(Message::ProjectScope(choice)))));
    }
    let detail = match snapshot(app) {
        Ok(s) => format!("{} 张图纸", s.summaries.len()),
        Err(e) => e,
    };
    line.push(text(detail).size(12)).into()
}

pub(super) fn set_scope(app: &mut OpenCADStudio, scope: Scope) {
    app.pid_shell.project_index.scope = scope;
    app.pid_shell.properties.selected.clear();
    app.pid_shell.properties.preview_open = false;
    app.pid_shell.validation.waiving = None;
    app.pid_shell.validation.waiver_reason.clear();
    app.pid_shell.validation.notice = None;
    app.pid_shell.validation.error = None;
    app.pid_shell.validation.last_report = None;
}

fn path_of(app: &OpenCADStudio, i: usize) -> Option<&Path> {
    let tab = &app.tabs[i];
    tab.current_path.as_deref().or_else(|| tab.scene.document.source_path.as_deref().map(Path::new))
}

fn linked(m: &fs::Metadata) -> bool {
    #[cfg(windows)] {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 { return true; }
    }
    m.file_type().is_symlink()
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn create_empty(dir: &Path) -> Result<(), String> {
    use std::io::Write;
    let root = checked_path(dir)?;
    if root.parent().is_none()
        || fs::read_dir(&root)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
    {
        return Err("请选择本机空文件夹，已有项目请直接选择文件夹导入。".into());
    }
    let path = root.join(master_data::PROJECT_FILE);
    let marker = serde_json::json!({"version": master_data::PROJECT_FILE_VERSION, "drawings": []});
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .map_err(|e| format!("无法新建项目，请检查目录权限或换用空文件夹。{e}"))?;
    file.write_all(marker.to_string().as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("写入失败，请检查项目标记文件后再试。{e}"))
}

fn checked_path(p: &Path) -> Result<PathBuf, String> {
    if !p.is_absolute() || p.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!("路径必须是明确的本地绝对路径：{}", p.display()));
    }
    #[cfg(windows)] {
        use std::path::Prefix;
        if matches!(p.components().next(), Some(Component::Prefix(k)) if !matches!(k.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))) {
            return Err("全项目只读取本机磁盘上的工程目录".into());
        }
    }
    for ancestor in p.ancestors() {
        let metadata = fs::symlink_metadata(ancestor).map_err(|e| format!("{}：{e}", ancestor.display()))?;
        if linked(&metadata) { return Err(format!("工程范围不跟随链接或重解析点：{}", ancestor.display())); }
    }
    fs::canonicalize(p).map_err(|e| format!("{}：{e}", p.display()))
}

// Compare already-open locations lexically first: a tab on another volume or network share
// must never be canonicalized just because this local project is selected.
fn location(p: &Path) -> String {
    #[cfg(windows)] { return p.as_os_str().to_string_lossy().trim_start_matches(r"\\?\").replace('/', "\\").to_lowercase(); }
    #[cfg(not(windows))] { p.as_os_str().to_string_lossy().into_owned() }
}

pub(super) fn editable(app:&OpenCADStudio, tab:u64, tag:&str) -> bool {
    let Some(t)=app.tabs.iter().find(|t| !t.is_start && t.id==tab) else {return false;};
    if t.recovery_save_as_required {return false;}
    #[cfg(not(target_arch="wasm32"))]
    if t.edit_lock_conflict {return false;}
    let session=app.drawing_sessions.iter().find(|s|s.tab==tab).map(|s|&s.state)
        .or_else(||(app.collab.document==Some(tab) || (app.collab.document.is_none() &&
            app.tabs.get(app.active_tab).is_some_and(|t|t.id==tab))).then_some(&app.collab));
    !session.is_some_and(|s|s.readonly || s.claims.get(tag).is_some_and(|who|who!=&s.user_id))
}

fn normalized(p: &Path) -> PathBuf {
    let p = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    #[cfg(windows)] { return PathBuf::from(p.as_os_str().to_string_lossy().to_lowercase()); }
    #[cfg(not(windows))] { p }
}

type FileStamp = Result<(u64, Option<std::time::SystemTime>, bool, bool), std::io::ErrorKind>;
fn file_stamp(p: &Path) -> FileStamp {
    fs::symlink_metadata(p).map(|m|(m.len(),m.modified().ok(),linked(&m),m.is_dir())).map_err(|e|e.kind())
}
#[derive(Default)]
struct Watch(BTreeMap<PathBuf, FileStamp>);
impl Watch {
    fn push(&mut self, path: PathBuf) {
        let seen=file_stamp(&path);
        self.0.entry(path).or_insert(seen);
    }
}

fn stamp(app: &OpenCADStudio, watch: &[PathBuf]) -> u64 {
    let mut h = DefaultHasher::new();
    app.pid_symbols
        .catalogue()
        .map(|c| &c.revision)
        .hash(&mut h);
    app.pid_symbols.unavailable.hash(&mut h);
    let scope = app.pid_shell.project_index.scope;
    scope.hash(&mut h);
    app.tabs.get(app.active_tab).map(|t| t.id).hash(&mut h);
    app.pid_shell.tag_rules.disabled_rules.hash(&mut h);
    for (i, t) in app.tabs.iter().enumerate().filter(|(i, t)| !t.is_start && (scope != Scope::Current || *i == app.active_tab)) {
        (t.id, t.edit_revision, t.scene.geometry_epoch, t.scene.block_epoch, path_of(app, i), &t.tab_title,t.recovery_save_as_required).hash(&mut h);
        let d = &t.scene.document;
        for k in [master_data::PID_AUTHOR_MASTERDATA, graph_data::PID_AUTHOR_TOPOLOGY,
                  graph_data::PID_AUTHOR_CONNECTORS, drc::PID_AUTHOR_DRC_WAIVERS] {
            let r = d.xrecord(d.header.model_space_block_handle, k);
            r.map(|v| v.entries.len()).hash(&mut h);
            if let Some(r) = r { for entry in &r.entries { entry.value.as_string().hash(&mut h); } }
        }
    }
    for p in watch {
        p.hash(&mut h);
        file_stamp(p).hash(&mut h);
    }
    h.finish()
}

pub fn snapshot(app: &OpenCADStudio) -> Result<Arc<Snapshot>, String> {
    if let Some(cache) = app.pid_shell.project_index.cache.borrow().as_ref() {
        if stamp(app, &cache.watch) == cache.stamp { return cache.value.clone(); }
    }
    fresh_snapshot(app)
}

pub fn fresh_snapshot(app: &OpenCADStudio) -> Result<Arc<Snapshot>, String> {
    let mut watch = Watch::default();
    if let Some(path) = std::env::var_os(crate::pid::symbols::SYMBOLS_ENV) { watch.push(path.into()); }
    let value = assemble(app, &mut watch).map(Arc::new);
    if watch.0.iter().any(|(p,before)|file_stamp(p)!=*before) {
        app.pid_shell.project_index.cache.replace(None);
        return Err("工程范围在读取期间发生变化，请重试；未采用不完整快照。".into());
    }
    let watch:Vec<_>=watch.0.into_keys().collect();
    let fingerprint = stamp(app, &watch);
    app.pid_shell.project_index.cache.replace(Some(Cache { stamp: fingerprint, watch, value: value.clone() }));
    value
}

struct Member { id: String, file: Option<PathBuf>, pbs: Option<String>, tab: Option<usize> }

fn open_member(app: &OpenCADStudio, i: usize, watch: &mut Watch) -> Result<Member, String> {
    let path = path_of(app, i);
    let (id, pbs) = match path.and_then(|p| Some((p.parent()?, p.file_name()?.to_str()?))) {
        Some((dir, name)) => {
            watch.push(dir.join(master_data::PROJECT_FILE));
            model::drawing_of(dir, name).map_err(|e| format!("{name}：{e}"))?
        }
        None => (app.tabs[i].tab_display_name(), None),
    };
    Ok(Member { id, pbs, file: path.map(Path::to_path_buf), tab: Some(i) })
}

fn project_members(app: &OpenCADStudio, watch: &mut Watch) -> Result<(PathBuf, Vec<Member>), String> {
    let current = path_of(app, app.active_tab).ok_or("全项目需要先打开已保存并归属项目的 DWG 图纸")?;
    let parent = current.parent().ok_or("当前图纸没有工程目录")?;
    watch.push(parent.into());
    let marker = parent.join(master_data::PROJECT_FILE);
    watch.push(marker.clone());
    let root = checked_path(parent)?;
    if root.parent().is_none() { return Err("不能把整个磁盘当作项目目录".into()); }
    let marker_path = checked_path(&marker).map_err(|e| format!("需要当前图纸旁的 pid-project.json：{e}"))?;
    let mm = fs::metadata(&marker_path).map_err(|e| e.to_string())?;
    if !mm.is_file() || mm.len() > MAX_MARKER_BYTES { return Err("工程标记不是有效的普通小文件".into()); }
    let cfg = master_data::project_file_on_disk(&marker_path).map_err(|e| e.to_string())?.ok_or("找不到工程标记")?;
    // A dangling link can disappear from list_drawings()'s regular-file filter: reject it first.
    let mut names = BTreeSet::new();
    let mut total = 0u64;
    for entry in fs::read_dir(&root).map_err(|e| format!("工程目录：{e}"))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let name = path.file_name().and_then(|x| x.to_str()).ok_or("项目里有无法识别的文件名")?;
        if name.starts_with('.') || name.starts_with("~$") || !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dwg")) {continue;}
        watch.push(path.clone());
        let m = fs::symlink_metadata(&path).map_err(|e| format!("{name}：{e}"))?;
        if linked(&m) || !m.is_file() { return Err(format!("{name} 不是项目内可直接读取的普通图纸")); }
        if !names.insert(name.to_lowercase()) { return Err(format!("图纸文件名重复：{name}")); }
        total = total.saturating_add(m.len());
        if names.len() > MAX_DRAWINGS || total > MAX_PROJECT_BYTES { return Err("工程范围超过 256 张或 2 GiB 上限，请改选已打开图纸".into()); }
    }
    if let Some(items) = cfg.get("drawings").and_then(|v| v.as_array()) {
        for item in items {
            let file = item.get("file").and_then(|x| x.as_str()).ok_or("工程清单的图纸项缺少文件名")?;
            if !(Path::new(file).components().count() == 1 && !file.contains(['/', '\\']) && names.contains(&file.to_lowercase())) {
                return Err(format!("工程清单图纸缺失或不在允许范围：{file}"));
            }
        }
    }
    let listed = model::list_drawings(&root).map_err(|e| e.to_string())?;
    let mut open = BTreeMap::new();
    for (i,t) in app.tabs.iter().enumerate().filter(|(_,t)|!t.is_start) {
        let Some(path) = path_of(app,i) else {continue};
        let Some(dir)=path.parent() else {continue;};
        if location(dir)!=location(parent) && location(dir)!=location(&root) {continue;}
        let Some(name)=path.file_name().and_then(|n|n.to_str()) else {continue;};
        if !names.contains(&name.to_lowercase()) {continue;}
        if open.insert(name.to_lowercase(), i).is_some() {return Err(format!("同一图纸有两份打开的编辑状态：{}",t.tab_display_name()));}
    }
    let mut members = Vec::with_capacity(listed.len());
    for draw in listed {
        let real = checked_path(&draw.path)?;
        if real.parent() != Some(root.as_path()) {return Err(format!("图纸不属于项目根：{}",draw.file));}
        let tab = open.get(&draw.file.to_lowercase()).copied();
        members.push(Member{id:draw.drawing_id,file:Some(real),pbs:draw.pbs,tab});
    }
    if !members.iter().any(|m|m.tab == Some(app.active_tab)) {return Err("当前图纸不在所选项目的有效 DWG 清单中".into());}
    Ok((root,members))
}

/// Ordinary GUI open may recover a partial drawing. A package must not: use the same DWG
/// reader, without recovery or external-reference resolution, and enforce strict diagnostics.
fn strict_document(path:&Path) -> Result<Document,String> {
    #[cfg(windows)] use std::os::windows::fs::OpenOptionsExt;
    let mut options=fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)] options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    let file=options.open(path).map_err(|e|e.to_string())?;
    let m=file.metadata().map_err(|e|e.to_string())?;
    if !m.is_file() || linked(&m) || m.len()>MAX_PROJECT_BYTES {return Err("不是可直接读取的普通工程图纸".into());}
    let mut reader=document::DwgReader::from_stream_with_options(std::io::BufReader::new(file),document::DwgReadOptions::default());
    let parsed=reader.read_with_stats().map_err(|e|e.to_string())?;
    if !parsed.stats.has_usable_drawing_data() || !parsed.stats.stream_completed || parsed.stats.recovered() || parsed.stats.skipped_source_records>0 {
        return Err("图纸含跳过、恢复或未完整读取的记录，请核实并另存完整图纸。".into());
    }
    Ok(parsed.document)
}

/// Unused block definitions and the bookkeeping of a blank DWG are not sheet content.
fn has_sheet_content(doc: &Document) -> bool {
    let drawn = |e: &document::EntityType| {
        !matches!(
            e,
            document::EntityType::Block(_)
                | document::EntityType::BlockEnd(_)
                | document::EntityType::Viewport(_)
        )
    };
    doc.model_space_entities().any(drawn)
        || doc
            .block_records
            .iter()
            .filter(|record| record.is_paper_space())
            .flat_map(|record| record.entity_handles.iter())
            .filter_map(|&h| doc.get_entity(h))
            .any(drawn)
}

fn assemble(app: &OpenCADStudio, watch: &mut Watch) -> Result<Snapshot, String> {
    if !app.tabs.get(app.active_tab).is_some_and(|t| !t.is_start) {
        return Err("请先打开一张图纸".into());
    }
    let scope = app.pid_shell.project_index.scope;
    let (root, mut members) = match scope {
        Scope::AllProject => project_members(app, watch)?,
        Scope::Current => (
            PathBuf::new(),
            vec![open_member(app, app.active_tab, watch)?],
        ),
        Scope::OpenTabs => (
            PathBuf::new(),
            app.tabs
                .iter()
                .enumerate()
                .filter(|(_, t)| !t.is_start)
                .map(|(i, _)| open_member(app, i, watch))
                .collect::<Result<Vec<_>, _>>()?,
        ),
    };
    if members.is_empty() || members.len() > MAX_DRAWINGS {
        return Err("范围必须包含 1 至 256 张图纸".into());
    }
    members.sort_by(|a, b| a.id.cmp(&b.id));
    let mut ids = BTreeSet::new();
    let mut files = BTreeSet::new();
    for m in &members {
        if m.id.trim().is_empty() || !ids.insert(m.id.trim().to_lowercase()) {
            return Err(format!("重复或无效的图号「{}」，请先明确图纸身份", m.id));
        }
        if let Some(p) = m.file.as_deref() {
            if !files.insert(normalized(p)) {
                return Err(format!("同一文件有多份打开状态：{}", p.display()));
            }
        }
    }
    let library = app.pid_symbols.clone();
    let mut verified = BTreeSet::new();
    for member in &members {
        if let Some(dir) = member.file.as_deref().and_then(Path::parent) {
            if verified.insert(dir) {
                crate::pid::engineering::verify(dir, &library)?;
            }
        }
    }
    let tolerance = app
        .pid_shell
        .tag_rules
        .effective_ruleset()
        .connect_tolerance;
    let mut snap = Snapshot {
        scope,
        summaries: Vec::new(),
        populated_drawings: BTreeSet::new(),
        waivers: Vec::new(),
        index: None,
        rows: Vec::new(),
        tabs: BTreeMap::new(),
        masters: Vec::new(),
    };
    for m in members {
        let owned;
        let (doc, source, tid) = match m.tab {
            Some(i) => {
                if app.tabs[i].recovery_save_as_required {
                    return Err(format!(
                        "{} 是恢复图纸，请先另存完整图纸后再进行工程校审或移交",
                        m.id
                    ));
                }
                (
                    &app.tabs[i].scene.document,
                    model::SummarySource::Open,
                    Some(app.tabs[i].id),
                )
            }
            None => {
                let file = m.file.as_deref().ok_or("未打开的图纸缺少路径")?;
                if checked_path(file)?.parent() != Some(root.as_path()) {
                    return Err(format!("图纸越出工程目录：{}", file.display()));
                }
                owned = strict_document(file)
                    .map_err(|e| format!("无法完整读取图纸 {}（{}）：{e}", m.id, file.display()))?;
                (&owned, model::SummarySource::File, None)
            }
        };
        let dir = m.file.as_deref().and_then(Path::parent);
        let master = master_data::resolve(doc, dir);
        snap.masters.push(master);
        if has_sheet_content(doc) {
            snap.populated_drawings.insert(m.id.clone());
        }
        if let Some(id) = tid {
            snap.tabs.insert(m.id.clone(), id);
        }
        properties::append_rows(&mut snap.rows, doc, &m.id, tid);
        snap.waivers.push((m.id.clone(), drc::waivers(doc)));
        snap.summaries.push(model::summarize(
            doc,
            &library,
            model::SummaryMeta {
                drawing_id: m.id,
                file: m
                    .file
                    .as_deref()
                    .and_then(Path::file_name)
                    .map(|n| n.to_string_lossy().into_owned()),
                pbs: m.pbs,
                source,
                fingerprint: None,
            },
            tolerance,
        ));
    }
    if scope != Scope::Current {
        snap.index =
            Some(model::build_index(&root, &snap.summaries, &[]).map_err(|e| e.to_string())?);
    }
    Ok(snap)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use document::{DxfVersion, EntityType, Handle};
    use document::entities::Circle;
    use crate::pid::{persist::PidAuthor, propagate::split_props};
    use crate::app::pid_shell::{PidScreen, validation};
    use serde_json::json;

    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            let p=std::env::temp_dir().join(format!("pid-scope-test-{}-{}",std::process::id(),
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
            fs::create_dir(&p).unwrap(); Self(p)
        }
        fn path(&self, name:&str)->PathBuf {self.0.join(name)}
        fn manifest(&self, third:Option<&str>) {
            let mut drawings=vec![json!({"file":"A.dwg","drawing_id":"P-01"}), json!({"file":"B.dwg","drawing_id":"P-02"})];
            if let Some(file)=third {drawings.push(json!({"file":file,"drawing_id":"P-03"}));}
            let data=json!({"version":1,"drawings":drawings,"master_data":master_data::defaults("HG/T 20519").to_json()});
            fs::write(self.path(master_data::PROJECT_FILE),serde_json::to_vec(&data).unwrap()).unwrap();
        }
    }
    impl Drop for Scratch { fn drop(&mut self) {
        for n in ["A.dwg","B.dwg","C.dwg",master_data::PROJECT_FILE] { let _=fs::remove_file(self.path(n)); }
        let _=fs::remove_dir(&self.0);
    }}

    fn single(tag:&str)->(Document,Handle) {
        let mut doc=Document::new();
        let mut circle=Circle::new(); circle.radius=2.0;
        let h=doc.add_entity(EntityType::Circle(circle)).unwrap();
        PidAuthor {type_code:"EQUIPMENT".into(),tag:tag.into(),tag_source:"manual".into(),tag_status:"ok".into(),
            props:r#"{"名称":"原值"}"#.into(),..Default::default()}.store(&mut doc,h);
        (doc,h)
    }
    fn start()->OpenCADStudio {
        let mut app=OpenCADStudio::new_for_test();
        assert!(app.show_pid_screen(PidScreen::Editor));
        app.pid_shell.tag_rules.disabled_rules.clear();
        app
    }
    fn tab(app:&mut OpenCADStudio,name:&str,doc:Document,path:Option<PathBuf>)->usize {
        let i=app.active_tab;
        let t=&mut app.tabs[i]; t.tab_title=name.into();
        t.scene.document=doc; t.scene.document.source_path=path.as_ref().map(|p|p.to_string_lossy().into_owned());
        t.current_path=path; t.scene.bump_geometry();i
    }
    fn scope(app:&mut OpenCADStudio,s:Scope){let _=app.update(AppMessage::PidShell(Message::ProjectScope(s)));}
    fn prop(app:&mut OpenCADStudio,m:properties::Message){let _=app.update(AppMessage::PidShell(Message::Properties(m)));}
    fn val(app:&mut OpenCADStudio,m:validation::Message){let _=app.update(AppMessage::PidShell(Message::Validation(m)));}
    fn name(app:&OpenCADStudio,i:usize,h:Handle)->String {
        split_props(&PidAuthor::load(&app.tabs[i].scene.document,h).unwrap().props).0["名称"].clone()
    }
    #[test]
    fn wave4_project_scope_open_precedence_and_fail_closed() {
        let _lock=crate::headless_ui_lock();
        let dir=Scratch::new();dir.manifest(None);
        let a=crate::io::save_to_bytes(&single("DISK-A").0,"dwg",DxfVersion::AC1032).unwrap();
        let b=crate::io::save_to_bytes(&single("P-401").0,"dwg",DxfVersion::AC1032).unwrap();
        fs::write(dir.path("A.dwg"),&a).unwrap();fs::write(dir.path("B.dwg"),&b).unwrap();
        let mut app=start();
        let i=tab(&mut app,"A",single("P-401").0,Some(dir.path("A.dwg")));
        app.tabs[i].dirty=true;
        scope(&mut app,Scope::AllProject);
        let set=snapshot(&app).expect("complete two-file scope");
        assert!(Arc::ptr_eq(&set,&snapshot(&app).unwrap()));
        assert_eq!(set.summaries.iter().map(|s|(&*s.drawing_id,s.source)).collect::<Vec<_>>(),
                   [("P-01",model::SummarySource::Open),("P-02",model::SummarySource::File)]);
        assert!(set.index.as_ref().unwrap().duplicates.iter().any(|d|d.tag=="P-401"));
        let checked=set.report(&app,drc::Trigger::BeforePublish);
        assert!(checked.scope.cross_drawing && checked.blocked);
        assert_eq!(checked.results.iter().filter(|r|r.rule_id=="DR-102").map(|r|r.object.drawing_id.as_str()).collect::<BTreeSet<_>>(),
                   BTreeSet::from(["P-01","P-02"]));
        assert_eq!(fs::read(dir.path("A.dwg")).unwrap(),a);
        assert_eq!(fs::read(dir.path("B.dwg")).unwrap(),b);
        assert!(app.tabs[i].dirty);
        dir.manifest(Some("missing.dwg"));
        assert!(fresh_snapshot(&app).err().unwrap().contains("missing.dwg"));
        dir.manifest(Some("../outside.dwg"));
        assert!(fresh_snapshot(&app).err().unwrap().contains("outside.dwg"));
        dir.manifest(None);
        fs::write(dir.path("B.dwg"),b"not a DWG").unwrap();
        assert!(fresh_snapshot(&app).err().unwrap().contains("P-02"));
        assert!(validation::display_report(&app).is_none());
        scope(&mut app,Scope::Current);
        assert_eq!(snapshot(&app).unwrap().summaries.len(),1);
        assert!(!snapshot(&app).unwrap().report(&app,drc::Trigger::OnDemand).scope.cross_drawing);
    }

    #[test]
    fn wave4_project_e03_edit_previews_all_tabs_and_undoes_one_group() {
        let _lock=crate::headless_ui_lock();
        let mut app=start();
        let (a,ha)=single("A-101");let ia=tab(&mut app,"A",a,None);
        let _=app.update(AppMessage::TabNew);
        let (b,hb)=single("B-101");let ib=tab(&mut app,"B",b,None);
        assert_eq!(ha,hb,"local handles collide by design");
        scope(&mut app,Scope::OpenTabs);
        prop(&mut app,properties::Message::ToggleSelectAll);
        assert_eq!(app.pid_shell.properties.selected.len(),2);
        prop(&mut app,properties::Message::ValueChanged("新值".into()));
        prop(&mut app,properties::Message::TogglePreview(true));
        app.collab.document=Some(app.tabs[ib].id);app.collab.readonly=true;
        prop(&mut app,properties::Message::ApplyBatch);
        assert!(app.pid_shell.properties.error.is_some());
        assert_eq!((name(&app,ia,ha),name(&app,ib,hb)),("原值".into(),"原值".into()));
        app.collab.readonly=false;app.collab.document=None;
        prop(&mut app,properties::Message::TogglePreview(true));
        prop(&mut app,properties::Message::ApplyBatch);
        assert!(app.pid_shell.properties.error.is_none(),"{:?}",app.pid_shell.properties.error);
        assert_eq!((name(&app,ia,ha),name(&app,ib,hb)),("新值".into(),"新值".into()));
        prop(&mut app,properties::Message::UndoLastBatch);
        assert!(app.pid_shell.properties.error.is_none(),"{:?}",app.pid_shell.properties.error);
        assert!(app.pid_shell.properties.last_undo.is_none());
        assert_eq!((name(&app,ia,ha),name(&app,ib,hb)),("原值".into(),"原值".into()));
    }

    #[test]
    fn wave4_project_e04_waiver_stays_on_its_named_drawing() {
        let _lock=crate::headless_ui_lock();let mut app=start();
        let i=tab(&mut app,"First",model::synthetic_drawing(20),None);
        let _=app.update(AppMessage::TabNew);let j=tab(&mut app,"Second",model::synthetic_drawing(20),None);
        let _=app.update(AppMessage::TabSwitch(i)); scope(&mut app,Scope::OpenTabs);
        assert!(app.show_pid_screen(PidScreen::Validation));
        let checked=validation::display_report(&app).unwrap();
        let r=checked.results.iter().find(|r|r.object.drawing_id=="Second" && r.severity!=drc::Severity::Error).expect("waivable synthetic rule");
        val(&mut app,validation::Message::WaiveOn{drawing:r.object.drawing_id.clone(),rule_id:r.rule_id.clone(),object_key:r.object_key.clone()});
        val(&mut app,validation::Message::WaiverReasonChanged("仪表已按图现场复核".into()));
        val(&mut app,validation::Message::SubmitWaiver);
        assert!(drc::waivers(&app.tabs[i].scene.document).is_empty());
        assert_eq!(drc::waivers(&app.tabs[j].scene.document).len(),1);
        assert_eq!(app.active_tab,i);
        let after=validation::display_report(&app).unwrap();
        assert!(after.results.iter().any(|x|x.object.drawing_id=="Second" && x.rule_id==r.rule_id && x.object_key==r.object_key && x.waived));
        assert!(after.results.iter().any(|x|x.object.drawing_id=="First" && x.rule_id==r.rule_id && x.object_key==r.object_key && !x.waived));
    }
}
