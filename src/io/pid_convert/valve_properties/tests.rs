use super::*;
use crate::io::pid_publish::{classes::materialize_export_item_with_map, default_class_map};
use serde_json::json;

fn gate() -> ExportItem {
    ExportItem {
        class: "PIDPipingComponent".into(),
        uid: "synthetic-1".into(),
        name: Some("Example007B".into()),
        variant_id: Some("PIDPipingComponent#11".into()),
        symbol_path: Some(r"Piping\Valves\2 Way Common\Gate Valve Type 2.sym".into()),
        graphic_oids: vec![71],
        ..Default::default()
    }
}

#[test]
fn gate_model_is_a_candidate_only_and_never_a_tag_lookup() {
    let item = gate();
    let map = default_class_map();
    let before = materialize_export_item_with_map(&item, map).unwrap().0;
    let review = inspect(&item, Some("VALVE_GATE"), map).unwrap();
    assert_eq!(review.tag.as_deref(), Some("Example007B"));
    assert_eq!(review.candidate.as_deref(), Some("Gate valve"));
    assert_eq!(review.model, FieldState::Missing);
    assert_eq!(review.diameter, FieldState::Missing);
    assert!(review.blocks_handover());
    assert_eq!(
        before,
        materialize_export_item_with_map(&item, map).unwrap().0
    );
    let attrs = &before
        .iter()
        .find(|(i, _)| i == "IPipingComponent")
        .unwrap()
        .1;
    assert!(attrs
        .iter()
        .any(|(k, v)| k == "PipModelCode" && v.is_empty()));
    let mut prefix = ExportItem {
        name: Some("GV1234".into()),
        ..Default::default()
    };
    prefix.class = item.class;
    assert!(inspect(&prefix, None, map).is_none());
}

#[test]
fn same_path_is_not_a_unique_class_or_variant() {
    let map = default_class_map();
    let mut item = gate();
    assert!(inspect(&item, None, map).unwrap().candidate.is_none());
    for id in ["#11", "#31", "#46"] {
        item.variant_id = Some(format!("PIDPipingComponent{id}"));
        let row = inspect(&item, Some("VALVE_GATE"), map).unwrap();
        assert_eq!(row.candidate.as_deref(), Some("Gate valve"));
    }
    item.variant_id = None;
    assert!(inspect(&item, Some("VALVE_GATE"), map)
        .unwrap()
        .candidate
        .is_none());
    item.variant_id = Some("PIDPipingComponent#01".into());
    assert!(inspect(&item, Some("VALVE_GATE"), map)
        .unwrap()
        .candidate
        .is_none());
    assert!(inspect(&gate(), Some("VALVE_BALL"), map)
        .unwrap()
        .candidate
        .is_none());
}

#[test]
fn same_name_changed_mapping_and_wrong_enum_are_rejected() {
    let mut map = default_class_map().clone();
    let idx = map
        .variants
        .iter()
        .position(|v| v.variant_id == "PIDPipingComponent#11")
        .unwrap();
    map.variants[idx]
        .codelist_values
        .remove("IPipingComponent.PipingComponentType3");
    assert!(inspect(&gate(), Some("VALVE_GATE"), &map)
        .unwrap()
        .candidate
        .is_none());
    let mut item = gate();
    item.attributes.insert(
        ("IPipingComponent".into(), "PipingComponentType3".into()),
        "@wrong".into(),
    );
    assert!(inspect(&item, Some("VALVE_GATE"), default_class_map())
        .unwrap()
        .candidate
        .is_none());
    let mut duplicate = default_class_map().clone();
    duplicate.variants.push(duplicate.variants[idx].clone());
    assert!(inspect(&gate(), Some("VALVE_GATE"), &duplicate)
        .unwrap()
        .candidate
        .is_none());
}

#[test]
fn explicit_clear_and_existing_value_survive_promotion() {
    for value in ["", "independent"] {
        let mut props =
            json!({"_valve_model":value, "__overrides":["_valve_model"], "公称直径":"1/2 in"});
        remember_model(props.as_object_mut().unwrap(), Some("Globe valve"));
        assert_eq!(props["_valve_model"], value);
        let mut item = gate();
        item.attributes.insert(
            ("IPipingComponent".into(), "PipModelCode".into()),
            value.into(),
        );
        item.attributes.insert(
            ("IPipeCrossSectionItem".into(), "NominalDiameter".into()),
            "1/2 in".into(),
        );
        let row = inspect(&item, Some("VALVE_GATE"), default_class_map()).unwrap();
        assert_eq!(
            row.model,
            if value.is_empty() {
                FieldState::Empty
            } else {
                FieldState::Value
            }
        );
        assert!(row.blocks_handover());
    }
}

#[test]
fn direct_and_author_review_agree_after_reopen_without_using_the_prefix() {
    let mut item = gate();
    item.name = Some("GLV0001Z".into());
    let kind = recognized_kind("gate", "shape strokes").unwrap();
    assert!(recognized_kind("block-valve", "shape strokes").is_none());
    assert!(recognized_kind("gate", "gate valve type 2").is_none());
    let mut props = json!({"_variant_id":item.variant_id, "_symbol_path":item.symbol_path,
                           "_sppid_class":item.class,"_valve_kind":kind});
    let mut direct = Inputs::default();
    direct.recognized(&item, Some(kind));
    let reopened: Value = serde_json::from_str(&props.to_string()).unwrap();
    let mut author = Inputs::default();
    author.authored(&item, "VALVE", reopened.as_object().unwrap());
    let r = direct.reviews(std::slice::from_ref(&item), default_class_map());
    assert_eq!(
        r,
        author.reviews(std::slice::from_ref(&item), default_class_map())
    );
    assert_eq!(r[0].candidate.as_deref(), Some("Gate valve"));
    props.as_object_mut().unwrap().remove("_variant_id");
    let mut missing = Inputs::default();
    missing.authored(&item, "VALVE", props.as_object().unwrap());
    let result = missing.reviews(&[item], default_class_map());
    assert!(result[0].candidate.is_none() && result[0].blocks_handover());
}

