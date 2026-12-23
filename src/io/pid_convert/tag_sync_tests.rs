//! Scope and ownership regressions for paired source text (#257).
use super::*;
use document::entities::{Line, Text};
use document::types::Vector3;

fn label(doc: &mut Document, s: &str) -> Handle {
    doc.add_entity(EntityType::Text(Text::with_value(
        s,
        Vector3::new(1., 2., 0.),
    )))
    .unwrap()
}

fn owner(doc: &mut Document, tag: &str, texts: &[Handle], duplicate: bool) -> Handle {
    let h = doc
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(3., 1., 0.),
        )))
        .unwrap();
    let mut a = PidAuthor::new("INSTRUMENT", tag);
    a.tag_source = "auto".into();
    a.tag_status = if duplicate { "duplicated" } else { "ok" }.into();
    let handles = texts
        .iter()
        .map(|x| format!("{:X}", x.value()))
        .collect::<Vec<_>>()
        .join(",");
    a.props =
        serde_json::json!({"_source":"convert:dxf", "_source_tag":tag, "_tag_handles":handles})
            .to_string();
    a.store(doc, h);
    h
}

fn value(doc: &Document, h: Handle) -> &str {
    let Some(EntityType::Text(text)) = doc.get_entity(h) else {
        panic!("missing text")
    };
    &text.value
}

fn retag(doc: &mut Document, h: Handle, tag: &str) {
    let mut a = PidAuthor::load(doc, h).unwrap();
    a.tag = tag.into();
    a.tag_source = "manual".into();
    a.store(doc, h);
}

#[test]
fn legacy_valve_class_requires_matching_variant_and_symbol() {
    for class in ["ball-valve", "globe-valve"] {
        let entry = default_legend_class_map()
            .resolve_legacy_class(class)
            .expect("valve mapping");
        let variant = Some(entry.variant_id.as_str());
        let path = entry.symbol_path.as_deref();
        assert!(mapped_valve(class, variant, path));
        assert!(!mapped_valve(class, None, path));
        assert!(!mapped_valve(class, variant, Some("other.sym")));
        assert!(!mapped_valve("valve-label", variant, path));
        assert!(!mapped_valve("unmapped-valve", variant, path));
    }
    assert_eq!(
        sppid_class_to_author_type("PIDPipingComponent", "REDUCER"),
        Some("FITTING")
    );
    assert_eq!(
        sppid_class_to_author_type("PIDInlineInstrument", "control-valve"),
        Some("INLINE_INSTRUMENT")
    );
    assert_eq!(
        sppid_class_to_author_type("PIDPipingComponent", "ball-valve"),
        Some("VALVE")
    );
}

#[test]
fn unchanged_source_and_existing_conflicts_never_rewrite_text() {
    let mut d = Document::new();
    let a = label(&mut d, "PT 1001");
    let b = label(&mut d, "PT-1001");
    owner(&mut d, "PT-1001", &[a], true);
    owner(&mut d, "PT-1001", &[b], true);
    let c = label(&mut d, "PI 3001");
    owner(&mut d, "PI-3001", &[c], false);
    assert!(sync_paired_canvas_tag_texts(&mut d).is_empty());
    assert_eq!(value(&d, a), "PT 1001");
    assert_eq!(value(&d, b), "PT-1001");
    assert_eq!(value(&d, c), "PI 3001");
    assert!(crate::pid::propagate::gate_save(&d).is_err());
}

#[test]
fn one_manual_edit_changes_only_its_paired_text_once() {
    let mut d = Document::new();
    let a = label(&mut d, "PT 1001");
    let b = label(&mut d, "PI 3001");
    owner(&mut d, "PT-1001", &[a], false);
    let h = owner(&mut d, "PI-3001", &[b], false);
    retag(&mut d, h, "PI-3002");
    assert_eq!(sync_paired_canvas_tag_texts(&mut d), vec![b]);
    assert_eq!(value(&d, a), "PT 1001");
    assert_eq!(value(&d, b), "PI-3002");
    assert!(sync_paired_canvas_tag_texts(&mut d).is_empty());
}

