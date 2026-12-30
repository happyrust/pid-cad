//! Export one edited CAD copy with its verified companion files.
//! Working copies use author records only on a private snapshot. Author
//! copies persist those records and must pass the normal save gates.
use super::export::{SourceConflict, WorkingReview};
use super::*;
use crate::pid::PidAuthor;
use document::{Document, EntityType, Handle};
use std::collections::BTreeMap;

/// The editable CAD copy contains only the source drawing and one updated text.
/// This is deliberately separate from saving persistent author metadata.
pub(crate) struct WorkingCopy {
    pub(crate) drawing: Document,
    pub(crate) conflicts: Vec<SourceConflict>,
    pub(crate) label_handle: Handle,
    old: String,
    new: String,
    expected_text: String,
    original: Document,
    owner: Handle,
}

fn raw(e: &EntityType) -> Option<&str> {
    match e {
        EntityType::Text(t) => Some(&t.value),
        EntityType::MText(t) => Some(&t.value),
        _ => None,
    }
}

fn fresh(doc: &Document) -> bool {
    !super::promote::is_reviewed(doc)
        && !has_native_pid_semantics(doc)
        && crate::pid::graph_data::load(doc, "PID_E01_SHEET").is_none()
        && !doc.entities().any(|e| {
            e.common()
                .extended_data
                .get_record(crate::pid::persist::PID_AUTHOR_APP)
                .is_some()
        })
}