#[test]
fn attributed_model_and_unit_conflicts_do_not_rewrite_the_source() {
    let mut item = gate();
    item.attributes.insert(
        ("IPipeCrossSectionItem".into(), "NominalDiameter".into()),
        "1/2 in".into(),
    );
    let mut inputs = Inputs::default();
    inputs.recognized(&item, Some("VALVE_GATE"));
    item.attributes.insert(
        ("IPipingComponent".into(), "PipModelCode".into()),
        "Ball valve".into(),
    );
    let r = inputs.reviews(std::slice::from_ref(&item), default_class_map());
    assert_eq!(r[0].model_source, Origin::External);
    assert_eq!(r[0].diameter_source, Origin::Recognition);
    assert!(r[0].issues.iter().any(|s| s == "model_conflict"));
    for raw in [
        "0 mm", "1/0 in", "50", "1.5 MPa", "NaN mm", "-2 mm", "1//2 in", "1-2/2 in", "1..5 in",
    ] {
        assert!(!valid_diameter(raw), "{raw}");
    }
    for raw in ["1-1/2 in", "1 1/2 in", "1/2 in", "0.5 in", "25 mm", "6 in"] {
        assert!(valid_diameter(raw), "{raw}");
    }
}

#[test]
fn legacy_or_reused_graphics_cannot_silently_claim_a_valve_kind() {
    let item = gate();
    let mut legacy = Inputs::default();
    let props = json!({"_variant_id":item.variant_id, "_symbol_path":item.symbol_path,"_sppid_class":item.class});
    legacy.authored(&item, "FITTING", props.as_object().unwrap());
    let r = legacy.reviews(&[item], default_class_map());
    assert_eq!(r[0].kind, None);
    assert_eq!(r[0].candidate, None);
    assert!(r[0].blocks_handover());
}

#[test]
fn verified_globe_and_ball_share_the_report_without_changing_size() {
    for (kind, name, id, path) in [
        ("VALVE_GLOBE", "Globe valve", "06", "Globe Valve Type 1.sym"),
        ("VALVE_BALL", "Ball valve", "01", "Ball Valve Type 2.sym"),
    ] {
        let mut item = gate();
        item.variant_id = Some(format!("PIDPipingComponent#{id}"));
        item.symbol_path = Some(format!("Piping/Valves/2 Way Common/{path}"));
        item.attributes.insert(
            ("IPipingComponent".into(), "PipModelCode".into()),
            name.into(),
        );
        item.attributes.insert(
            ("IPipeCrossSectionItem".into(), "NominalDiameter".into()),
            "25 mm".into(),
        );
        let r = inspect(&item, Some(kind), default_class_map()).unwrap();
        assert_eq!(r.candidate.as_deref(), Some(name));
        assert!(r.issues.is_empty());
        assert!(
            r.blocks_handover(),
            "other required fields are not yet attested"
        );
    }
}

#[test]
fn class_map_identity_is_not_authority_to_assign_the_source_type() {
    let item = gate();
    let check = |family: &str| {
        author_kind(
            Some(family),
            &item.class,
            item.variant_id.as_deref(),
            item.symbol_path.as_deref(),
        )
    };
    assert_eq!(check("VALVE_GATE"), Some("VALVE_GATE"));
    assert_eq!(check("VALVE_GLOBE"), None);
    let mut map = default_class_map().clone();
    map.schema_version += 1;
    let reviewed = inspect(&item, Some("VALVE_GATE"), &map).unwrap();
    assert!(reviewed.candidate.is_none());
}

#[test]
fn stale_mappings_and_external_overrides_cannot_erase_an_explicit_clear() {
    let mut item = gate();
    item.attributes.insert(
        ("IPipingComponent".into(), "PipModelCode".into()),
        "".into(),
    );
    let props = json!({"_valve_model":"","__overrides":["_valve_model"],"_valve_kind":"VALVE_GATE",
        "_variant_id":item.variant_id, "_symbol_path":item.symbol_path,"_sppid_class":item.class});
    let mut inputs = Inputs::default();
    inputs.authored(&item, "VALVE", props.as_object().unwrap());
    item.attributes.insert(
        ("IPipingComponent".into(), "PipModelCode".into()),
        "Gate valve".into(),
    );
    let row = inputs.reviews(&[item], default_class_map()).pop().unwrap();
    assert!(row.issues.iter().any(|x| x == "explicit_override_conflict"));
    assert_eq!(row.model_source, Origin::External);
}