#[test]
fn shared_and_incomplete_pairs_are_not_writable() {
    let mut d = Document::new();
    let a = label(&mut d, "TI 1010");
    let old = owner(&mut d, "TI-1010", &[a], false);
    owner(&mut d, "TI-1010", &[a], false);
    retag(&mut d, old, "TI-1011");
    let top = label(&mut d, "PT");
    let bad = owner(&mut d, "PT-9999", &[top, Handle::new(0xfffff)], false);
    retag(&mut d, bad, "FT-9998");
    assert!(sync_paired_canvas_tag_texts(&mut d).is_empty());
    assert_eq!(value(&d, a), "TI 1010");
    assert_eq!(value(&d, top), "PT");
}

#[test]
fn scoped_edit_preserves_other_manual_rows_and_returns_to_original_tag() {
    let mut d = Document::new();
    let a = label(&mut d, "PT 1001");
    let b = label(&mut d, "TI 2002");
    let h = owner(&mut d, "PT-1001", &[a], false);
    let other = owner(&mut d, "TI-2002", &[b], false);
    retag(&mut d, other, "TI-2003");
    retag(&mut d, h, "PT-1002");
    assert_eq!(sync_edited_canvas_tags(&mut d, &[h]), vec![a]);
    assert_eq!(value(&d, b), "TI 2002");
    retag(&mut d, h, "PT-1001");
    assert_eq!(sync_edited_canvas_tags(&mut d, &[h]), vec![a]);
    assert_eq!(value(&d, a), "PT-1001");
    assert!(sync_edited_canvas_tags(&mut d, &[h]).is_empty());
}

#[test]
fn malformed_and_overlapping_handles_do_not_partially_apply() {
    for format in ["{:X},oops", "{:X},", "{:X},{:X}"] {
        let mut d = Document::new();
        let h = label(&mut d, "PT 1001");
        let o = owner(&mut d, "PT-1001", &[h], false);
        let mut author = PidAuthor::load(&d, o).unwrap();
        let mut props = parse_props_map(&author.props);
        props.insert(
            "_tag_handles".into(),
            serde_json::json!(format.replace("{:X}", &format!("{:X}", h.value()))),
        );
        author.props = serde_json::Value::Object(props).to_string();
        author.store(&mut d, o);
        retag(&mut d, o, "PT-1002");
        assert!(sync_edited_canvas_tags(&mut d, &[o]).is_empty());
        assert_eq!(value(&d, h), "PT 1001");
    }
}

#[test]
fn old_or_confirmed_rows_do_not_become_edits() {
    let mut doc = Document::new();
    let text = label(&mut doc, "PI 1234");
    let h = owner(&mut doc, "PI-1234", &[text], false);
    accept_author_handles(&mut doc, &[h]);
    assert!(sync_paired_canvas_tag_texts(&mut doc).is_empty());
    let mut a = PidAuthor::load(&doc, h).unwrap();
    let mut props = parse_props_map(&a.props);
    props.remove("_source_tag");
    a.props = serde_json::Value::Object(props).to_string();
    a.store(&mut doc, h);
    assert!(sync_paired_canvas_tag_texts(&mut doc).is_empty());
    assert_eq!(value(&doc, text), "PI 1234");
    retag(&mut doc, h, "PI-1235");
    assert_eq!(sync_edited_canvas_tags(&mut doc, &[h]), vec![text]);
    assert_eq!(value(&doc, text), "PI-1235");
}

#[test]
fn endpoint_and_duplicate_status_cannot_overwrite_original_pair() {
    let mut doc = Document::new();
    let top = label(&mut doc, "PT");
    let bottom = label(&mut doc, "1201");
    let h = owner(&mut doc, "PT-1201", &[top, bottom], true);
    retag(&mut doc, h, "TI-1210");
    assert!(sync_edited_canvas_tags(&mut doc, &[h]).is_empty());
    let mut a = PidAuthor::load(&doc, h).unwrap();
    a.tag_status = "ok".into();
    a.topology = ROLE_CONNECTOR_OUT.into();
    a.store(&mut doc, h);
    assert!(sync_edited_canvas_tags(&mut doc, &[h]).is_empty());
    assert_eq!((value(&doc, top), value(&doc, bottom)), ("PT", "1201"));
}

