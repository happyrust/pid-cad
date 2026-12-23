//! Keep the source lettering separate from tag status and from review state.
use super::*;

fn prior_tag(props: &serde_json::Map<String, serde_json::Value>) -> Option<&str> {
    props
        .get("_canvas_tag")
        .or_else(|| props.get("_source_tag"))
        .and_then(|v| v.as_str())
}

fn text_value(doc: &Document, h: Handle) -> Option<&str> {
    match doc.get_entity(h)? {
        EntityType::Text(t) => Some(&t.value),
        EntityType::MText(t) => Some(&t.value),
        _ => None,
    }
}

// Recognise only wrappers that can be preserved verbatim. A multi-paragraph
// note, a field, or a stale link must never be replaced by a bare tag.
fn replacement(raw: &str, previous: Option<&str>, desired: &str) -> Option<String> {
    let mut core = raw.trim();
    if let Some(inner) = core.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
        core = inner.trim();
    }
    if let Some(inner) = core.strip_prefix(r"\L").and_then(|s| s.strip_suffix(r"\l")) {
        core = inner.trim();
    }
    if let Some(inner) = core
        .strip_prefix("%%U")
        .or_else(|| core.strip_prefix("%%u"))
    {
        core = inner
            .strip_suffix("%%U")
            .or_else(|| inner.strip_suffix("%%u"))
            .unwrap_or(inner)
            .trim();
    }
    if core.is_empty()
        || [core, desired]
            .iter()
            .any(|v| v.contains(['\\', '{', '}', '\r', '\n', '%']))
    {
        return None;
    }
    if let Some(old) = previous {
        if let Some(label) = super::super::valve_notes::parse(core) {
            if label.token.eq_ignore_ascii_case(old) && (label.token != core || label.token != old)
            {
                if desired == old {
                    return Some(raw.to_owned());
                }
                let start = label.token.as_ptr() as usize - raw.as_ptr() as usize;
                return Some(format!(
                    "{}{}{}",
                    &raw[..start],
                    desired,
                    &raw[start + label.token.len()..]
                ));
            }
        }
    }
    let matches =
        |tag: &str| core == tag || core.split_whitespace().collect::<Vec<_>>().join("-") == tag;
    if (previous == Some(desired) && matches(desired)) || core == desired {
        return Some(raw.to_owned());
    }
    if previous.is_some_and(|old| !matches(old)) {
        return None;
    }
    let start = core.as_ptr() as usize - raw.as_ptr() as usize;
    Some(format!(
        "{}{}{}",
        &raw[..start],
        desired,
        &raw[start + core.len()..]
    ))
}

fn plan(
    doc: &Document,
    owner: Handle,
    auth: &PidAuthor,
    previous: Option<&str>,
    raw: &str,
    claims: &BTreeMap<Handle, BTreeSet<Handle>>,
) -> Option<Vec<(Handle, String)>> {
    let handles = raw
        .split(',')
        .map(|s| parse_handle(s.trim()))
        .collect::<Option<Vec<_>>>()?;
    let line = |h: Handle, old: Option<&str>, new: &str| {
        let text_owner = h == owner
            && parse_props_map(&auth.props)
                .get("_source_label_owner")
                .and_then(|v| v.as_bool())
                == Some(true);
        if (h == owner && !text_owner) || claims.get(&h)?.len() != 1 || new.trim().is_empty() {
            return None;
        }
        Some((h, replacement(text_value(doc, h)?, old, new)?))
    };
    match handles.as_slice() {
        [h] => Some(vec![line(*h, previous, &auth.tag)?]),
        [top, bottom] if top != bottom => {
            let (code, seq) = auth.tag.split_once('-')?;
            let old = match previous {
                Some(tag) => Some(tag.split_once('-')?),
                None => None,
            };
            Some(vec![
                line(*top, old.map(|v| v.0), code)?,
                line(*bottom, old.map(|v| v.1), seq)?,
            ])
        }
        _ => None,
    }
}

pub(super) fn sync(doc: &mut Document, scope: Option<&BTreeSet<Handle>>) -> Vec<Handle> {
    let mut claims = BTreeMap::<Handle, BTreeSet<Handle>>::new();
    let mut updates = Vec::new();
    for ent in doc.model_space_entities() {
        let owner = ent.common().handle;
        let Some(auth) = PidAuthor::load(doc, owner) else {
            continue;
        };
        let props = parse_props_map(&auth.props);
        // Keep all owners in the reverse index, even those outside the edit.
        claims.entry(owner).or_default().insert(owner);
        for key in ["_member_handles", "_tag_handles"] {
            if let Some(raw) = props.get(key).and_then(|v| v.as_str()) {
                for h in raw.split(',').filter_map(|s| parse_handle(s.trim())) {
                    claims.entry(h).or_default().insert(owner);
                }
            }
        }
        if scope.is_some_and(|set| !set.contains(&owner))
            || auth.tag_status == "duplicated"
            || matches!(
                auth.topology.as_str(),
                ROLE_CONNECTOR_IN | ROLE_CONNECTOR_OUT
            )
            || !props.contains_key("_tag_handles")
        {
            continue;
        }
        let previous = prior_tag(&props);
        if previous == Some(auth.tag.as_str())
            || (scope.is_none() && (auth.tag_source != "manual" || previous.is_none()))
        {
            continue;
        }
        updates.push((owner, auth, props));
    }

    let mut modified = Vec::new();
    for (owner, mut auth, mut props) in updates {
        let previous = prior_tag(&props);
        let changes = props
            .get("_tag_handles")
            .and_then(|v| v.as_str())
            .and_then(|raw| plan(doc, owner, &auth, previous, raw, &claims));
        if let Some(lines) = changes {
            // Both halves must be safe before either half can be written.
            for (h, new) in lines {
                if text_value(doc, h) == Some(new.as_str()) {
                    continue;
                }
                match doc.get_entity_mut(h) {
                    Some(EntityType::Text(t)) => t.value = new,
                    Some(EntityType::MText(t)) => t.value = new,
                    _ => unreachable!("validated text handle"),
                }
                modified.push(h);
            }
            props.insert("_canvas_tag".into(), serde_json::json!(auth.tag));
            props.remove("_tag_sync_pending");
        } else if previous.is_none() {
            // Legacy documents have no source baseline to compare at save.
            props.insert("_tag_sync_pending".into(), serde_json::json!("1"));
        } else {
            continue;
        }
        auth.props = serde_json::Value::Object(props).to_string();
        auth.store(doc, owner);
    }
    modified
}
