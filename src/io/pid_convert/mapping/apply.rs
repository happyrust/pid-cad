//! Apply an explicit, checked catalogue choice to the author layer without editing CAD geometry.
use super::*;
use crate::io::pid_convert::{promote, ConvertOptions};
use crate::pid::persist::PidAuthor;
use document::{Document, Handle};
use serde_json::{json, Value};
use std::path::Path;

pub fn bound(doc: &Document, h: u64) -> Option<Decision> {
    let auth = PidAuthor::load(doc, Handle::new(h))?;
    let props: Value = serde_json::from_str(&auth.props).ok()?;
    serde_json::from_value(props.get("_legend_mapping")?.clone()).ok()
}
pub fn binding_matches(doc: &Document, s: &Source, d: &Decision) -> bool {
    if !s.text_matches(doc) || bound(doc, s.handle).as_ref() != Some(d) {
        return false;
    }
    if !s.is_review_valve() {
        return true;
    }
    let mut b = Book::default();
    b.import_binding(doc, s);
    b.get(s) == Some(d)
}

/// Alternate valve views require a checked reference in this project, the
/// same family and the instance's own publication variant.
pub fn compatible_view(s: &Source, entry: &crate::pid::engineering::Reference) -> bool {
    let Some(detail) = s.review.as_ref() else {
        return false;
    };
    let Some((family, _)) = crate::pid::valve::by_path(&s.symbol) else {
        return false;
    };
    entry.mapping
        && entry.kind == family.kind
        && entry
            .valve
            .as_ref()
            .is_some_and(|v| v.validate(&entry.path, &entry.kind, Some(entry.preview.ports.len())))
        && detail
            .row
            .views
            .iter()
            .any(|v| v.path == entry.path && v.variant_supported)
}
fn variant(s: &Source, t: &Target, lib: &SymbolLibrary) -> Option<(String, String, String)> {
    let class = delivery_class(&t.kind)?;
    if t.block.starts_with("PID_REF_") {
        let entry = lib.reference(&t.block)?;
        if reference_path(s) != entry.path && !compatible_view(s, entry) {
            return None;
        }
        let path = entry.path.replace('/', "\\");
        let spec = crate::io::pid_publish::default_class_map();
        let mut variants = spec
            .variants
            .iter()
            .filter(|v| v.class == class && v.symbol_paths.contains(&path));
        let first = variants.next()?;
        let matching = if first.variant_id == s.variant {
            first
        } else {
            variants.find(|v| v.variant_id == s.variant)?
        };
        return Some((class.into(), matching.variant_id.clone(), path));
    }
    let key = match t.kind.as_str() {
        "PUMP" => "centrifugalpump",
        "VALVE_GATE" | "VALVE_ISOLATION" => "gatevalve",
        "VALVE_GLOBE" => "globevalve",
        "INSTRUMENT" if t.block.ends_with("_indicator") => "indicator",
        "INSTRUMENT" if t.block.ends_with("_transmitter") => "transmitter",
        _ => "",
    };
    // Class compatibility alone cannot turn a default pressure gauge into
    // the transmitter selected by the reviewer. Match a catalogue entry.
    if key == "transmitter" {
        let prefix = s
            .tag
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect::<String>()
            .to_ascii_uppercase();
        let leaf = match prefix.as_str() {
            "PT" => "PT-Pressure Transmitter.sym",
            "TT" => "TT-Temperature Transmitter.sym",
            "PDT" => "PDT-D-P Transmitter.sym",
            "LT" => "LT-DP Level Transmitter.sym",
            _ => return None,
        };
        let spec = crate::io::pid_publish::default_class_map();
        let mut matches = spec
            .variants
            .iter()
            .filter(|v| v.class == class)
            .flat_map(|v| v.symbol_paths.iter().map(move |p| (v, p)))
            .filter(|(_, p)| p.rsplit('\\').next() == Some(leaf));
        let first = matches.next()?;
        let (v, path) = if first.0.variant_id == s.variant {
            first
        } else {
            matches
                .find(|(v, _)| v.variant_id == s.variant)
                .or_else(|| s.variant.is_empty().then_some(first))?
        };
        return Some((class.into(), v.variant_id.clone(), path.clone()));
    }
    let spec = crate::io::pid_publish::default_class_map();
    if class == s.class
        && !s.variant.is_empty()
        && !s.symbol.is_empty()
        && (key.is_empty() || norm(&s.symbol).contains(key) || class != "PIDPipingComponent")
        && spec.variants.iter().any(|v| {
            v.class == class && v.variant_id == s.variant && v.symbol_paths.contains(&s.symbol)
        })
    {
        return Some((s.class.clone(), s.variant.clone(), s.symbol.clone()));
    }
    if key.is_empty() {
        return None;
    }
    let matched = spec
        .variants
        .iter()
        .filter(|v| v.class == class)
        .flat_map(|v| v.symbol_paths.iter().map(move |p| (v, p)))
        .filter(|(_, p)| norm(p.rsplit('\\').next().unwrap_or(p)).starts_with(key))
        .min_by_key(|(_, p)| p.len())?;
    Some((
        class.into(),
        matched.0.variant_id.clone(),
        matched.1.clone(),
    ))
}
pub fn validate(
    s: &Source,
    d: &Decision,
    lib: &SymbolLibrary,
    ts: &[Target],
) -> Result<(), String> {
    if s.is_text() && !matches!(&d.choice,Choice::Ignore(reason) if !reason.trim().is_empty()) {
        return Err("文字不能绑定为元件".into());
    }
    if !s.is_text()
        && matches!(d.choice, Choice::Ignore(_))
        && (s.valve_hold.is_some() || s.needs_view_review())
    {
        return Err("待核阀门不能整件忽略".into());
    }
    if d.group != s.group() {
        return Err("原图分组已变化，请重新核对".into());
    }
    if let Choice::Bound(t) = &d.choice {
        if let Some(reason) = &s.valve_hold {
            return Err(reason.clone());
        }
        if s.known
            && (s.family == "gate"
                || crate::io::pid_legend::valve_tags::block_family(&s.name) == Some("gate"))
            && !s.name.starts_with("group ")
            && (s.tag.trim().is_empty() || s.labels.is_empty())
        {
            return Err("闸阀缺少有原文来源的唯一位号，请逐件核对".into());
        }
        if s.needs_view_review() && (!d.exception || d.reason.trim().is_empty()) {
            return Err("型式差异须逐例填写核对依据".into());
        }
        if s.review.is_some()
            && !s.is_text()
            && (lib.catalogue().is_some()
                || s.needs_view_review()
                || crate::pid::valve::by_path(&s.symbol)
                    .is_some_and(|(v, _)| v.kind == "VALVE_GATE"))
            && lib.reference(&t.block).is_none()
        {
            return Err("请核实当前项目中已准入的阀门定义".into());
        }
        if let Some(entry) = lib.reference(&t.block) {
            if s.review.is_some() && (s.needs_view_review() || reference_path(s) != entry.path) {
                let dir = s.path.parent().ok_or("请先选择本项目的锁定元件库")?;
                if crate::pid::engineering::pin(dir)?.is_none() {
                    return Err("请先锁定本项目元件库，再逐例核对备选视图".into());
                }
                crate::pid::engineering::verify(dir, lib)?;
            }
            if !entry.mapping
                || (s.review.is_some() && !compatible_view(s, entry))
                || entry.revision != t.revision
                || entry.kind != t.kind
                || (reference_path(s) != entry.path
                    && (!d.exception || d.reason.trim().is_empty() || !compatible_view(s, entry)))
                || variant(s, t, lib).is_none()
            {
                return Err("图例来源、用途或交付变体缺证，请保留待补项".into());
            }
        }
        if !ts.contains(t) {
            return Err("目标元件已移除或换版，请重新选择".into());
        }
        let check = recommend(s, lib, std::slice::from_ref(t), "")
            .pop()
            .ok_or("无法读取元件")?;
        if let Some(c) = check.conflict {
            if !c.contains("识别类别") || d.reason.trim().is_empty() {
                return Err(c);
            }
        }
        if let Some(profile) = lib.inline_mm(&t.block) {
            if profile.source.is_none() || !profile.supported() || s.nominal.is_empty() {
                return Err("该规格缺少已核验的口径及连接依据".into());
            }
        }
    }
    Ok(())
}
pub fn issue(s: &Source, d: &Decision, lib: &SymbolLibrary, ts: &[Target]) -> Option<String> {
    if let Err(e) = validate(s, d, lib, ts) {
        return Some(e);
    }
    match &d.choice {
        Choice::ReviewAgain => Some("已恢复的图例仍需核对".into()),
        Choice::Bound(t) if variant(s, t, lib).is_none() => Some("缺少可核验的交付类变体".into()),
        Choice::Missing { .. }
            if !s.known || s.class.is_empty() || s.variant.is_empty() || s.symbol.is_empty() =>
        {
            Some("待补库且交付语义不完整".into())
        }
        _ => None,
    }
}
pub fn materialize(
    doc: &mut Document,
    path: &Path,
    rows: &[Source],
    book: &Book,
    lib: &SymbolLibrary,
) -> Result<Vec<Handle>, String> {
    let affected: Vec<_> = rows
        .iter()
        .filter(|s| s.path == path && !s.is_text())
        .filter_map(|s| book.get(s).map(|d| (s, d)))
        .collect();
    if affected.is_empty() {
        return Ok(vec![]);
    }
    let ts = targets(lib);
    for (s, d) in &affected {
        validate(s, d, lib, &ts)?;
        if matches!(d.choice, Choice::Bound(_)) {
            if let Some(reason) =
                crate::io::pid_legend::loose_valve_hold(doc, &s.family, &s.name, &s.members)
            {
                return Err(reason.into());
            }
        }
        if !s.text_matches(doc)
            || (s.is_review_valve()
                && s.labels
                    .iter()
                    .any(|h| doc.get_entity(Handle::new(*h)).is_none()))
        {
            return Err("原文对象已变化，请重新识别".into());
        }
        if s.members
            .iter()
            .any(|h| doc.get_entity(Handle::new(*h)).is_none())
        {
            return Err("原图对象已变化，请重新识别".into());
        }
    }
    if !promote::is_reviewed(doc) {
        promote::promote_sheet_to_author(doc, &ConvertOptions::default())?;
    }
    let mut changed = Vec::new();
    for (s, d) in affected {
        let h = Handle::new(s.handle);
        match &d.choice {
            Choice::Ignore(_) => {
                if PidAuthor::load(doc, h).is_some() {
                    promote::reject_author_handles(doc, &[h]);
                }
            }
            Choice::Missing { .. } | Choice::ReviewAgain => continue,
            Choice::Bound(t) => {
                let mut a =
                    PidAuthor::load(doc, h).unwrap_or_else(|| PidAuthor::new(&t.kind, &s.tag));
                let mut props = if a.props.trim().is_empty() {
                    json!({})
                } else {
                    serde_json::from_str::<Value>(&a.props)
                        .map_err(|_| "对象属性损坏，已取消应用")?
                };
                if !props.is_object() {
                    return Err("对象属性格式无效".into());
                }
                a.type_code = t.kind.clone();
                props["_legend_mapping"] = json!(d);
                if s.is_review_valve() {
                    props["_legend_source"] = json!(ReviewStamp::new(s));
                }
                props["_confidence_tier"] = json!("confirmed");
                props["_at"] = json!(format!("{},{}", s.at.0, s.at.1));
                props["_bbox"] = json!(format!(
                    "{},{},{},{}",
                    s.bounds.0, s.bounds.1, s.bounds.2, s.bounds.3
                ));
                for (k, v) in [("_member_handles", &s.members), ("_tag_handles", &s.labels)] {
                    if !v.is_empty() {
                        props[k] = json!(v
                            .iter()
                            .map(|x| format!("{x:X}"))
                            .collect::<Vec<_>>()
                            .join(","));
                    }
                }
                if let Some((cls, vid, sym)) = variant(s, t, lib) {
                    props["_sppid_class"] = json!(cls);
                    props["_variant_id"] = json!(vid);
                    props["_symbol_path"] = json!(sym);
                    if let Some(p) = props.as_object_mut() {
                        p.remove("_mapping_blocked");
                    }
                } else {
                    props["_mapping_blocked"] = json!(true);
                }
                a.props = props.to_string();
                a.store(doc, h);
            }
        }
        changed.push(h);
    }
    promote::mark_reviewed(doc);
    promote::sync_author_after_edit(doc);
    Ok(changed)
}
