//! Synthetic catalogue sent through the normal decoder and on-disk project APIs.
//! All placement profiles and matching source files are synthetic.
use super::*;
use crate::pid::valve::{self, ValveType, View};

fn source(view: &View) -> String {
    format!("synthetic source for {}", view.path)
}

fn entry(family: &ValveType, view: &View) -> Value {
    let points: Vec<_> = (1..=family.ports)
        .map(|n| {
            json!({
                "number":n, "at":[2 * n as i32 - 3, 0], "native_type":"sample",
                "angles":[0.0], "capacity":1, "direction":"unknown"
            })
        })
        .collect();
    json!({
        "path":view.path, "id":hash(format!("{}\0{}", valve::profile().standard, view.path)),
        "role":"element", "title":"same title", "code":"", "kind":"PipingComp",
        "index":{"CatalogItem":view.path.replace('/', "\\"), "ItemType":"PipingComp",
                 "Class":"6", "Subclass":"1", "Type":family.component_type.to_string()},
        "type_code":family.kind, "usage":1, "sha256":hash(source(view)),
        "view_sha256":hash(&view.path), "error":null, "port_sheet":6,
        "source_ports":family.ports, "ports":points, "anchors":[],
        "geometry":[{"kind":"line", "from":[-1,0], "to":[1,0]}],
        "valve":{"component_class":6, "component_subclass":1,
                 "component_type":family.component_type, "connection_type":view.connection_type}
    })
}

// The existing placement validator binds each line, point and style in this order.
fn reviewed() -> Value {
    let mut symbols = Vec::new();
    let mut mappings = Vec::new();
    let mut profiles = Vec::new();
    let globe = valve::by_kind("VALVE_GLOBE").unwrap();
    let evidence = hash("synthetic-only");
    for (family, angle, nominal) in [
        ("G1", 0_i16, "1/2\""),
        ("G1", 180, "1/2\""),
        ("G1", 270, "3/4\""),
        ("G2", 0, "2\""),
        ("G2", 270, "3/4\""),
    ] {
        let id = format!("globe_{}_{angle}", family.to_ascii_lowercase());
        let block = format!("PID_SYM_valve_{id}");
        let digest = hash(source(&globe.views[usize::from(family == "G2")]));
        let mut h = Sha256::new();
        for field in [
            ARCHIVE, &digest, &evidence, &block, family, nominal, "example",
        ] {
            h.update(field.as_bytes());
            h.update([0]);
        }
        h.update(6_u32.to_le_bytes());
        h.update(angle.to_le_bytes());
        h.update(2_f64.to_le_bytes());
        for v in [-1_f64, 0., 1., 0.] {
            h.update(v.to_le_bytes());
        }
        h.update([0, 0, 0]);
        h.update(0_i16.to_le_bytes());
        let mut ports = Vec::new();
        for (name, x) in [("P1", -1_f64), ("P2", 1.)] {
            h.update(name.as_bytes());
            h.update([0]);
            h.update(x.to_le_bytes());
            h.update(0_f64.to_le_bytes());
            ports.push(json!({"name":name, "at":[x,0.0], "type":"equal", "direction":"unknown"}));
        }
        symbols.push(json!({"id":id,"label":"example","ports":ports,
                            "geometry":[{"kind":"line","from":[-1,0],"to":[1,0]}]}));
        mappings.push(json!({"symbol":block, "types":["VALVE"]}));
        profiles.push(json!({"block":block,"family":family,"angle_deg":angle,
            "nominal":nominal,"span_mm":2.0,"strokes":[{"rgb":[0,0,0],"width":0}],
            "source":{"archive_sha256":ARCHIVE,"symbol_sha256":digest,"view":6,
                      "evidence_sha256":evidence,"definition_sha256":format!("{:x}",h.finalize())}}));
    }
    json!({"standard":"ANSI_SI_REVIEWED","categories":[{"id":"valve","label":"test","symbols":symbols}],
           "symbol_type_map":mappings,"inline_mm":profiles})
}

