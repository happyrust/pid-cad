//! A label edit must not replace a source polyline with a new set of
//! independent strokes. Use the original conversion only if every author
//! record and the complete reciprocal graph still agree with a fresh promotion.
use super::super::export::RecognizedInput;
use super::*;

pub(super) fn replay(
    doc: &Document,
    opts: &ConvertOptions,
    reviewed: &BTreeMap<Handle, super::super::recognize::ConvertedSymbol>,
) -> Option<(RecognizedInput, ConvertOptions)> {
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
    let selected = manual.next();
    if manual.next().is_some() {
        return None;
    }
    // An unchanged source and a reverted edit must follow the same route
    // as the rename. Only consider a pipe drawing with a paired valve.
    let eligible = |a: &PidAuthor| {
        a.tag_status == "ok"
            && a.topology == ROLE_FITTING
            && super::super::valve_notes::parse(&a.tag).is_some_and(|v| v.token == a.tag)
            && parse_props_map(&a.props)
                .get("_tag_handles")
                .and_then(|v| parse_handle(v.as_str()?))
                .is_some()
    };
    let (&owner, edited) = selected.or_else(|| expected.iter().find(|(_, a)| eligible(a)))?;
    if !eligible(edited) {
        return None;
    }
    let mut props = parse_props_map(&edited.props);
    let original = props.get("_source_tag")?.as_str()?.to_owned();
    let new = edited.tag.clone();
    let label = parse_handle(props.get("_tag_handles")?.as_str()?)?;
    if props.contains_key("_tag_sync_pending")
        || props.contains_key("_legend_mapping")
        || expected.iter().any(|(&h, a)| {
            h != owner && a.type_code == edited.type_code && a.tag.eq_ignore_ascii_case(&new)
        })
    {
        return None;
    }
    if edited.tag_source == "manual" {
        if props.remove("_canvas_tag")?.as_str()? != new {
            return None;
        }
    } else if edited.tag_source != "auto" || original != new {
        return None;
    }
    let old_valve = super::super::valve_notes::parse(&original)?;
    if old_valve.token != original
        || super::super::valve_notes::check_rename(&original, &new).is_err()
    {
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
    // Replay replaces geometry for the entire sheet. A different fitting
    // can have deliberately unbound ports, for example at two opposing
    // line numbers. Keep the author graph in that case, whichever tag changed.
    if !graph
        .fittings
        .iter()
        .any(|f| f.handle == handle_text(owner))
        || graph
            .fittings
            .iter()
            .any(|f| f.ports.values().all(Option::is_none))
        || graph.pipe_segments.is_empty()
        || graph.connectors.iter().any(|c| c.peer.is_some())
        || graph.pipe_lines.iter().any(|l| l.next_run_ordinal != 2)
    {
        return None;
    }
    // Undo just the printed identifier on a private snapshot. The same
    // ownership, formatting and stale-text checks apply in both directions.
    let mut clean = doc.clone();
    let mut prior = edited.clone();
    if original != new {
        prior.tag = original.clone();
        prior.store(&mut clean, owner);
        if sync_paired_canvas_tag_texts(&mut clean) != [label] {
            return None;
        }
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
    let rec = recognise_sppid_sheet(&clean, default_legend_class_map(), opts.thresholds);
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
    let mut targets = rec.symbols.iter().enumerate().filter(|(_, s)| {
        s.known
            && s.entity_handle == Some(owner.value())
            && s.tag.as_deref() == Some(original.as_str())
            && s.tag_handles == [label.value()]
    });
    let (idx, hit) = targets.next()?;
    if targets.next().is_some() || hit.sppid_class != "PIDPipingComponent" {
        return None;
    }
    let input = RecognizedInput {
        sheet: rec,
        retag: (original != new).then_some((idx, new)),
    };
    Some((input, opts))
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