fn key(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn occurrences(doc: &Document) -> BTreeMap<(String, String), Vec<Handle>> {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for h in filter_author_handles(doc, "ALL") {
        let Some(a) = PidAuthor::load(doc, h) else {
            continue;
        };
        if !a.tag.trim().is_empty()
            && !matches!(
                a.topology.as_str(),
                crate::pid::topology::ROLE_CONNECTOR_IN | crate::pid::topology::ROLE_CONNECTOR_OUT
            )
        {
            groups.entry((a.type_code, a.tag)).or_default().push(h);
        }
    }
    groups
}

pub(crate) fn prepare(
    doc: &Document,
    opts: &ConvertOptions,
    old: &str,
    new: &str,
) -> Result<WorkingCopy, String> {
    if !fresh(doc) {
        return Err("工作副本须使用未升格的原图，已有编辑请使用普通保存。".into());
    }
    if old.is_empty()
        || new.len() > 64
        || !new.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        || !new.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || !new.bytes().any(|b| b.is_ascii_digit())
        || key(old) == key(new)
        || new.ends_with('-')
        || new.contains("--")
    {
        return Err("请输入不同的有效位号。".into());
    }
    let mut promoted = doc.clone();
    promote_sheet_to_author(&mut promoted, opts)?;
    let groups = occurrences(&promoted);
    let mut conflicts = Vec::new();
    let mut candidates = Vec::new();
    for ((ty, name), hs) in groups {
        if key(&name) == key(new) {
            return Err("新位号已存在。".into());
        }
        if key(&name) == key(old) {
            candidates.extend(hs.iter().copied());
        }
        if hs.len() > 1 {
            conflicts.push(SourceConflict {
                type_code: ty,
                tag: name,
                source_handles: hs.iter().map(|h| format!("{:X}", h.value())).collect(),
            });
        }
    }
    let [owner] = candidates.as_slice() else {
        return Err("原位号不存在或有多个对象，无法唯一定位。".into());
    };
    let mut author = PidAuthor::load(&promoted, *owner).ok_or("位号没有可编辑对象。")?;
    if author.tag != old || author.tag_status != "ok" || author.tag_source != "auto" {
        return Err("原位号不唯一或已修改。".into());
    }
    let props: serde_json::Value =
        serde_json::from_str(&author.props).map_err(|e| e.to_string())?;
    let h = props["_tag_handles"]
        .as_str()
        .and_then(|s| u64::from_str_radix(s, 16).ok())
        .map(Handle::new)
        .ok_or("仅支持有独立原文的单行位号。")?;
    if props["_source_tag"].as_str() != Some(old) || props.get("_reviewed_receiver").is_some() {
        return Err("位号与原图或审定对象不符。".into());
    }
    for e in doc.model_space_entities() {
        let Some(t) = raw(e) else {
            continue;
        };
        let clean = t.trim().trim_start_matches("%%U").trim_start_matches("%%u");
        let name = super::valve_notes::parse(clean).map_or(clean, |v| v.token);
        if key(name) == key(new)
            || super::recognize::expand_range_or_slash_tag(clean)
                .is_some_and(|tags| tags.iter().any(|v| key(v) == key(new)))
        {
            return Err("新位号已在原图文字中使用。".into());
        }
    }
    author.tag = new.to_owned();
    author.tag_source = "manual".into();
    author.store(&mut promoted, *owner);
    if sync_paired_canvas_tag_texts(&mut promoted) != [h] {
        return Err("无法安全地同步唯一一处位号原文。".into());
    }
    let expected_text = promoted
        .get_entity(h)
        .and_then(raw)
        .ok_or("缺少位号文字。")?
        .to_owned();
    let mut drawing = doc.clone();
    match drawing.get_entity_mut(h) {
        Some(EntityType::Text(t)) => t.value = expected_text.clone(),
        Some(EntityType::MText(t)) => t.value = expected_text.clone(),
        _ => return Err("原图文字句柄已失效。".into()),
    }
    Ok(WorkingCopy {
        drawing,
        conflicts,
        label_handle: h,
        old: old.into(),
        new: new.into(),
        expected_text,
        original: doc.clone(),
        owner: *owner,
    })
}

impl WorkingCopy {
    /// Require the same source handles, visible text and recognised geometry on
    /// cold open. The native save checks still run on the raw copy.
    pub(crate) fn export(
        &self,
        cold: &Document,
        name: &str,
        opts: &ConvertOptions,
    ) -> Result<DualConvertBundle, String> {
        if !fresh(cold)
            || cold.get_entity(self.label_handle).and_then(raw) != Some(self.expected_text.as_str())
            || cold.model_space_entities().count() != self.original.model_space_entities().count()
        {
            return Err("重新打开的图纸与位号工作副本不符。".into());
        }
        for e in self.original.model_space_entities() {
            let h = e.common().handle;
            let item = cold.get_entity(h).ok_or("重开图纸缺少原始实体。")?;
            if std::mem::discriminant(e) != std::mem::discriminant(item)
                || e.common().layer != item.common().layer
                || (h != self.label_handle && raw(e) != raw(item))
            {
                return Err(format!("重开后发现非目标文字或实体变化 {:X}", h.value()));
            }
        }
        let mut check = cold.clone();
        let initial = self
            .original
            .get_entity(self.label_handle)
            .and_then(raw)
            .ok_or("缺少原位号。")?;
        match check.get_entity_mut(self.label_handle) {
            Some(EntityType::Text(t)) => t.value = initial.to_owned(),
            Some(EntityType::MText(t)) => t.value = initial.to_owned(),
            _ => return Err("位号类型变更。".into()),
        }
        let recognize =
            |doc| recognise_sppid_sheet(doc, default_legend_class_map(), opts.thresholds);
        let rec = recognize(&self.original);
        let reopened = recognize(&check);
        let close = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1) <= 1e-4;
        if rec.symbols.len() != reopened.symbols.len()
            || rec.pipe_segments.len() != reopened.pipe_segments.len()
            || rec.title_block != reopened.title_block
            || rec.symbols.iter().zip(&reopened.symbols).any(|(a, b)| {
                a.entity_handle != b.entity_handle
                    || a.tag != b.tag
                    || a.sppid_class != b.sppid_class
                    || a.tag_handles != b.tag_handles
                    || a.member_handles != b.member_handles
                    || !close(a.at, b.at)
            })
            || rec
                .pipe_segments
                .iter()
                .zip(&reopened.pipe_segments)
                .any(|(a, b)| {
                    a.entity_handle != b.entity_handle
                        || a.layer != b.layer
                        || !close(a.start, b.start)
                        || !close(a.end, b.end)
                })
        {
            return Err("重开后识别对象或管段发生变化。".into());
        }
        let mut owners = rec.symbols.iter().enumerate().filter(|(_, s)| {
            s.entity_handle == Some(self.owner.value())
                && s.tag.as_deref() == Some(self.old.as_str())
                && s.tag_handles == [self.label_handle.value()]
        });
        let (idx, symbol) = owners.next().ok_or("找不到初始识别对象。")?;
        if owners.next().is_some() {
            return Err("位号属于多个对象。".into());
        }
        if !symbol.known
            || symbol.tier == ConfidenceTier::Low
            || (opts.min_tier == ConfidenceTier::High && symbol.tier != ConfidenceTier::High)
        {
            return Err("原位号未进入本次导出范围。".into());
        }
        super::valve_notes::check_rename(&self.old, &self.new)?;
        let input = super::export::RecognizedInput {
            sheet: rec,
            retag: Some((idx, self.new.clone())),
        };
        let mut drawable = self.original.clone();
        match drawable.get_entity_mut(self.label_handle) {
            Some(EntityType::Text(t)) => t.value = self.expected_text.clone(),
            Some(EntityType::MText(t)) => t.value = self.expected_text.clone(),
            _ => return Err("原文已失效。".into()),
        }
        let mut out = super::export::convert_recognized(&drawable, name, opts, Some(input))?;
        out.report.working_copy = Some(WorkingReview {
            old_tag: self.old.clone(),
            new_tag: self.new.clone(),
            label_handle: format!("{:X}", self.label_handle.value()),
            source_conflicts: self.conflicts.clone(),
            engineering_approved: false,
        });
        out.publish.coverage_json =
            serde_json::to_string_pretty(&out.report).map_err(|e| e.to_string())?;
        Ok(out)
    }
}