#[test]
fn an_ambiguous_edit_blocks_save_until_reverted_or_safely_applied() {
    let mut d = Document::new();
    let a = label(&mut d, "PT 1001");
    let h = owner(&mut d, "PT-1001", &[a], false);
    let other = owner(&mut d, "TT-1002", &[a], false);
    retag(&mut d, h, "PT-1003");
    assert!(sync_edited_canvas_tags(&mut d, &[h]).is_empty());
    assert_eq!(value(&d, a), "PT 1001");
    assert_eq!(
        crate::pid::propagate::gate_save(&d).unwrap_err().code(),
        "TAG_TEXT_UNRESOLVED"
    );
    retag(&mut d, h, "PT-1001");
    assert!(sync_edited_canvas_tags(&mut d, &[h]).is_empty());
    assert!(crate::pid::propagate::gate_save(&d).is_ok());
    crate::scene::view::dispatch::set_entity_xdata(
        &mut d,
        other,
        crate::pid::persist::PID_AUTHOR_APP,
        None,
    );
    retag(&mut d, h, "PT-1003");
    assert_eq!(sync_edited_canvas_tags(&mut d, &[h]), vec![a]);
    assert!(crate::pid::propagate::gate_save(&d).is_ok());
}

#[test]
fn retain_underline_and_untouched_half_of_a_split_tag() {
    let mut d = Document::new();
    let top = label(&mut d, "%%uPT%%U");
    let bottom = label(&mut d, " 1001 ");
    let h = owner(&mut d, "PT-1001", &[top, bottom], false);
    retag(&mut d, h, "TI-1001");
    assert_eq!(sync_edited_canvas_tags(&mut d, &[h]), vec![top]);
    assert_eq!(value(&d, top), "%%uTI%%U");
    assert_eq!(value(&d, bottom), " 1001 ");
    retag(&mut d, h, "TI-2002");
    assert_eq!(sync_edited_canvas_tags(&mut d, &[h]), vec![bottom]);
    assert_eq!(value(&d, bottom), " 2002 ");
    let Some(EntityType::Text(t)) = d.get_entity_mut(bottom) else {
        unreachable!()
    };
    t.value = "new sheet note".into();
    retag(&mut d, h, "PI-2003");
    assert!(sync_edited_canvas_tags(&mut d, &[h]).is_empty());
    assert_eq!(value(&d, top), "%%uTI%%U");
    assert_eq!(value(&d, bottom), "new sheet note");
    assert_eq!(
        crate::pid::propagate::gate_save(&d).unwrap_err().code(),
        "TAG_TEXT_UNRESOLVED"
    );
}

#[test]
fn a_tag_edit_cannot_destroy_multiline_formatting() {
    let mut d = Document::new();
    let mut mt = Box::new(document::entities::MText::new());
    mt.value = r"{\LPI-001\l}".into();
    let text = d.add_entity(EntityType::MText(mt)).unwrap();
    let h = owner(&mut d, "PI-001", &[text], false);
    retag(&mut d, h, "PI-002");
    assert_eq!(sync_edited_canvas_tags(&mut d, &[h]), vec![text]);
    let Some(EntityType::MText(m)) = d.get_entity(text) else {
        unreachable!()
    };
    assert_eq!(m.value, r"{\LPI-002\l}");
    let mut other = Box::new(document::entities::MText::new());
    other.value = r"PT-002\Pother annotation".into();
    let two = d.add_entity(EntityType::MText(other)).unwrap();
    let h = owner(&mut d, "PT-002", &[two], false);
    retag(&mut d, h, "PT-003");
    assert!(sync_edited_canvas_tags(&mut d, &[h]).is_empty());
    let Some(EntityType::MText(m)) = d.get_entity(two) else {
        unreachable!()
    };
    assert_eq!(m.value, r"PT-002\Pother annotation");
    assert_eq!(
        crate::pid::propagate::gate_save(&d).unwrap_err().code(),
        "TAG_TEXT_UNRESOLVED"
    );
}

