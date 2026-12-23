//! A label edit must not replace a source polyline with a new set of
//! independent strokes. Use the original conversion only if every author
//! record and the complete reciprocal graph still agree with a fresh promotion.
use super::super::recognize::SheetRecognition;
use super::*;

pub(super) fn replay(
    doc: &Document,
    opts: &ConvertOptions,
    reviewed: &BTreeMap<Handle, super::super::recognize::ConvertedSymbol>,
) -> Option<(SheetRecognition, ConvertOptions)> {
    if has_native_pid_semantics(doc)
        || crate::pid::graph_data::load(doc, "PID_E01_SHEET").is_some()
        || opts.external_props_path.is_some()
        || doc
            .xrecord(doc.header.model_space_block_handle, REVIEWED_KEY)
            .is_some()
    {
        return None;
    }
    let authors = |d: &Document| {
        d.model_space_entities()
            .filter_map(|e| {
                let h = e.common().handle;
                Some((h, PidAuthor::load(d, h)?))
            })
            .collect::<BTreeMap<_, _>>()
    };
    let mut expected = authors(doc);
    let mut manual = expected.iter().filter(|(_, a)| a.tag_source == "manual");
    let (&owner, edited) = manual.next()?;
    if manual.next().is_some() || edited.tag_status != "ok" || edited.topology != ROLE_FITTING {
        return None;
    }
    let mut props = parse_props_map(&edited.props);
    let original = props.get("_source_tag")?.as_str()?.to_owned();
    let new = edited.tag.clone();
    let label = parse_handle(props.get("_tag_handles")?.as_str()?)?;
    if original == new
        || new.trim().is_empty()
        || props.remove("_canvas_tag")?.as_str()? != new
        || props.contains_key("_tag_sync_pending")
        || props.contains_key("_legend_mapping")
        || expected.iter().any(|(&h, a)| {
            h != owner && a.type_code == edited.type_code && a.tag.eq_ignore_ascii_case(&new)
        })
    {
        return None;
    }
    let old_valve = super::super::valve_notes::parse(&original)?;
    let new_valve = super::super::valve_notes::parse(&new)?;
    let prefix = |tag: &str| {
        tag.bytes()
            .take_while(u8::is_ascii_alphabetic)
            .collect::<Vec<_>>()
    };
    if old_valve.token != original || new_valve.token != new || prefix(&original) != prefix(&new) {
        return None;
    }
    let mut opts = opts.clone();
    if !reviewed.is_empty() {
        opts.reviewed_new_receiver = Some(
            reviewed
                .values()
                .find(|s| s.sppid_class == "PIDProcessVessel")?
                .tag
                .clone()?,
        );
    }
    let graph = TopologyTable::load(doc);
    if graph.pipe_segments.is_empty()
        || graph.connectors.iter().any(|c| c.peer.is_some())
        || graph.pipe_lines.iter().any(|l| l.next_run_ordinal != 2)
    {
        return None;
    }
    // Undo just the printed identifier on a private snapshot. The same
    // ownership, formatting and stale-text checks apply in both directions.
    let mut clean = doc.clone();
    let mut prior = edited.clone();
    prior.tag = original.clone();
    prior.store(&mut clean, owner);
    if sync_paired_canvas_tag_texts(&mut clean) != [label] {
        return None;
    }
    prior.tag_source = "auto".into();
    prior.props = serde_json::Value::Object(props).to_string();
    expected.insert(owner, prior);
    for (&h, a) in &expected {
        if is_pipe_owner(a) {
            let ent = clean.get_entity(h)?;
            if !ent.common().invisible || !matches!(ent, EntityType::Point(_)) {
                return None;
            }
        } else {
            remove_author_record(&mut clean, h);
        }
    }
    let mut rec = recognise_sppid_sheet(&clean, default_legend_class_map(), opts.thresholds);
    let mut proof = clean.clone();
    promote_sheet_to_author(&mut proof, &opts).ok()?;
    let actual = authors(&proof);
    if TopologyTable::load(&proof) != graph
        || actual.len() != expected.len()
        || expected
            .into_iter()
            .any(|(h, a)| actual.get(&h).is_none_or(|b| !same_record(a, b)))
    {
        return None;
    }
    let mut targets = rec.symbols.iter_mut().filter(|s| {
        s.known
            && s.entity_handle == Some(owner.value())
            && s.tag.as_deref() == Some(original.as_str())
            && s.tag_handles == [label.value()]
    });
    let hit = targets.next()?;
    if targets.next().is_some() || hit.sppid_class != "PIDPipingComponent" {
        return None;
    }
    hit.tag = Some(new);
    Some((rec, opts))
}

/// Re-promoting a polyline removes and re-adds its line label, which changes
/// JSON key order. Only accept a difference in formatting, never in values.
fn same_record(mut a: PidAuthor, b: &PidAuthor) -> bool {
    if a.props != b.props {
        let parse = |s: &str| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(s);
        let (Ok(left), Ok(right)) = (parse(&a.props), parse(&b.props)) else {
            return false;
        };
        if left != right {
            return false;
        }
        a.props.clone_from(&b.props);
    }
    &a == b
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reordered_properties_do_not_change_ownership_or_mask_other_edits() {
        let mut a = PidAuthor::new("PIPE_SEGMENT", "");
        a.props = r#"{"_line_label":"PG","_segments":"1,2,3,4|PG"}"#.into();
        let mut b = a.clone();
        b.props = r#"{"_segments":"1,2,3,4|PG","_line_label":"PG"}"#.into();
        assert!(same_record(a.clone(), &b));
        b.owner = "123".into();
        assert!(!same_record(a.clone(), &b));
        b.owner.clear();
        b.props = r#"{"_segments":"1,2,3,4|PG","_line_label":"PB"}"#.into();
        assert!(!same_record(a.clone(), &b));
        b.props = "bad".into();
        assert!(!same_record(a, &b));
    }
}