#[test]
fn invalid_three_level_chain_is_not_a_candidate() {
    let mut item = gate();
    item.class = "PIDInlineInstrument".into();
    let row = inspect(&item, Some("VALVE_GATE"), default_class_map()).unwrap();
    assert!(row.candidate.is_none());
    let mut orphan = gate();
    orphan.symbol_path = Some(r"Piping\Valves\2 Way Common\Gate Valve Type 1.sym".into());
    assert!(inspect(&orphan, Some("VALVE_GATE"), default_class_map())
        .unwrap()
        .candidate
        .is_none());
    let mut props =
        json!({"_variant_id":"", "_symbol_path":orphan.symbol_path,"_sppid_class":orphan.class});
    assert!(require_selectors(props.as_object().unwrap()).is_err());
    props["_variant_id"] = json!("PIDPipingComponent#11");
    assert!(require_selectors(props.as_object().unwrap()).is_ok());
}

#[test]
fn changing_the_project_rule_does_not_leak_into_the_next_instance() {
    let mut a = gate();
    let mut b = a.clone();
    b.uid = "synthetic-2".into();
    b.name = Some("Example007C".into());
    let mut inputs = Inputs::default();
    inputs.recognized(&a, Some("VALVE_GATE"));
    inputs.recognized(&b, Some("VALVE_GATE"));
    a.attributes.insert(
        ("IPipeCrossSectionItem".into(), "NominalDiameter".into()),
        "2 in".into(),
    );
    let r = inputs.reviews(&[a, b], default_class_map());
    assert_eq!(r.len(), 2);
    assert_eq!(r[0].diameter_source, Origin::External);
    assert_eq!(r[1].diameter_source, Origin::Missing);
    assert_ne!(r[0].tag, r[1].tag);
}

#[test]
fn explicit_model_cannot_give_a_gate_two_artificial_faces() {
    let mut props = json!({"_valve_model":"Gate valve", "__overrides":["_valve_model"]});
    remember_model(props.as_object_mut().unwrap(), None);
    assert_eq!(props["_valve_model"], "Gate valve");
    assert!(!legacy_faces(props.as_object().unwrap()));
    props["_valve_model"] = json!("");
    remember_model(props.as_object_mut().unwrap(), Some("Ball valve"));
    assert_eq!(props["_valve_model"], "");
    assert!(legacy_faces(props.as_object().unwrap()));
    let old = json!({"_valve_model":"Globe valve"});
    assert!(legacy_faces(old.as_object().unwrap()));
}

#[test]
fn pending_project_instances_are_counted_once_even_with_multiple_reasons() {
    let row = inspect(&gate(), Some("VALVE_GATE"), default_class_map()).unwrap();
    assert!(row.issues.len() >= 2);
    let pending = project_blockers(&[row.clone(), row], |_, _| panic!("no complete attributes"));
    assert_eq!(pending.values().sum::<usize>(), 2);
}

#[test]
fn valve_candidate_does_not_change_the_materialized_bundle() {
    use crate::io::pid_publish::{export_drawing_bundle_with_map, ExportDrawing, UidAllocator};
    let mut uids = UidAllocator::new("LOCAL", "SYNTHETIC");
    let mut drawing =
        ExportDrawing::new("LOCAL", uids.alloc_primary_uid(None, "sheet"), "SYNTHETIC");
    let mut item = gate();
    item.uid = uids.alloc_primary_uid(None, "sample");
    drawing.items.push(item);
    let map = default_class_map();
    let before = export_drawing_bundle_with_map(&drawing, map).unwrap().0;
    let mut input = Inputs::default();
    input.recognized(&drawing.items[0], Some("VALVE_GATE"));
    let audit = input.reviews(&drawing.items, map);
    let after = export_drawing_bundle_with_map(&drawing, map).unwrap().0;
    assert_eq!(before, after);
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].graphic_oids, vec![71]);
    let xml = std::str::from_utf8(&after.data_xml).unwrap();
    assert!(xml.contains("PipModelCode=\"\""));
    assert!(!xml.contains("PipModelCode=\"Gate valve\""));
    assert!(xml.contains("PipingComponentType3="));
    assert!(!xml.contains("NominalDiameter="));
    assert_eq!(
        serde_json::from_str::<Vec<ValveReview>>(&serde_json::to_string(&audit).unwrap()).unwrap(),
        audit
    );
}

#[test]
fn same_tag_overlay_must_not_authorize_two_distinct_valves() {
    let mut a = gate();
    let mut b = gate();
    b.uid = "synthetic-2".into();
    b.graphic_oids = vec![72];
    let mut inputs = Inputs::default();
    for item in [&mut a, &mut b] {
        inputs.recognized(item, Some("VALVE_GATE"));
        item.attributes.insert(
            ("IPipingComponent".into(), "PipModelCode".into()),
            "Gate valve".into(),
        );
        item.attributes.insert(
            ("IPipeCrossSectionItem".into(), "NominalDiameter".into()),
            "50 mm".into(),
        );
    }
    let rows = inputs.reviews(&[a, b], default_class_map());
    assert_eq!(rows.len(), 2);
    assert!(rows
        .iter()
        .all(|r| r.issues.iter().any(|s| s == "external_tag_ambiguous")));
}

#[test]
fn repeated_promotion_cannot_silently_drop_unmarked_legacy_edits() {
    let mut p = json!({"_valve_model":"custom", "公称直径":"", "ModelCode":"local"});
    remember_model(p.as_object_mut().unwrap(), Some("Ball valve"));
    assert_eq!(p["_valve_model"], "custom");
    assert_eq!(p["ModelCode"], "local");
    assert_eq!(p["公称直径"], "");
    let mut automatic = json!({});
    remember_model(automatic.as_object_mut().unwrap(), Some("Ball valve"));
    remember_model(automatic.as_object_mut().unwrap(), None);
    assert!(automatic.get("_valve_model").is_none());
    assert!(!legacy_faces(automatic.as_object().unwrap()));
}