fn fixture() -> Value {
    let mut entries = Vec::new();
    for family in &valve::profile().valves {
        for view in &family.views {
            entries.push(entry(family, view));
        }
    }
    for i in entries.len()..728 {
        let path = format!("unrelated/{i}.sym");
        let empty = i == 727;
        entries.push(json!({"id":hash(format!("{}\0{path}", valve::profile().standard)),
            "path":path,"title":"unrelated","code":"","sha256":hash(&path),"view_sha256":hash(&path),
            "role":if empty {"placeholder"} else {"element"},"type_code":if empty {None} else {Some("FITTING")},
            "usage":0,"ports":[],"anchors":[],
            "geometry":if empty {json!([])} else {json!([{"kind":"line","from":[0,0],"to":[1,0]}])}
        }));
    }
    json!({"schema":SCHEMA,"standard_id":valve::profile().standard,"archive":ARCHIVE,
           "types":["FITTING","VALVE","VALVE_GATE","VALVE_GLOBE","VALVE_BALL"],
           "entries":entries,"reviewed":reviewed()})
}

struct Project(PathBuf);

impl Project {
    fn new(label: &str) -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};

        // Several parallel tests install a project with the same label. Claim a
        // new directory atomically, including when an earlier run left one behind.
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("pid-271-{label}-{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => break path,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot create test directory {}: {e}", path.display()),
            }
        };
        Self(root)
    }

    fn put(&self, name: &str, data: &Value) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, serde_json::to_vec(data).unwrap()).unwrap();
        path
    }

    fn install_first(&self, data: &Value) -> SymbolLibrary {
        let path = self.put("library.json", data);
        let impact = preview_valve_changes(&self.0, &path, false).unwrap();
        assert_eq!(impact.changed_paths.len(), 6);
        install(&self.0, &path, false, &impact.pins).unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn same_label_test_projects_have_independent_lifetimes() {
    let first = Project::new("overlap");
    let second = Project::new("overlap");
    assert_ne!(first.0, second.0);
    let marker = second.0.join("marker");
    fs::write(&marker, b"second").unwrap();
    drop(first);
    assert_eq!(fs::read(marker).unwrap(), b"second");
}

#[test]
fn all_six_views_reach_the_normal_project_loader() {
    let root = Project::new("loader");
    let manifest = fixture();
    let active = root.install_first(&manifest);
    verify(&root.0, &active).unwrap();
    let lib = resolve(&root.0).unwrap().unwrap();
    assert_eq!(lib.block_names().len(), 5);
    assert_eq!(lib.catalogue().unwrap().entries.len(), 728);
    assert_eq!(
        lib.catalogue().unwrap().revision,
        active.catalogue().unwrap().revision
    );
    for family in &valve::profile().valves {
        for view in &family.views {
            let path = root.0.join(&view.path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, source(view)).unwrap();
            let c = lib.catalogue().unwrap();
            c.verified_valve(&view.path, &family.kind, &root.0).unwrap();
            fs::write(&path, b"same filename, other revision").unwrap();
            assert!(c.verified_valve(&view.path, &family.kind, &root.0).is_err());
        }
    }
}

#[test]
fn mismatched_native_item_class_is_rejected_at_load() {
    let mut data = fixture();
    data["entries"][0]["kind"] = json!("Nozzle");
    assert!(
        SymbolLibrary::load(&data.to_string()).is_err(),
        "wrong native class unexpectedly loaded"
    );
}

#[test]
fn missing_index_is_rejected_at_load() {
    let mut data = fixture();
    data["entries"][4].as_object_mut().unwrap().remove("index");
    assert!(
        load(&data.to_string()).is_err(),
        "incomplete ball valve unexpectedly loaded"
    );
}

#[test]
fn conflicting_index_type_cannot_follow_the_title() {
    let mut data = fixture();
    data["entries"][3]["index"]["Type"] = json!("18");
    assert!(
        load(&data.to_string()).is_err(),
        "conflicting index unexpectedly loaded"
    );
}

#[test]
fn missing_parent_type_cannot_be_supplied_by_the_embedded_tree() {
    let mut data = fixture();
    data["types"]
        .as_array_mut()
        .unwrap()
        .retain(|v| v != "VALVE");
    assert!(
        load(&data.to_string()).is_err(),
        "missing parent unexpectedly loaded"
    );
}

#[test]
fn loss_of_usage_appears_in_same_name_revision_preview() {
    let root = Project::new("usage");
    let mut data = fixture();
    let old = root.install_first(&data);
    data["entries"][4]["usage"] = json!(0);
    let next = root.put("next.json", &data);
    let preview = preview_valve_changes(&root.0, &next, true).unwrap();
    assert_eq!(
        preview.changed_paths,
        [data["entries"][4]["path"].as_str().unwrap()]
    );
    verify(&root.0, &old).unwrap();
}

#[test]
fn removing_all_type_evidence_cannot_silently_replace_a_typed_project() {
    let root = Project::new("downgrade");
    let mut data = fixture();
    let active = root.install_first(&data);
    let saved = snapshot(&root);
    remove_evidence(&mut data);
    assert!(
        load(&data.to_string()).is_ok(),
        "old v1 must remain readable"
    );
    let next = root.put("downgrade.json", &data);
    assert!(
        preview(&root.0, &next, true).is_err(),
        "unreviewed downgrade unexpectedly accepted"
    );
    let expected = (
        pin(&root.0).unwrap(),
        Pin {
            standard: valve::profile().standard.clone(),
            revision: hash(fs::read(&next).unwrap()),
        },
    );
    assert!(install(&root.0, &next, false, &expected).is_err());
    assert!(saved == snapshot(&root));
    verify(&root.0, &active).unwrap();
}

fn remove_evidence(data: &mut Value) {
    data["types"]
        .as_array_mut()
        .unwrap()
        .retain(|s| s != "VALVE_GATE");
    for row in &mut data["entries"].as_array_mut().unwrap()[..6] {
        row.as_object_mut().unwrap().remove("valve");
        if row["type_code"] == "VALVE_GATE" {
            row["type_code"] = json!("VALVE");
        }
    }
}

#[test]
fn reloaded_project_preserves_author_suffix_and_explicit_clears() {
    use crate::pid::persist::PidAuthor;
    use crate::pid::propagate::{set_prop_manual, split_props};
    use document::entities::Line;
    use document::types::Vector3;
    use document::{Document, Dwg, Dxf, EntityType, Format};
    let root = Project::new("author");
    let mut data = fixture();
    let original = root.install_first(&data);
    let mut doc = Document::new();
    doc.version = document::DxfVersion::AC1032;
    let mut expected = Vec::new();
    for (i, family) in valve::profile().valves.iter().enumerate() {
        let h = doc
            .add_entity(EntityType::Line(Line::from_points(
                Vector3::new(0., i as f64, 0.),
                Vector3::new(2., i as f64, 0.),
            )))
            .unwrap();
        let tag = format!("EXAMPLE{:04}B", i + 1);
        let view = if family.kind == "VALVE_GLOBE" { 0 } else { 1 };
        let mut author = PidAuthor::new("FITTING", &tag);
        author.props = json!({"_symbol_path":family.views[view].path,"_valve_kind":family.kind,
             "_sppid_class":"PIDPipingComponent", "_variant_id":family.default_variant,
             "_source_reused":true, "ConnectionType":family.views[view].connection_type,
             "_nominal_diameter":"25 mm", "_valve_model_auto":family.description})
        .to_string();
        author.store(&mut doc, h);
        set_prop_manual(
            &mut doc,
            h,
            "_valve_model",
            if i == 0 { "" } else { "manual value" },
        )
        .unwrap();
        set_prop_manual(&mut doc, h, "公称直径", "40 mm").unwrap();
        expected.push((h, PidAuthor::load(&doc, h).unwrap()));
    }
    let dwg = Dwg.write(&doc).unwrap().0;
    let dxf = Dxf.write(&doc).unwrap().0;
    data["entries"][1]["view_sha256"] = json!(hash("same-name replacement"));
    let candidate = root.put("next.json", &data);
    let impact = preview_valve_changes(&root.0, &candidate, true).unwrap();
    assert_eq!(
        impact.changed_paths,
        [data["entries"][1]["path"].as_str().unwrap()]
    );
    install(&root.0, &candidate, true, &impact.pins).unwrap();
    assert!(verify(&root.0, &original).is_err());
    let loaded = resolve(&root.0).unwrap().unwrap();
    verify(&root.0, &loaded).unwrap();
    for fresh in [Dwg.read(&dwg).unwrap().0, Dxf.read(&dxf).unwrap().0] {
        for (h, author) in &expected {
            let actual = PidAuthor::load(&fresh, *h).unwrap();
            assert_eq!(&actual, author);
            assert!(actual.tag.ends_with('B'));
            let (props, marks) = split_props(&actual.props);
            assert!(marks.contains("_valve_model") && marks.contains("公称直径"));
            assert_eq!(props["公称直径"], "40 mm");
            assert_eq!(props["_nominal_diameter"], "25 mm");
            assert_eq!(props["_source_reused"], "true");
            let family = valve::by_kind(&props["_valve_kind"]).unwrap();
            assert_eq!(props["_variant_id"], family.default_variant);
            let (from_path, view) = valve::by_path(&props["_symbol_path"]).unwrap();
            assert_eq!(family.kind, from_path.kind);
            assert_eq!(props["ConnectionType"], view.connection_type.to_string());
            // split_props projects both true and "true" to the same display text.
            let raw: Value = serde_json::from_str(&actual.props).unwrap();
            assert_eq!(raw["_source_reused"], json!(true));
            assert_eq!(raw["ConnectionType"], json!(view.connection_type));
            assert_eq!(
                props["_valve_model"],
                if actual.tag == "EXAMPLE0001B" {
                    ""
                } else {
                    "manual value"
                }
            );
        }
    }
}

fn snapshot(root: &Project) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let project = root.0.join(PROJECT_FILE);
    files.insert(project.clone(), fs::read(project).unwrap());
    for item in fs::read_dir(root.0.join(".autopid-libraries")).unwrap() {
        let path = item.unwrap().path();
        files.insert(path.clone(), fs::read(path).unwrap());
    }
    files
}