#[cfg(not(target_arch = "wasm32"))]
fn canvas_texts(doc: &Document) -> BTreeMap<Handle, String> {
    doc.model_space_entities()
        .filter_map(|e| {
            let v = match e {
                EntityType::Text(t) => &t.value,
                EntityType::MText(t) => &t.value,
                _ => return None,
            };
            Some((e.common().handle, v.clone()))
        })
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires two approved #264 controls as DWG and derived DXF, with source digests"]
fn real_tag_sync_controls() {
    use std::path::Path;
    let cases = std::fs::read(std::env::var_os("OCS_TAG_SYNC_CASES").expect("case file")).unwrap();
    let cases: Vec<serde_json::Value> = serde_json::from_slice(&cases).unwrap();
    assert_eq!(cases.len(), 4);
    let mut routes = BTreeSet::new();
    for (index, case) in cases.iter().enumerate() {
        let path = Path::new(case["input"].as_str().unwrap());
        let digest = case["sha256"].as_str().unwrap();
        let old = case["old"].as_str().unwrap();
        let new = case["new"].as_str().unwrap();
        assert!(!old.is_empty() && !new.is_empty() && old != new);
        let ext = path.extension().unwrap().to_str().unwrap();
        assert!(matches!(ext, "dwg" | "dxf"));
        assert!(routes.insert((path.file_stem().unwrap().to_owned(), ext)));
        assert_eq!(crate::io::recovery::sha256_file(path).unwrap(), digest);
        let mut doc = crate::io::load_file(path).unwrap();
        let original = canvas_texts(&doc);
        let opts = ConvertOptions::default();
        let first = promote_sheet_to_author(&mut doc, &opts).unwrap();
        assert!(first.pipe_segments_promoted > 0);
        assert_eq!(
            promote_sheet_to_author(&mut doc, &opts)
                .unwrap()
                .newly_promoted,
            0
        );
        assert!(
            original == canvas_texts(&doc),
            "promotion changed lettering"
        );
        let owners: Vec<_> = doc
            .model_space_entities()
            .filter_map(|e| {
                let h = e.common().handle;
                let a = PidAuthor::load(&doc, h)?;
                (a.tag == old || a.tag == new).then_some((h, a))
            })
            .collect();
        assert_eq!(owners.len(), 1);
        let (h, a) = &owners[0];
        assert!(a.tag == old);
        let props = parse_props_map(&a.props);
        let expected = parse_handle(props["_tag_handles"].as_str().unwrap()).unwrap();
        let mut control = doc.clone();
        assert!(sync_paired_canvas_tag_texts(&mut control).is_empty());
        assert!(
            original == canvas_texts(&control),
            "control changed canvas text"
        );
        assert!(sync_paired_canvas_tag_texts(&mut control).is_empty());
        retag(&mut doc, *h, new);
        let changed = sync_paired_canvas_tag_texts(&mut doc);
        assert_eq!(changed, vec![expected]);
        let mut reference = original;
        assert!(reference.insert(expected, new.to_owned()).is_some());
        assert!(reference == canvas_texts(&doc), "changed non-target text");
        assert!(sync_paired_canvas_tag_texts(&mut doc).is_empty());
        assert!(sync_author_after_edit(&mut doc).duplicated_tags > 0);
        let parent =
            std::env::temp_dir().join(format!("tag-sync-control-{}-{index}", std::process::id()));
        std::fs::create_dir(&parent).unwrap();
        let dest = parent.join(format!("blocked.{ext}"));
        assert_eq!(
            crate::pid::propagate::gate_save(&doc).unwrap_err().code(),
            "TAG_DUPLICATED_BLOCKS_SAVE"
        );
        crate::io::save(&doc, &dest).expect_err("existing conflicts must block");
        assert!(!dest.exists());
        assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 0);
        assert_eq!(crate::io::recovery::sha256_file(path).unwrap(), digest);
        println!("control {index} {ext} unedited=0 edited=1 other=0 repeat=0 blocked=true files=0");
    }
    assert_eq!(routes.iter().filter(|(_, ext)| *ext == "dwg").count(), 2);
    assert_eq!(
        routes.iter().map(|(s, _)| s).collect::<BTreeSet<_>>().len(),
        2
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a private directory of frozen source drawings"]
fn real_tag_sync_inventory() {
    use std::path::PathBuf;
    let root = PathBuf::from(std::env::var_os("OCS_TAG_INPUTS").unwrap());
    let dest = PathBuf::from(std::env::var_os("OCS_TAG_AUDIT").unwrap());
    let mut paths: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("dwg") || x.eq_ignore_ascii_case("dxf"))
        })
        .collect();
    paths.sort();
    assert!(!paths.is_empty());
    let mut rows = Vec::new();
    for path in paths {
        let digest = crate::io::recovery::sha256_file(&path).unwrap();
        let mut doc = crate::io::load_file(&path).unwrap();
        let original = canvas_texts(&doc);
        let opts = ConvertOptions::default();
        let first = promote_sheet_to_author(&mut doc, &opts).unwrap();
        let count = |doc: &Document| {
            doc.model_space_entities()
                .filter(|e| PidAuthor::load(doc, e.common().handle).is_some())
                .count()
        };
        let n = count(&doc);
        let initial = sync_author_after_edit(&mut doc).duplicated_tags;
        let second = promote_sheet_to_author(&mut doc, &opts).unwrap();
        let repeated = count(&doc);
        let conflicts = sync_author_after_edit(&mut doc).duplicated_tags;
        assert!(sync_paired_canvas_tag_texts(&mut doc).is_empty());
        assert!(original == canvas_texts(&doc));
        assert_eq!(
            crate::pid::propagate::gate_save(&doc).is_err(),
            conflicts != 0
        );
        let writers: Vec<_> = doc
            .model_space_entities()
            .filter_map(|e| {
                let h = e.common().handle;
                let a = PidAuthor::load(&doc, h)?;
                let p = parse_props_map(&a.props);
                let t = parse_handle(p.get("_tag_handles")?.as_str()?)?;
                if a.tag_status != "ok"
                    || a.tag.trim().is_empty()
                    || original.get(&t).map(String::as_str) != Some(a.tag.as_str())
                    || matches!(a.topology.as_str(), ROLE_CONNECTOR_IN | ROLE_CONNECTOR_OUT)
                {
                    return None;
                }
                Some((h, t, a.tag))
            })
            .collect();
        let mut edited = false;
        for (owner, text, old) in writers {
            let mut trial = doc.clone();
            let new = format!("{old}-QA");
            retag(&mut trial, owner, &new);
            let changed = sync_edited_canvas_tags(&mut trial, &[owner]);
            if changed.is_empty() {
                assert!(original == canvas_texts(&trial));
                assert!(crate::pid::propagate::gate_save(&trial).is_err());
                continue;
            }
            assert_eq!(changed, vec![text]);
            let mut expected = original.clone();
            expected.insert(text, new);
            assert!(expected == canvas_texts(&trial));
            assert!(sync_paired_canvas_tag_texts(&mut trial).is_empty());
            assert_eq!(
                crate::pid::propagate::gate_save(&trial).is_err(),
                conflicts != 0
            );
            edited = true;
            break;
        }
        assert_eq!(digest, crate::io::recovery::sha256_file(&path).unwrap());
        rows.push(serde_json::json!({"name":path.file_name().unwrap().to_str().unwrap(),"sha256":digest,
            "text":original.len(),"authors":[n,repeated],"new":[first.newly_promoted,second.newly_promoted],
            "conflicts":[initial,conflicts],"edited":edited}));
    }
    let drift = rows
        .iter()
        .filter(|row| {
            row["new"][1] != 0
                || row["conflicts"][0] != row["conflicts"][1]
                || row["authors"][0] != row["authors"][1]
        })
        .count();
    serde_json::to_writer_pretty(std::fs::File::create_new(dest).unwrap(), &rows).unwrap();
    println!(
        "sheets={} edited={} drift={drift}",
        rows.len(),
        rows.iter().filter(|r| r["edited"] == true).count()
    );
    assert_eq!(drift, 0);
}

#[test]
fn attached_size_or_reuse_annotation_survives_a_manual_valve_rename() {
    for (old, new, suffix) in [
        ("BV00121A", "BV00121B", "（利旧）"),
        ("GLV00077", "GLV00123", "(利旧)"),
        ("BV12345", "BV12347", "  1\""),
    ] {
        let mut doc = Document::new();
        let h = label(&mut doc, &format!("{old}{suffix}"));
        let valve = owner(&mut doc, old, &[h], false);
        retag(&mut doc, valve, new);
        assert_eq!(sync_paired_canvas_tag_texts(&mut doc), vec![h]);
        assert_eq!(value(&doc, h), format!("{new}{suffix}"));
        assert!(sync_paired_canvas_tag_texts(&mut doc).is_empty());
    }
}