#[test]
fn ownership_and_required_fields_are_checked_independently() {
    let mut item = gate();
    item.attributes.insert(
        ("IPipeCrossSectionItem".into(), "NominalDiameter".into()),
        "25 mm".into(),
    );
    let mut inputs = Inputs::default();
    let mut props = json!({
        "_sppid_class":item.class, "_variant_id":item.variant_id, "_symbol_path":item.symbol_path,
        "_valve_kind":"VALVE_GATE", "ModelCode":"a local field", "Name":"Valve",
        "DriveModel":"", "ConnectionType":"10001", "公称直径":"25 mm",
        "__overrides":["公称直径","DriveModel"]
    });
    inputs.authored(&item, "FITTING", props.as_object().unwrap());
    let row = inputs
        .reviews(std::slice::from_ref(&item), default_class_map())
        .pop()
        .unwrap();
    assert_eq!(row.model, FieldState::Missing);
    assert_eq!(row.diameter_source, Origin::Override);
    assert!(row.issues.iter().any(|v| v == "connection_type_conflict"));
    let pending = |key: &str| row.unverified_required.iter().any(|name| name == key);
    assert!(pending("TagSequenceNo"));
    assert!(!pending("NominalDiameter"));
    assert!(!pending("ModelCode"));
    assert!(pending("DriveModel"));
    props["ConnectionType"] = json!("10000");
    inputs.authored(&item, "FITTING", props.as_object().unwrap());
    let report = inputs.reviews(&[item], default_class_map()).pop().unwrap();
    assert!(!report
        .issues
        .iter()
        .any(|v| v == "connection_type_conflict"));
}

#[test]
fn wrong_class_of_an_existing_author_is_not_upgraded() {
    let item = gate();
    let mut inputs = Inputs::default();
    let props = json!({"_sppid_class":item.class,"_variant_id":item.variant_id,
                     "_symbol_path":item.symbol_path,"_valve_kind":"VALVE_GATE"});
    inputs.authored(&item, "VALVE_BALL", props.as_object().unwrap());
    let row = inputs.reviews(&[item], default_class_map()).pop().unwrap();
    assert_eq!(row.candidate, None);
    assert!(row.issues.iter().any(|x| x == "author_type_conflict"));
}

#[test]
fn absent_and_explicitly_cleared_fields_remain_distinct_for_a_confirmed_instance() {
    let mut item = gate();
    item.attributes.insert(
        ("IPipingComponent".into(), "PipModelCode".into()),
        "Gate valve".into(),
    );
    item.attributes.insert(
        ("IPipeCrossSectionItem".into(), "NominalDiameter".into()),
        "25 mm".into(),
    );
    let mut props = json!({"_sppid_class":item.class,"_variant_id":item.variant_id,
        "_symbol_path":item.symbol_path,"_valve_kind":"VALVE_GATE"});
    for key in &valve::profile().required {
        props[key.as_str()] = json!("supplied");
    }
    props["ConnectionType"] = json!("10000");
    props["ItemTag"] = json!(item.name);
    props["NominalDiameter"] = json!("25 mm");
    let mut inputs = Inputs::default();
    inputs.authored(&item, "VALVE", props.as_object().unwrap());
    let approved = inputs.reviews(std::slice::from_ref(&item), default_class_map());
    assert_eq!(
        project_blockers(&approved, |_, _| Ok(()))
            .values()
            .sum::<usize>(),
        0
    );
    assert_eq!(
        project_blockers(&approved, |_, _| Err("wrong_library".into()))["wrong_library"],
        1
    );
    props["Name"] = json!("");
    inputs.authored(&item, "VALVE", props.as_object().unwrap());
    let empty = inputs.reviews(std::slice::from_ref(&item), default_class_map());
    assert_eq!(empty[0].unverified_required, ["Name"]);
    assert_eq!(
        project_blockers(&empty, |_, _| Ok(()))
            .values()
            .sum::<usize>(),
        1
    );
    props["Name"] = json!("Valve");
    props["ItemTag"] = json!("other");
    inputs.authored(&item, "VALVE", props.as_object().unwrap());
    let conflict = inputs.reviews(&[item], default_class_map());
    assert_eq!(
        project_blockers(&conflict, |_, _| Ok(()))
            .values()
            .sum::<usize>(),
        1
    );
}

#[test]
fn changing_external_attributes_never_overwrites_an_explicit_author_value() {
    let mut item = gate();
    item.attributes.insert(
        ("IPipeCrossSectionItem".into(), "NominalDiameter".into()),
        "25 mm".into(),
    );
    let props = json!({"_sppid_class":item.class, "_variant_id":item.variant_id,
        "_symbol_path":item.symbol_path,"_valve_kind":"VALVE_GATE","__overrides":["公称直径"]});
    let mut inputs = Inputs::default();
    inputs.authored(&item, "VALVE", props.as_object().unwrap());
    item.attributes.insert(
        ("IPipeCrossSectionItem".into(), "NominalDiameter".into()),
        "50 mm".into(),
    );
    assert!(inputs
        .validate_overlay(std::slice::from_ref(&item))
        .is_err());
    item.attributes.insert(
        ("IPipeCrossSectionItem".into(), "NominalDiameter".into()),
        "25 mm".into(),
    );
    assert!(inputs.validate_overlay(&[item]).is_ok());
}

