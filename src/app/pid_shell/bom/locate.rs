//! Bind a click to the exact evaluated register, then recheck the source
//! drawing and its model before changing the active editor tab.
use super::*;
use crate::pid::project_index::{DrawingSummary, ObjectKind};
use std::sync::Weak;

#[derive(Clone, Debug)]
pub(super) struct RowLink {
    pub kind: ObjectKind,
    pub type_code: String,
    pub tag: String,
    pub drawings: Vec<String>,
}

impl RowLink {
    pub(super) fn supported(&self) -> bool {
        matches!(
            self.kind,
            ObjectKind::Equipment
                | ObjectKind::Valve
                | ObjectKind::PipeLine
                | ObjectKind::Instrument
        )
    }

    pub(super) fn handle(&self, sheet: &DrawingSummary) -> Option<document::Handle> {
        if !self.supported() || !self.drawings.contains(&sheet.drawing_id) {
            return None;
        }
        let pipeline = self.kind == ObjectKind::PipeLine;
        let mut matches = sheet.objects.iter().filter(|obj| {
            obj.kind == self.kind
                && obj.tag == self.tag
                && (pipeline || obj.type_code == self.type_code)
        });
        let raw = match matches.next() {
            Some(obj) if pipeline || matches.next().is_none() => &obj.handle,
            None if pipeline => {
                &sheet
                    .segments
                    .iter()
                    .find(|seg| seg.line == self.tag)?
                    .handle
            }
            _ => return None,
        };
        crate::pid::topology::parse_handle(raw)
    }
}

#[derive(Debug, Clone)]
pub struct Request {
    source: Weak<Registers>,
    code: &'static str,
    row: usize,
    drawing: String,
}

impl Request {
    pub(super) fn new(
        source: Weak<Registers>,
        code: &'static str,
        row: usize,
        drawing: &str,
    ) -> Self {
        Self {
            source,
            code,
            row,
            drawing: drawing.into(),
        }
    }
}

pub(super) fn focus(app: &mut OpenCADStudio, request: Request) -> Result<(), String> {
    const STALE: &str = "清册引用已失效，图纸、范围或版本已变化。请重新核对当前清册后再定位。";
    let tables = preview(app)?;
    if !request.source.ptr_eq(&Arc::downgrade(&tables))
        || app.pid_shell.bom.selected_code != request.code
    {
        return Err(STALE.into());
    }
    let link = tables
        .books
        .iter()
        .find(|b| b.item.code == request.code)
        .and_then(|b| b.links.get(request.row))
        .ok_or(STALE)?;
    let snapshot = project_index::snapshot(app)?;
    let id = &request.drawing;
    let sheet = snapshot
        .summaries
        .iter()
        .find(|s| &s.drawing_id == id)
        .ok_or(STALE)?;
    let handle = link.handle(sheet).ok_or(STALE)?;
    let tab = snapshot.tab_for(id).ok_or_else(|| {
        format!(
            "图纸 {id}（{}）尚未打开。请先在编辑器打开该图，再从全项目清册定位。",
            sheet.file.as_deref().unwrap_or("未命名")
        )
    })?;
    let target = app
        .tabs
        .iter()
        .find(|t| t.id == tab && !t.is_start)
        .ok_or(STALE)?;
    if target.scene.document.get_entity(handle).is_none() {
        return Err(STALE.into());
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let (Some(path), Some(old)) = (&target.current_path, &target.disk_fingerprint) {
        if crate::io::edit_lock::FileFingerprint::capture(path)
            .as_ref()
            .ok()
            != Some(old)
        {
            return Err(format!(
                "图纸 {id} 已换版或无法读取。请先核对未保存的编辑并重新打开。"
            ));
        }
    }
    let fresh = project_index::fresh_snapshot(app)?;
    if fresh.tab_for(id) != Some(tab) || !fresh.summaries.iter().any(|d| d == sheet) {
        return Err(STALE.into());
    }
    super::super::editor::flow::focus(app, tab, handle);
    if app.tabs.get(app.active_tab).is_none_or(|t| t.id != tab)
        || !app.show_pid_screen(PidScreen::Editor)
    {
        return Err("无法切换到目标图纸，请先结束当前操作。".into());
    }
    Ok(())
}