#[test]
fn invalid_same_name_candidates_cannot_replace_an_installed_project() {
    let root = Project::new("rejected");
    let data = fixture();
    let active = root.install_first(&data);
    let saved = snapshot(&root);
    let old = pin(&root.0).unwrap();
    let mut bad = data.clone();
    for (n, key, value) in [
        (0, "/kind", json!(null)),
        (1, "/index/ItemType", json!("Nozzle")),
        (2, "/index/Class", json!("4")),
        (3, "/index/Subclass", json!("2")),
        (4, "/index/Type", json!("28")),
        (5, "/index/CatalogItem", data["entries"][4]["path"].clone()),
        (0, "/index/Type", json!(18)),
        (1, "/index", json!(null)),
        (2, "/type_code", json!("VALVE_BALL")),
        (3, "/valve/component_type", json!(23)),
        (4, "/valve", json!(null)),
        (5, "/valve/connection_type", json!(10001)),
        (0, "/source_ports", json!(2)),
        (1, "/ports/0/number", json!(2)),
        (4, "/port_sheet", json!(null)),
        (5, "/role", json!("annotation")),
    ] {
        let row = &mut bad["entries"][n];
        *row.pointer_mut(key).unwrap() = value;
        let path = root.put("library.json", &bad);
        let pins = (
            old.clone(),
            Pin {
                standard: valve::profile().standard.clone(),
                revision: hash(fs::read(&path).unwrap()),
            },
        );
        assert!(
            preview(&root.0, &path, true).is_err(),
            "preview accepted {n} {key}"
        );
        assert!(
            install(&root.0, &path, true, &pins).is_err(),
            "install accepted {n} {key}"
        );
        assert!(snapshot(&root) == saved, "wrote resources for {n} {key}");
        bad["entries"][n] = data["entries"][n].clone();
    }
    verify(&root.0, &active).unwrap();
}