#[test]
fn newly_seen_type_resolution_does_not_reuse_unknown_source_paths() {
    let mut item = gate();
    let v = inspect(&item, Some("VALVE_GATE"), default_class_map()).unwrap();
    assert_eq!(v.native_type, Some(18));
    assert_eq!(v.connection_type, Some(10000));
    assert_eq!(v.leaf.as_deref(), Some("GAT"));
    item.symbol_path = Some("other/Gate Valve Type 2.sym".into());
    let row = inspect(&item, Some("VALVE_GATE"), default_class_map()).unwrap();
    assert!(row.native_type.is_none() && row.leaf.is_none());
}

#[test]
fn explicit_native_type_conflicts_override_a_matching_graphic() {
    let item = gate();
    let mut inputs = Inputs::default();
    let mut props = json!({"_sppid_class":item.class,"_variant_id":item.variant_id,
        "_symbol_path":item.symbol_path,"_valve_kind":"VALVE_GATE",
        "PipingCompClass":"6","PipingCompSubclass":"1","PipingCompType":18});
    inputs.authored(&item, "FITTING", props.as_object().unwrap());
    let row = inputs
        .reviews(std::slice::from_ref(&item), default_class_map())
        .pop()
        .unwrap();
    assert_eq!(row.native_type, Some(18));
    for name in ["PipingCompClass", "PipingCompSubclass", "PipingCompType"] {
        let old = props[name].clone();
        props[name] = json!("23");
        inputs.authored(&item, "FITTING", props.as_object().unwrap());
        let review = inputs
            .reviews(std::slice::from_ref(&item), default_class_map())
            .pop()
            .unwrap();
        assert!(
            review.candidate.is_none() && review.issues.iter().any(|i| i == "native_type_conflict")
        );
        props[name] = old;
    }
}

#[test]
fn a_changed_external_key_is_blocked_before_drawing_materialization() {
    let mut first = gate();
    let mut second = gate();
    second.name = Some("Example-007B".into());
    second.uid = "synthetic-2".into();
    let mut inputs = Inputs::default();
    inputs.recognized(&first, Some("VALVE_GATE"));
    inputs.recognized(&second, Some("VALVE_GATE"));
    first.attributes.insert(
        ("IPipeCrossSectionItem".into(), "NominalDiameter".into()),
        "50 mm".into(),
    );
    assert!(inputs.validate_overlay(&[first, second]).is_err());
}

#[test]
fn malformed_or_inconsistent_overlay_is_always_unresolved() {
    let mut item = gate();
    item.attributes.insert(
        ("IPipeCrossSectionItem".into(), "NominalDiameter".into()),
        "25 mm".into(),
    );
    let mut inputs = Inputs::default();
    let props = json!({"_variant_id":item.variant_id,"_symbol_path":item.symbol_path,"_sppid_class":item.class,
        "_valve_kind":"VALVE_GATE","NominalDiameter":"50 mm"});
    inputs.authored(&item, "FITTING", props.as_object().unwrap());
    let row = inputs
        .reviews(std::slice::from_ref(&item), default_class_map())
        .pop()
        .unwrap();
    assert!(row.issues.iter().any(|x| x == "instance_diameter_conflict"));
}

#[test]
fn compatible_old_reference_cannot_supply_a_new_type_without_evidence() {
    let mut p = json!({"_sppid_class":"PIDPipingComponent","_variant_id":"PIDPipingComponent#11",
        "_symbol_path":gate().symbol_path,"_valve_kind":"VALVE_GATE","PipingCompType":28});
    let mut i = Inputs::default();
    i.authored(&gate(), "FITTING", p.as_object().unwrap());
    assert_eq!(i.reviews(&[gate()], default_class_map())[0].candidate, None);
    p["PipingCompType"] = json!(18);
    p["ConnectionType"] = json!("");
    i.authored(&gate(), "VALVE_GATE", p.as_object().unwrap());
    assert!(i.reviews(&[gate()], default_class_map())[0]
        .issues
        .iter()
        .any(|x| x == "connection_type_conflict"));
}

#[test]
fn template_mapping_cannot_be_used_to_assert_a_real_project_connection() {
    let mut item = gate();
    item.attributes.insert(
        ("IPipingComponent".into(), "PipModelCode".into()),
        "Gate valve".into(),
    );
    item.attributes.insert(
        ("IPipeCrossSectionItem".into(), "NominalDiameter".into()),
        "25 mm".into(),
    );
    let mut inputs = Inputs::default();
    inputs.recognized(&item, Some("VALVE_GATE"));
    let row = inputs.reviews(&[item], default_class_map()).pop().unwrap();
    assert_eq!(row.connection_type, Some(10000));
    assert!(row
        .unverified_required
        .iter()
        .any(|x| x == "ConnectionType"));
}

#[test]
fn a_manual_model_after_promotion_is_never_new_geometry() {
    let mut p = json!({"_valve_kind":"VALVE_GATE"});
    remember_model(p.as_object_mut().unwrap(), None);
    p["_valve_model"] = json!("Gate valve");
    p["__overrides"] = json!(["_valve_model"]);
    assert!(!legacy_faces(p.as_object().unwrap()));
    p["_legacy_valve_faces"] = json!("false");
    assert!(!legacy_faces(p.as_object().unwrap()));
    let mut existing = json!({"_valve_kind":"VALVE_BALL"});
    remember_model(existing.as_object_mut().unwrap(), Some("Ball valve"));
    existing["_valve_model"] = json!("");
    assert!(legacy_faces(existing.as_object().unwrap()));
}