/// Make a new, independently verified CAD working copy and the five companion
/// files. Source conflicts stay in Coverage and in the unchanged source lettering.
pub fn export_working_copy(
    input: &std::path::Path,
    destination: &std::path::Path,
    opts: &ConvertOptions,
    old: &str,
    new: &str,
) -> Result<SheetReceipt, String> {
    export_copy(input, destination, opts, |doc, saved, stem| {
        let copy = prepare(&doc, opts, old, new)?;
        crate::io::save_as_version(&copy.drawing, saved, doc.version)
            .map_err(|e| format!("无法保存位号副本 {e:?}"))?;
        let cold = crate::io::load_file(saved)?;
        copy.export(&cold, stem, opts)
    })
}

/// Reproduce a single paired author edit through a real CAD save and cold open.
/// Keep the persistent author records, including the original drawing's save gates.
pub fn export_author_copy(
    input: &std::path::Path,
    destination: &std::path::Path,
    opts: &ConvertOptions,
    old: &str,
    new: &str,
) -> Result<SheetReceipt, String> {
    if old.trim().is_empty() || new.trim().is_empty() || old == new {
        return Err("请输入不同的有效位号。".into());
    }
    export_copy(input, destination, opts, |mut doc, saved, stem| {
        let first = promote_sheet_to_author(&mut doc, opts)?;
        let again = promote_sheet_to_author(&mut doc, opts)?;
        if first.pipe_segments_promoted == 0 || again.newly_promoted != 0 {
            return Err("non-idempotent or empty promotion".into());
        }
        let (owner, mut author) = {
            let mut candidates = doc.model_space_entities().filter_map(|e| {
                let h = e.common().handle;
                let a = PidAuthor::load(&doc, h)?;
                (a.tag == old || a.tag == new).then_some((h, a))
            });
            match (candidates.next(), candidates.next()) {
                (Some((h, a)), None) if a.tag == old => (h, a),
                _ => return Err("need one source tag and no target tag".into()),
            }
        };
        let props: serde_json::Value =
            serde_json::from_str(&author.props).map_err(|e| e.to_string())?;
        let label = props["_tag_handles"]
            .as_str()
            .and_then(|s| u64::from_str_radix(s, 16).ok())
            .map(Handle::new)
            .ok_or("missing source tag text")?;
        author.tag = new.into();
        author.tag_source = "manual".into();
        author.store(&mut doc, owner);
        let changed = sync_paired_canvas_tag_texts(&mut doc);
        if changed != [label] {
            return Err(format!("unexpected label changes {changed:?}"));
        }
        sync_author_after_edit(&mut doc);
        // Existing refusal audits distinguish a duplicate from an invocation
        // failure by checking that the freshly created bundle is empty.
        if let Err(err) = crate::io::save_as_version(&doc, saved, doc.version) {
            if matches!(
                crate::pid::propagate::gate_save(&doc),
                Err(crate::pid::propagate::PidError::Tag(
                    crate::pid::tag_engine::TagError::DuplicatedBlocksSave { .. }
                ))
            ) {
                std::fs::create_dir(destination).map_err(|e| e.to_string())?;
            }
            return Err(err);
        }
        let cold = crate::io::load_file(saved)?;
        if PidAuthor::load(&cold, owner).is_none_or(|a| a.tag != new)
            || cold.get_entity(label).and_then(raw) != doc.get_entity(label).and_then(raw)
        {
            return Err("edited tag lost on reopen".into());
        }
        let mut replay = opts.clone();
        replay.reviewed_new_receiver = None;
        save_author_document_to_dual(&cold, stem, &replay)
    })
}