#[test]
fn vendor_index_uses_the_same_separator_convention_as_the_generator() {
    let mut data = fixture();
    let row = &mut data["entries"][0];
    row["index"]["CatalogItem"] = json!(format!(
        "\\{}",
        row["path"].as_str().unwrap().replace('/', "\\")
    ));
    load(&data.to_string()).unwrap();
    for invalid in [
        "../other.sym",
        "other.sym",
        "Piping//Valves/2 Way Common/Gate Valve Type 1.sym",
    ] {
        data["entries"][0]["index"]["CatalogItem"] = json!(invalid);
        assert!(load(&data.to_string()).is_err());
    }
}

#[test]
fn only_the_saved_legacy_revision_can_be_restored() {
    let root = Project::new("previous");
    let typed = fixture();
    let mut legacy = typed.clone();
    remove_evidence(&mut legacy);
    let path = root.put("old.json", &legacy);
    let first = preview(&root.0, &path, false).unwrap();
    install(&root.0, &path, false, &first).unwrap();
    let next = root.put("new.json", &typed);
    let impact = preview_valve_changes(&root.0, &next, true).unwrap();
    assert_eq!(impact.changed_paths.len(), 6);
    let active = install(&root.0, &next, true, &impact.pins).unwrap();
    let prev = previous(&root.0).unwrap();
    let pins = preview(&root.0, &prev, true).unwrap();
    assert_eq!(pins.1, first.1);
    assert!(
        preview(&root.0, &path, true).is_err(),
        "loose copy used as rollback"
    );
    let bytes = fs::read(&prev).unwrap();
    legacy["entries"][1]["title"] = json!("changed");
    fs::write(&prev, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let saved = snapshot(&root);
    assert!(previous(&root.0).is_err());
    assert!(preview(&root.0, &prev, true).is_err());
    assert!(install(&root.0, &prev, true, &pins).is_err());
    assert!(saved == snapshot(&root));
    verify(&root.0, &active).unwrap();
    fs::write(&prev, bytes).unwrap();
    install(&root.0, &prev, true, &pins).unwrap();
    let restored = resolve(&root.0).unwrap().unwrap();
    verify(&root.0, &restored).unwrap();
    assert_eq!(pin(&root.0).unwrap(), Some(first.1));
    assert!(restored
        .catalogue()
        .unwrap()
        .entries
        .values()
        .all(|r| r.valve.is_none()));
}

#[test]
fn preview_is_bound_to_both_project_and_candidate_bytes() {
    let a = Project::new("a");
    let b = Project::new("b");
    let mut data = fixture();
    let current = a.install_first(&data);
    data["entries"][1]["sha256"] = json!(hash("another gate"));
    let other = b.install_first(&data);
    let path = a.put("library.json", &data);
    let impact = preview_valve_changes(&a.0, &path, true).unwrap();
    assert_eq!(
        impact.changed_paths,
        [data["entries"][1]["path"].as_str().unwrap()]
    );
    assert!(verify(&a.0, &other).is_err());
    assert!(verify(&b.0, &current).is_err());
    let saved_b = snapshot(&b);
    assert!(install(&b.0, &path, true, &impact.pins).is_err());
    assert!(saved_b == snapshot(&b));
    let saved_a = snapshot(&a);
    data["entries"][1]["sha256"] = json!(hash("another revision"));
    a.put("library.json", &data);
    assert!(install(&a.0, &path, true, &impact.pins).is_err());
    assert!(saved_a == snapshot(&a));
    verify(&a.0, &current).unwrap();
    verify(&b.0, &other).unwrap();
}

#[test]
fn only_crossing_zero_changes_the_usage_dependency() {
    let root = Project::new("zero");
    let mut data = fixture();
    root.install_first(&data);
    data["entries"][1]["usage"] = json!(10);
    let path = root.put("next.json", &data);
    assert!(preview_valve_changes(&root.0, &path, true)
        .unwrap()
        .changed_paths
        .is_empty());
    data["entries"][1]["usage"] = json!(0);
    root.put("next.json", &data);
    let impact = preview_valve_changes(&root.0, &path, true).unwrap();
    let new = install(&root.0, &path, true, &impact.pins).unwrap();
    let v = &valve::by_kind("VALVE_GATE").unwrap().views[1];
    let file = root.0.join(&v.path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, source(v)).unwrap();
    assert!(new
        .catalogue()
        .unwrap()
        .verified_valve(&v.path, "VALVE_GATE", &root.0)
        .is_err());
    let restored = preview_valve_changes(&root.0, &previous(&root.0).unwrap(), true).unwrap();
    assert_eq!(restored.changed_paths, [v.path.as_str()]);
}

#[test]
fn all_installed_views_preserve_the_field_owners_and_existing_scope() {
    let lib = SymbolLibrary::load(&fixture().to_string()).unwrap();
    let catalogue = lib.catalogue().unwrap();
    for family in &valve::profile().valves {
        for view in &family.views {
            let block = format!(
                "PID_REF_{}",
                hash(format!("{}\0{}", catalogue.standard, view.path))
            );
            let row = lib.reference(&block).unwrap();
            assert_eq!(row.kind, family.kind);
            assert_eq!(row.preview.ports.len(), family.ports);
            for p in &row.preview.ports {
                assert!(matches!(p.port_type, PortKind::Unknown));
                assert!(matches!(p.direction, PortDir::Unknown));
            }
            assert_eq!(row.mapping, family.kind != "VALVE_GATE");
            assert!(lib.symbol(&block).is_none());
            assert_eq!(
                catalogue.types.ancestors(&row.kind),
                [row.kind.as_str(), "VALVE", "FITTING", "EQUIPMENT"]
            );
            for field in valve::profile()
                .required
                .iter()
                .chain(&valve::profile().optional)
            {
                let (element, owner) = catalogue.types.effective_element(&row.kind, field).unwrap();
                assert_eq!(owner, "VALVE");
                if field == "ConnectionType" {
                    assert_eq!(element.options, ["10000", "10001", "10002", "10003"]);
                }
            }
            assert_eq!(
                catalogue
                    .types
                    .effective_element(&row.kind, "FITTING_DN")
                    .unwrap()
                    .1,
                "FITTING"
            );
        }
    }
}

#[test]
fn unresolved_points_and_unchecked_references_never_supply_type_evidence() {
    let root = Project::new("pending");
    let mut data = fixture();
    let v = &valve::by_kind("VALVE_GATE").unwrap().views[1];
    let file = root.0.join(&v.path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, source(v)).unwrap();
    data["entries"][1]["error"] = json!("pending");
    let pending = root.install_first(&data);
    let c = pending.catalogue().unwrap();
    assert!(c.verified_valve(&v.path, "VALVE_GATE", &root.0).is_err());
    remove_evidence(&mut data);
    let legacy = load(&data.to_string()).unwrap();
    assert!(legacy
        .catalogue()
        .unwrap()
        .verified_valve(&v.path, "VALVE_GATE", &root.0)
        .is_err());
    assert!(c
        .verified_valve("unrelated/6.sym", "VALVE_GATE", &root.0)
        .is_err());
}

/// Keep the synthetic project and matching source files alive for one check.
pub(crate) fn with_valve_project(check: impl FnOnce(&Catalogue, &Path)) {
    let project = Project::new("reviews");
    project.install_first(&fixture());
    let active = resolve(&project.0).unwrap().unwrap();
    verify(&project.0, &active).unwrap();
    for family in &valve::profile().valves {
        for view in &family.views {
            let path = project.0.join(&view.path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, source(view)).unwrap();
        }
    }
    check(active.catalogue().unwrap(), &project.0);
}

#[test]
fn removing_each_required_type_or_valve_field_rejects_the_candidate() {
    let data = fixture();
    for kind in ["VALVE", "VALVE_GATE", "VALVE_GLOBE", "VALVE_BALL"] {
        let mut broken = data.clone();
        broken["types"]
            .as_array_mut()
            .unwrap()
            .retain(|k| k != kind);
        assert!(
            SymbolLibrary::load(&broken.to_string()).is_err(),
            "missing {kind}"
        );
    }
    for (i, key) in [
        "component_class",
        "component_subclass",
        "component_type",
        "connection_type",
    ]
    .iter()
    .enumerate()
    {
        let mut broken = data.clone();
        broken["entries"][i + 1]["valve"]
            .as_object_mut()
            .unwrap()
            .remove(*key)
            .unwrap();
        assert!(
            SymbolLibrary::load(&broken.to_string()).is_err(),
            "missing {key}"
        );
    }
}

#[test]
fn valid_changes_retain_the_id_but_flag_the_affected_view() {
    let root = Project::new("changes");
    let mut data = fixture();
    let original = root.install_first(&data);
    let saved = snapshot(&root);
    data["entries"][5]["ports"][1]["at"] = json!([2, 0]);
    let candidate = root.put("new.json", &data);
    let impact = preview_valve_changes(&root.0, &candidate, true).unwrap();
    assert_eq!(
        impact.changed_paths,
        [data["entries"][5]["path"].as_str().unwrap()]
    );
    assert!(saved == snapshot(&root));
    let lib = install(&root.0, &candidate, true, &impact.pins).unwrap();
    let id = format!("PID_REF_{}", data["entries"][5]["id"].as_str().unwrap());
    assert_ne!(
        original.reference(&id).unwrap().revision,
        lib.reference(&id).unwrap().revision
    );
    assert!(install(&root.0, &candidate, true, &impact.pins).is_err());
    let revert = previous(&root.0).unwrap();
    let back = preview_valve_changes(&root.0, &revert, true).unwrap();
    assert_eq!(back.changed_paths, impact.changed_paths);
    install(&root.0, &revert, true, &back.pins).unwrap();
    verify(&root.0, &original).unwrap();
}

#[test]
fn replacing_the_active_bytes_after_preview_does_not_lose_the_original_pin() {
    let root = Project::new("damaged");
    let mut data = fixture();
    let current = root.install_first(&data);
    data["entries"][1]["sha256"] = json!(hash("proposed"));
    let candidate = root.put("new.json", &data);
    let impact = preview(&root.0, &candidate, true).unwrap();
    let path = installed(&root.0, &current.catalogue().unwrap().revision).unwrap();
    fs::write(&path, b"changed").unwrap();
    let saved = snapshot(&root);
    assert!(
        install(&root.0, &candidate, true, &impact).is_err(),
        "switched over changed project"
    );
    assert!(saved == snapshot(&root));
}

#[test]
fn previous_path_is_bound_to_the_saved_revision_even_for_valid_typed_bytes() {
    let root = Project::new("previous-typed");
    let mut data = fixture();
    root.install_first(&data);
    data["entries"][4]["view_sha256"] = json!(hash("second revision"));
    let file = root.put("new.json", &data);
    let pins = preview(&root.0, &file, true).unwrap();
    let active = install(&root.0, &file, true, &pins).unwrap();
    let previous_file = previous(&root.0).unwrap();
    let original = fs::read(&previous_file).unwrap();
    data["entries"][4]["view_sha256"] = json!(hash("third revision"));
    let replacement = serde_json::to_vec(&data).unwrap();
    let forged = (
        pin(&root.0).unwrap(),
        Pin {
            standard: valve::profile().standard.clone(),
            revision: hash(&replacement),
        },
    );
    fs::write(&previous_file, replacement).unwrap();
    let saved = snapshot(&root);
    assert!(
        preview(&root.0, &previous_file, true).is_err(),
        "substituted rollback was previewed"
    );
    assert!(install(&root.0, &previous_file, true, &forged).is_err());
    assert!(saved == snapshot(&root));
    verify(&root.0, &active).unwrap();
    fs::write(&previous_file, original).unwrap();
    // The intact saved version must remain usable for recovery.
    fs::write(
        installed(&root.0, &pins.1.revision).unwrap(),
        b"damaged current",
    )
    .unwrap();
    let back = preview(&root.0, &previous_file, true).unwrap();
    let restored = install(&root.0, &previous_file, true, &back).unwrap();
    verify(&root.0, &restored).unwrap();
    assert_eq!(pin(&root.0).unwrap(), pins.0);
}

#[test]
fn same_title_errors_identify_the_row_and_untrusted_field() {
    for (n, key) in [
        (1, "ItemType"),
        (2, "Class"),
        (3, "Subclass"),
        (4, "Type"),
        (5, "CatalogItem"),
    ] {
        let mut data = fixture();
        data["entries"][n]["index"][key] = json!("untrusted-value");
        let err = load(&data.to_string()).err().unwrap();
        assert!(
            err.contains(&format!("第 {} 项", n + 1)) && err.contains(&format!("index.{key}")),
            "{err}"
        );
        assert!(!err.contains("untrusted-value"));
    }
}