#[test]
fn missing_or_cleared_model_stays_unverified_for_every_reviewed_family() {
    for family in &valve::profile().valves {
        let variant = default_class_map()
            .variants
            .iter()
            .find(|v| v.variant_id == family.default_variant)
            .unwrap();
        let view = family
            .views
            .iter()
            .find(|v| variant.symbol_paths.contains(&v.path.replace('/', "\\")))
            .unwrap();
        for value in [None, Some(""), Some("  ")] {
            let mut item = gate();
            item.variant_id = Some(family.default_variant.clone());
            item.symbol_path = Some(view.path.clone());
            let mut props = json!({
                "_sppid_class": item.class, "_symbol_path": item.symbol_path,
                "_variant_id": item.variant_id, "_valve_kind": family.kind,
                "ModelCode": family.description, "ConnectionType": view.connection_type,
                "ItemTag": item.name, "PipingCompType": family.component_type
            });
            if let Some(raw) = value {
                props["_valve_model"] = json!(raw);
                props["__overrides"] = json!(["_valve_model"]);
                item.attributes.insert(
                    ("IPipingComponent".into(), "PipModelCode".into()),
                    raw.to_owned(),
                );
            }
            let original = item.clone();
            let mut inputs = Inputs::default();
            inputs.authored(&item, "FITTING", props.as_object().unwrap());
            let rows = inputs.reviews(std::slice::from_ref(&item), default_class_map());
            assert_eq!(rows.len(), 1);
            let row = &rows[0];
            assert_eq!(row.candidate.as_deref(), Some(family.description.as_str()));
            assert_eq!(row.model_value.as_deref(), value);
            let (state, source) = match value {
                None => (FieldState::Missing, Origin::Missing),
                Some(_) => (FieldState::Empty, Origin::Override),
            };
            assert_eq!((row.model, row.model_source), (state, source));
            assert_eq!(row.diameter, FieldState::Missing);
            assert!(row.issues.iter().any(|s| s == "model_unconfirmed"));
            assert!(row.issues.iter().any(|s| s == "diameter_missing"));
            assert!(row.blocks_handover());
            assert!(row
                .unverified_required
                .iter()
                .any(|s| s == "NominalDiameter"));
            assert!(!row.unverified_required.iter().any(|s| s == "ModelCode"));
            assert_eq!(item, original);
            let (interfaces, _) =
                materialize_export_item_with_map(&item, default_class_map()).unwrap();
            let attr = |iface: &str, key: &str| {
                interfaces
                    .iter()
                    .find(|(name, _)| name == iface)?
                    .1
                    .iter()
                    .find(|(name, _)| name == key)
                    .map(|(_, v)| v.as_str())
            };
            assert_eq!(
                attr("IPipingComponent", "PipModelCode"),
                Some(value.unwrap_or_default())
            );
            assert_eq!(attr("IPipeCrossSectionItem", "NominalDiameter"), None);

            // Isolate the model as the only unconfirmed field. A generic
            // ModelCode or a complete source-field checklist cannot supply it.
            for key in &valve::profile().required {
                if props.get(key.as_str()).is_none() {
                    props[key.as_str()] = json!("supplied");
                }
            }
            props["NominalDiameter"] = json!("25 mm");
            item.attributes.insert(
                ("IPipeCrossSectionItem".into(), "NominalDiameter".into()),
                "25 mm".into(),
            );
            inputs.authored(&item, "FITTING", props.as_object().unwrap());
            let isolated = inputs.reviews(std::slice::from_ref(&item), default_class_map());
            assert_eq!(isolated.len(), 1);
            assert!(isolated[0].unverified_required.is_empty());
            assert_eq!(isolated[0].issues, ["model_unconfirmed"]);
            assert_eq!(
                project_blockers(&isolated, |_, _| Ok(()))["model_unconfirmed"],
                1
            );

            props["_valve_model"] = json!(family.description);
            props["__overrides"] = json!(["_valve_model"]);
            item.attributes.insert(
                ("IPipingComponent".into(), "PipModelCode".into()),
                family.description.clone(),
            );
            inputs.authored(&item, "FITTING", props.as_object().unwrap());
            let explicit = inputs.reviews(std::slice::from_ref(&item), default_class_map());
            assert_eq!(explicit.len(), 1);
            assert_eq!(explicit[0].model_source, Origin::Override);
            assert!(!explicit[0].blocks_handover());
        }
    }
}