fn export_copy(
    input: &std::path::Path,
    destination: &std::path::Path,
    opts: &ConvertOptions,
    build: impl FnOnce(Document, &std::path::Path, &str) -> Result<DualConvertBundle, String>,
) -> Result<SheetReceipt, String> {
    use super::delivery::{load_version_checked, parent_dir, require_unused, sheet_stem, Stage};
    if !opts.wants_dual_pid() || !opts.verify_plot_pdf || opts.external_props_path.is_some() {
        return Err("位号副本需要种子模板和出图校验，并且不能叠加外部属性表。".into());
    }
    let ext = input
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "dwg" | "dxf") {
        return Err("请选择单张 DWG 或 DXF 原图。".into());
    }
    let stem = sheet_stem(input)?;
    require_unused(destination)?;
    let (doc, checksum) = load_version_checked(input, None, || Ok(()))?;
    let stage = Stage::new(parent_dir(destination))?;
    let saved = stage.0.join(format!("saved.{ext}"));
    let result = build(doc, &saved, stem)?;
    let output = stage.0.join("out");
    let mut receipt = super::delivery::publish_sheet(
        result,
        stem,
        &output,
        opts,
        true,
        true,
        &mut SheetChecks::default(),
    )?;
    if crate::io::recovery::sha256_file(input)? != checksum {
        return Err("原图已换版，请重新识别。".into());
    }
    let targets = receipt
        .files
        .iter()
        .map(|p| {
            p.strip_prefix(&stage.0)
                .map(|q| destination.join(q))
                .map_err(|e| e.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    // A directory rename must not replace a file created between preflight and publish.
    std::fs::create_dir(destination).map_err(|e| format!("无法创建位号副本目录 {e}"))?;
    let dest_out = destination.join("out");
    if let Err(e) = std::fs::create_dir(&dest_out) {
        let _ = std::fs::remove_dir(destination);
        return Err(e.to_string());
    }
    let mut all = targets.clone();
    all.push(destination.join(format!("saved.{ext}")));
    if let Err(e) = stage.publish_relative(&all, Some(destination)) {
        let _ = std::fs::remove_dir(&dest_out);
        let _ = std::fs::remove_dir(destination);
        return Err(e);
    }
    receipt.files = targets;
    Ok(receipt)
}