// The synthetic values here establish field presence only. No project
// enumeration or release approval is inferred from them.
#[test]
fn installed_project_checks_reopened_fields_and_manual_overrides() {
    use crate::pid::persist::PidAuthor;
    use crate::pid::propagate::set_prop_manual;
    use document::entities::Line;
    use document::types::Vector3;
    use document::{Document, Dwg, Dxf, EntityType, Format};

    crate::pid::engineering::valve_tests::with_valve_project(|catalogue, root| {
        let verify = |path: &str, kind: &str| catalogue.verified_valve(path, kind, root);
        let mut doc = Document::new();
        doc.version = document::DxfVersion::AC1032;
        let mut records = Vec::new();
        for (i, family) in valve::profile().valves.iter().enumerate() {
            let view = &family.views[usize::from(family.kind != "VALVE_GLOBE")];
            let h = doc
                .add_entity(EntityType::Line(Line::from_points(
                    Vector3::new(i as f64, 1., 0.),
                    Vector3::new(i as f64, 2., 0.),
                )))
                .unwrap();
            let tag = format!("Example{i:04}B");
            let mut fields = json!({
                "_symbol_path":view.path,"_variant_id":family.default_variant,
                "_sppid_class":"PIDPipingComponent","_valve_kind":family.kind,
                "_nominal_diameter":"25 mm","ItemTag":tag,
                "ConnectionType":view.connection_type,"PipingCompClass":6,
                "PipingCompSubclass":1,"PipingCompType":family.component_type
            });
            for key in &valve::profile().required {
                if fields.get(key.as_str()).is_none() && key != "NominalDiameter" {
                    fields[key.as_str()] = json!("present");
                }
            }
            let mut author = PidAuthor::new("FITTING", &tag);
            author.props = fields.to_string();
            author.store(&mut doc, h);
            set_prop_manual(&mut doc, h, "公称直径", "40 mm").unwrap();
            set_prop_manual(&mut doc, h, "_valve_model", &family.description).unwrap();
            records.push((h, tag, family));
        }
        let dwg = Dwg.write(&doc).unwrap().0;
        let dxf = Dxf.write(&doc).unwrap().0;
        for mut fresh in [Dwg.read(&dwg).unwrap().0, Dxf.read(&dxf).unwrap().0] {
            for (h, tag, family) in &records {
                let author = PidAuthor::load(&fresh, *h).unwrap();
                let props: Value = serde_json::from_str(&author.props).unwrap();
                // Use the saved values at the input boundary of the review.
                let mut item = ExportItem {
                    uid: format!("synthetic-{}", h.value()),
                    name: Some(author.tag.clone()),
                    class: props["_sppid_class"].as_str().unwrap().to_owned(),
                    variant_id: props["_variant_id"].as_str().map(str::to_owned),
                    symbol_path: props["_symbol_path"].as_str().map(str::to_owned),
                    ..Default::default()
                };
                let model = ("IPipingComponent".to_string(), "PipModelCode".to_string());
                let diameter = (
                    "IPipeCrossSectionItem".to_string(),
                    "NominalDiameter".to_string(),
                );
                item.attributes.insert(
                    model.clone(),
                    props["_valve_model"].as_str().unwrap().to_owned(),
                );
                item.attributes.insert(
                    diameter.clone(),
                    props["公称直径"].as_str().unwrap().to_owned(),
                );
                let review = |object: &ExportItem, fields: &Value| {
                    let mut inputs = Inputs::default();
                    inputs.authored(object, &author.type_code, fields.as_object().unwrap());
                    inputs.reviews(std::slice::from_ref(object), default_class_map())
                };
                let rows = review(&item, &props);
                assert_eq!(rows.len(), 1);
                let row = &rows[0];
                assert_eq!(row.tag.as_ref(), Some(tag));
                assert_eq!(row.kind.as_ref(), Some(&family.kind));
                assert_eq!(row.model_value.as_ref(), Some(&family.description));
                assert_eq!(row.diameter_value.as_deref(), Some("40 mm"));
                assert_eq!(
                    (row.model_source, row.diameter_source),
                    (Origin::Override, Origin::Override)
                );
                assert!(project_blockers(&rows, verify).is_empty());
                for key in &valve::profile().required {
                    let mut missing = props.clone();
                    let mut object = item.clone();
                    missing.as_object_mut().unwrap().remove(key);
                    match key.as_str() {
                        "NominalDiameter" => {
                            object.attributes.remove(&diameter);
                        }
                        "ItemTag" => object.name = None,
                        _ => {}
                    }
                    let negative = review(&object, &missing);
                    assert_eq!(negative[0].unverified_required, [key.as_str()]);
                    assert_eq!(
                        project_blockers(&negative, verify).values().sum::<usize>(),
                        1
                    );
                }
                let mut wrong = props.clone();
                wrong["PipingCompType"] = json!(999);
                let negative = review(&item, &wrong);
                assert_eq!(
                    project_blockers(&negative, verify)["native_type_conflict"],
                    1
                );
                assert!(negative[0].candidate.is_none());
                let mut overlay = Inputs::default();
                overlay.authored(&item, &author.type_code, props.as_object().unwrap());
                let mut altered = item.clone();
                altered.attributes.insert(diameter, "80 mm".into());
                assert!(overlay.validate_overlay(&[altered]).is_err());
                set_prop_manual(&mut fresh, *h, "_valve_model", "").unwrap();
                let cleared = PidAuthor::load(&fresh, *h).unwrap();
                let fields: Value = serde_json::from_str(&cleared.props).unwrap();
                item.attributes
                    .insert(model, fields["_valve_model"].as_str().unwrap().to_owned());
                let negative = review(&item, &fields);
                assert_eq!(
                    (negative[0].model, negative[0].model_source),
                    (FieldState::Empty, Origin::Override)
                );
                assert_eq!(project_blockers(&negative, verify)["model_unconfirmed"], 1);
                let original_path = root.join(item.symbol_path.as_ref().unwrap());
                let source = std::fs::read(&original_path).unwrap();
                std::fs::write(&original_path, b"changed").unwrap();
                assert_eq!(project_blockers(&rows, verify).values().sum::<usize>(), 1);
                std::fs::write(&original_path, source).unwrap();
            }
        }
    });
}

/// Exercise the native publish dependency and the saved catalogue together.
/// The pipe and valve are synthetic. No project files are read from the host.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn installed_valve_review_preserves_native_pipeline_identity() {
    use crate::io::pid_publish::{
        pipeline_uid, synthesize_piping_network, ExportDrawing, PipeRunInput, SymbolEndpointRef,
        UidAllocator,
    };

    crate::pid::engineering::valve_tests::with_valve_project(|library, root| {
        let mut alloc = UidAllocator::new("P01", "VALVE-TEST");
        let mut drawing =
            ExportDrawing::new("P01", alloc.alloc_primary_uid(None, "sheet"), "VALVE-TEST");
        let mut item = gate();
        item.uid = alloc.alloc_primary_uid(None, "valve");
        let endpoint = SymbolEndpointRef {
            symbol_uid: item.uid.clone(),
            sppid_class: item.class.clone(),
            bbox: (-1., -1., 1., 1.),
            ports: vec![(-1., 0.), (1., 0.)],
        };
        let mut inputs = Inputs::default();
        inputs.recognized(&item, Some("VALVE_GATE"));
        drawing.items.push(item);
        let initial = inputs.reviews(&drawing.items, default_class_map());
        let run = PipeRunInput {
            start: (-10., 0.),
            end: (-1., 0.),
            line_label: Some("50 mm-PG-1001-B2".into()),
            graphic_oid: Some(72),
        };
        let stats =
            synthesize_piping_network(&mut drawing, &mut alloc, &[endpoint], &[run], 0.1).unwrap();
        assert_eq!(stats.pipelines, 1);
        assert_eq!(stats.piping_ports, 1);
        let pipe = drawing
            .items
            .iter()
            .find(|it| it.class == "PIDPipeline")
            .unwrap();
        let name = pipe.name.as_deref().unwrap();
        assert_eq!(name, "50 mm-PG-1001-B2");
        let expected = pid_parse::publish::pipeline::pipeline_uid("P01", name);
        assert_eq!(pipe.uid, expected);
        assert_eq!(pipeline_uid("P01", name), expected);
        assert_ne!(pipeline_uid("P02", name), expected);
        let connector = drawing
            .relations
            .iter()
            .find(|r| r.def_uid == "PipingConnectors" && r.uid2 == expected)
            .unwrap();
        assert!(drawing
            .relations
            .iter()
            .any(|r| r.def_uid == "PipingEnd2Conn" && r.uid2 == connector.uid1));
        let before = drawing.clone();
        let rows = inputs.reviews(&drawing.items, default_class_map());
        assert_eq!(rows, initial);
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        library
            .verified_valve(
                row.reference.as_deref().unwrap(),
                row.kind.as_deref().unwrap(),
                root,
            )
            .unwrap();
        assert_eq!(row.model, FieldState::Missing);
        assert_eq!(row.diameter, FieldState::Missing);
        assert!(row.issues.iter().any(|s| s == "model_unconfirmed"));
        assert_eq!(drawing.items, before.items);
        assert_eq!(drawing.relations, before.relations);
    });
}

/// The read side accepts only a JSON boolean. A text projection cannot
/// distinguish a true flag from a literal supplied by an older file.
#[test]
fn reused_valve_grade_edit_preserves_boolean_and_override_semantics() {
    use crate::pid::persist::PidAuthor;
    use crate::pid::propagate::{set_prop_manual, split_props};
    use document::entities::Line;
    use document::types::Vector3;
    use document::{Document, Dwg, Dxf, EntityType, Format};

    for marker in [
        Some(json!(true)),
        Some(json!(false)),
        Some(json!("true")),
        None,
    ] {
        let mut doc = Document::new();
        doc.version = document::DxfVersion::AC1032;
        let h = doc
            .add_entity(EntityType::Line(Line::from_points(
                Vector3::new(0., 0., 0.),
                Vector3::new(2., 0., 0.),
            )))
            .unwrap();
        let mut author = PidAuthor::new("FITTING", "EXAMPLE001B");
        let mut fields = json!({
            "管道等级":"A", "公称直径":"", "_nominal_diameter":"25 mm",
            "_valve_kind":"VALVE_GATE", "_legacy_valve_faces":false,
            "ConnectionType":10000, "__overrides":["公称直径"],
            "_valve_model":"", "other":[true, null, {"n":7}]
        });
        if let Some(value) = marker.clone() {
            fields["_source_reused"] = value;
        }
        author.props = fields.to_string();
        author.store(&mut doc, h);
        set_prop_manual(&mut doc, h, "管道等级", "B").unwrap();
        fields["管道等级"] = json!("B");
        fields["__overrides"] = json!(["公称直径", "管道等级"]);
        let dwg = Dwg.write(&doc).unwrap().0;
        let dxf = Dxf.write(&doc).unwrap().0;
        for reopened in [Dwg.read(&dwg).unwrap().0, Dxf.read(&dxf).unwrap().0] {
            let saved = PidAuthor::load(&reopened, h).unwrap();
            let props: Value = serde_json::from_str(&saved.props).unwrap();
            assert_eq!(props.get("_source_reused"), marker.as_ref());
            assert_eq!(props, fields);
            assert_eq!(saved.tag, "EXAMPLE001B");
            assert!(split_props(&saved.props).1.contains("公称直径"));
        }
    }
}
