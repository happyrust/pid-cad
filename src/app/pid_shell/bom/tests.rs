use super::*;
use crate::pid::{drc, project_index as model};
use std::fs;
use std::path::Path;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let mut id = [0; 8];
        getrandom::fill(&mut id).unwrap();
        let path =
            std::env::temp_dir().join(format!("autopid-e05-wave4-{:016x}", u64::from_le_bytes(id)));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn entries(&self) -> usize {
        fs::read_dir(&self.0).unwrap().count()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if let (Ok(p), Ok(root)) = (self.0.canonicalize(), std::env::temp_dir().canonicalize()) {
            if p.parent() == Some(root.as_path())
                && p.file_name()
                    .is_some_and(|s| s.to_string_lossy().starts_with("autopid-e05-wave4-"))
            {
                let _ = fs::remove_dir_all(p);
            }
        }
    }
}

fn obj(kind: model::ObjectKind, code: &str, tag: &str) -> model::SummaryObject {
    model::SummaryObject {
        kind,
        type_code: code.into(),
        type_label: code.into(),
        tag: tag.into(),
        own_tag: kind.has_own_tag(),
        tag_source: String::new(),
        tag_status: String::new(),
        symbol: None,
        symbol_known: true,
        props: BTreeMap::new(),
        overrides: vec![],
        owner: None,
        layer: "0".into(),
        at: [0.; 2],
        bbox: [0.; 4],
        handle: tag.into(),
    }
}
fn drawing(id: &str, objects: Vec<model::SummaryObject>) -> model::DrawingSummary {
    model::DrawingSummary {
        version: model::SUMMARY_VERSION,
        drawing_id: id.into(),
        file: Some(format!("{id}.dwg")),
        source: model::SummarySource::Open,
        fingerprint: None,
        pbs: None,
        length_unit: "mm".into(),
        objects,
        segments: vec![],
        signal_ends: vec![],
        connectors: vec![],
        ports: vec![],
    }
}
fn connector(kind: &str, peer: &str) -> model::SummaryConnector {
    model::SummaryConnector {
        kind: kind.into(),
        line: "L-1001".into(),
        at: [0.; 2],
        radius: 2.,
        peer_kind: model::PeerKind::Local,
        peer_drawing: Some(peer.into()),
        upstream: Some("P-101".into()),
        downstream: Some("V-102".into()),
        handle: kind.into(),
    }
}
fn registers(blocked: bool) -> Registers {
    let mut pump = obj(model::ObjectKind::Equipment, "PUMP", "P-101");
    pump.props.insert("名称".into(), "泵, \"备用\"".into());
    let mut valve = obj(model::ObjectKind::Valve, "VALVE", "PSV-204");
    valve.props.insert("流体介质".into(), "蒸汽".into());
    valve.props.insert("伴热".into(), "电伴热".into());
    valve.overrides.push("设计温度".into());
    let mut a = drawing("图A", vec![pump]);
    let mut b = drawing(
        "图B",
        vec![valve, obj(model::ObjectKind::Instrument, "TX", "TI-201")],
    );
    a.connectors.push(connector("pipe_out", "图B"));
    b.connectors.push(connector("pipe_in", "图A"));
    let ds = vec![a, b];
    let index = model::build_index(Path::new("."), &ds, &[]).unwrap();
    let bom = bom::build(
        &ds,
        &BomOptions {
            scope: BomScope::project(),
            source: BomSource::Live,
            generated_at: 1,
            symbol_labels: BTreeMap::new(),
        },
    )
    .unwrap();
    let report = register_report(blocked);
    let waivers = vec![(
        "图B".into(),
        vec![drc::Waiver::new("DR-X", "阀", "测试理由", "甲", 1).unwrap()],
    )];
    Registers::new("全项目", &ds, &waivers, Some(&index), &bom, &report).unwrap()
}

#[test]
fn wave4_e05_fifteen_volumes_match_preview_scope_and_canonical_csv() {
    let scratch = Scratch::new();
    let tables = registers(false);
    let written = export::write(&tables, &scratch.0, false, Selection::All).unwrap();
    assert_eq!(written.files, 15);
    assert_eq!(written.dir.parent(), Some(scratch.0.as_path()));
    assert_eq!(fs::read_dir(&written.dir).unwrap().count(), 15);
    let mut seen = std::collections::BTreeSet::new();
    for b in &tables.books {
        let name = b.filename();
        assert!(seen.insert(name.clone()));
        assert!(name.starts_with(b.item.code));
        assert_eq!(Path::new(&name).components().count(), 1);
        let bytes = fs::read(written.dir.join(name)).unwrap();
        assert_eq!(bytes, b.bytes());
        assert!(b.rows.iter().all(|row| row.len() == b.header.len()));
        if b.item.code != "00" {
            assert!(bytes.starts_with(&[0xef, 0xbb, 0xbf]));
        }
    }
    let index = fs::read_to_string(written.dir.join(tables.books[0].filename())).unwrap();
    for required in [
        "图A",
        "图B",
        "全项目",
        "空册：0 条",
        "S4-合规校审签核底稿.csv",
    ] {
        assert!(index.contains(required), "{required}");
    }
    assert!(tables.books[3].rows.is_empty());
    assert_eq!(tables.books[1].rows.len(), 1);
    assert_eq!(tables.books[2].rows.len(), 1);
    let equipment = String::from_utf8(tables.books[1].bytes()).unwrap();
    let valves = String::from_utf8(tables.books[2].bytes()).unwrap();
    assert!(
        equipment.contains("P-101") && equipment.contains("图A") && !equipment.contains("PSV-204")
    );
    assert!(valves.contains("PSV-204") && valves.contains("图B") && !valves.contains("P-101"));
    assert!(tables.books[8]
        .rows
        .iter()
        .any(|r| r.contains(&"图A".to_string())
            && r.contains(&"图B".to_string())
            && r.last().unwrap() == "已核对配对"));
    for (n, needle) in [
        (7, "电伴热"),
        (9, "测试理由"),
        (10, "P-101"),
        (11, "蒸汽"),
        (12, "PSV-204"),
        (13, "TI-201"),
        (14, "通过"),
    ] {
        assert!(
            String::from_utf8(tables.books[n].bytes())
                .unwrap()
                .contains(needle),
            "{n} lacks {needle}"
        );
    }
    assert_eq!(tables.books[6].header.len(), 6);
    assert_eq!(tables.books[10].header.len(), 9);
}

#[test]
fn wave4_e05_repeat_single_volume_and_interrupted_export_never_publish_partial() {
    let scratch = Scratch::new();
    let tables = registers(false);
    let out1 = export::write(&tables, &scratch.0, false, Selection::All).unwrap();
    let file = out1.dir.join(tables.books[10].filename());
    fs::write(&file, "保留的用户文件").unwrap();
    let out2 = export::write(&tables, &scratch.0, false, Selection::All).unwrap();
    assert_ne!(out1.dir, out2.dir);
    assert_eq!(fs::read_to_string(file).unwrap(), "保留的用户文件");
    let one = export::write(&tables, &scratch.0, false, Selection::One("03")).unwrap();
    assert_eq!(one.files, 1);
    assert_eq!(one.data_rows, 0);
    assert_eq!(fs::read_dir(one.dir).unwrap().count(), 1);
    let count = scratch.entries();
    let mut n = 0;
    let broken = export::write_with(
        &tables,
        &scratch.0,
        false,
        Selection::All,
        |_, file, bytes| {
            n += 1;
            if n == 4 {
                return Err(std::io::Error::other("模拟空间不足"));
            }
            std::io::Write::write_all(file, bytes)
        },
    );
    assert!(broken.err().unwrap().contains("未发布任何分册"));
    assert_eq!(scratch.entries(), count);
    for pick in [Selection::All, Selection::One("S1")] {
        assert!(export::write(&registers(true), &scratch.0, false, pick)
            .err()
            .unwrap()
            .contains("1 项"));
    }
    assert_eq!(scratch.entries(), count);
    let invalid = scratch.0.join("不存在");
    assert!(export::write(&tables, &invalid, false, Selection::All).is_err());
    assert!(!invalid.exists());
}

#[test]
fn wave4_e05_picker_cancel_and_fresh_peer_blocker_apply_to_both_actions() {
    let _lock = crate::headless_ui_lock();
    let scratch = Scratch::new();
    let mut app = OpenCADStudio::new_for_test();
    assert!(app.show_pid_screen(PidScreen::Editor));
    let a = app.active_tab;
    let _ = update(&mut app, Message::OutputRootPicked(Some(scratch.0.clone())));
    let _ = update(&mut app, Message::OutputRootPicked(None));
    assert_eq!(
        app.pid_shell.bom.output_root.as_deref(),
        Some(scratch.0.as_path())
    );
    let task = app.update(AppMessage::TabNew);
    app.drive_headless_task(task).unwrap();
    let b = app.active_tab;
    assert_ne!(a, b);
    for (i, name) in [(a, "图A"), (b, "图B")] {
        let path = scratch.0.join(format!("{name}.dwg"));
        app.tabs[i].scene.document.source_path = Some(path.display().to_string());
        crate::pid::master_data::store_in_drawing(
            &mut app.tabs[i].scene.document,
            &crate::pid::master_data::defaults("HG/T 20519"),
        );
    }
    app.active_tab = a;
    app.pid_shell.project_index.scope = Scope::OpenTabs;
    let initial = preview(&app).unwrap();
    assert!(initial.gate.is_none(), "{:?}", initial.gate);
    // A non-geometry edit on the inactive sheet after a clean preview must not use that preview to publish.
    let mut unlocked = crate::pid::master_data::defaults("HG/T 20519");
    unlocked.legend_standard = None;
    crate::pid::master_data::store_in_drawing(&mut app.tabs[b].scene.document, &unlocked);
    for msg in [Message::ExportSelectedVolume, Message::DeliverPackage] {
        let _ = update(&mut app, msg);
        let err = app.pid_shell.bom.package_error.as_deref().unwrap();
        assert!(err.contains("图B") && err.contains("1 项"), "{err}");
        assert!(app.pid_shell.bom.last_export_dir.is_none());
        assert!(app.pid_shell.bom.package_summary.is_none());
        assert_eq!(scratch.entries(), 0);
    }
    app.pid_shell.project_index.scope = Scope::Current;
    let _ = update(&mut app, Message::ExportSelectedVolume);
    assert!(
        app.pid_shell.bom.package_error.is_none(),
        "{:?}",
        app.pid_shell.bom.package_error
    );
    assert_eq!(
        fs::read_dir(app.pid_shell.bom.last_export_dir.as_ref().unwrap())
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn wave4_e05_allproject_cold_gate_reads_unopened_dwg_even_if_size_and_mtime_match() {
    let _lock = crate::headless_ui_lock();
    let project = Scratch::new();
    let output = Scratch::new();
    let mut app = OpenCADStudio::new_for_test();
    assert!(app.show_pid_screen(PidScreen::Editor));
    let i = app.active_tab;
    let a = project.0.join("A.dwg");
    let b = project.0.join("B.dwg");
    let mut master = crate::pid::master_data::defaults("HG/T 20519");
    master.revision = 1;
    let marker = project.0.join(crate::pid::master_data::PROJECT_FILE);
    let manifest = serde_json::json!({"version":1,"master_data":master.to_json(),"drawings":[
        {"file":"A.dwg","drawing_id":"A-FLOW"},{"file":"B.dwg","drawing_id":"B-CLOSED"}
    ]})
    .to_string();
    fs::write(&marker, &manifest).unwrap();
    let drawing = crate::io::save_to_bytes(
        &app.tabs[i].scene.document,
        "dwg",
        document::DxfVersion::AC1032,
    )
    .unwrap();
    fs::write(&a, &drawing).unwrap();
    fs::write(&b, &drawing).unwrap();
    app.tabs[i].current_path = Some(a.clone());
    app.tabs[i].scene.document.source_path = Some(a.display().to_string());
    app.pid_shell.project_index.scope = Scope::AllProject;
    let _ = update(&mut app, Message::OutputRootPicked(Some(output.0.clone())));
    let forecast = preview(&app).unwrap();
    assert_eq!(forecast.drawings, 2);
    assert!(forecast.gate.is_none(), "{:?}", forecast.gate);
    let _ = update(&mut app, Message::DeliverPackage);
    assert!(
        app.pid_shell.bom.package_error.is_none(),
        "{:?}",
        app.pid_shell.bom.package_error
    );
    let first = app.pid_shell.bom.last_export_dir.clone().unwrap();
    let index = fs::read_to_string(first.join("00-总图清册摘要.txt")).unwrap();
    assert!(index.contains("A-FLOW") && index.contains("B-CLOSED"));
    assert_eq!(fs::read_dir(&first).unwrap().count(), 15);

    // Simulate a failed external save of B. Its path, byte length and mtime
    // stay the same as the previous preview; a release must decode B again.
    let timestamp = fs::metadata(&b).unwrap().modified().unwrap();
    let broken = vec![0u8; drawing.len()];
    fs::write(&b, &broken).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&b)
        .unwrap()
        .set_modified(timestamp)
        .unwrap();
    assert_eq!(fs::metadata(&b).unwrap().modified().unwrap(), timestamp);
    for action in [Message::DeliverPackage, Message::ExportSelectedVolume] {
        let _ = update(&mut app, action);
        let err = app.pid_shell.bom.package_error.as_deref().unwrap();
        assert!(err.contains("B-CLOSED") || err.contains("B.dwg"), "{err}");
        assert!(app.pid_shell.bom.package_summary.is_none());
        assert_eq!(app.pid_shell.bom.last_export_dir.as_ref(), Some(&first));
        assert_eq!(output.entries(), 1);
    }
    assert_eq!(fs::read(&a).unwrap(), drawing);
    assert_eq!(fs::read(&b).unwrap(), broken);
    assert_eq!(fs::read_to_string(&marker).unwrap(), manifest);

    // A missing declared member must also block both writers, even after a good
    // persisted package. Do not publish an incomplete project to an empty destination.
    fs::write(&b, &drawing).unwrap();
    let mut expanded: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    expanded["drawings"].as_array_mut().unwrap().push(serde_json::json!({
        "file":"MISSING-FIXTURE.dwg","drawing_id":"ABSENT-FIXTURE"
    }));
    fs::write(&marker, expanded.to_string()).unwrap();
    let denied = Scratch::new();
    let _ = update(&mut app, Message::OutputRootPicked(Some(denied.0.clone())));
    for action in [Message::DeliverPackage, Message::ExportSelectedVolume] {
        let _ = update(&mut app, action);
        let why = app.pid_shell.bom.package_error.as_deref().unwrap();
        assert!(why.contains("MISSING-FIXTURE.dwg") || why.contains("ABSENT-FIXTURE"), "{why}");
        assert!(app.pid_shell.bom.package_summary.is_none());
        assert_eq!(denied.entries(), 0);
        assert_eq!(app.pid_shell.bom.last_export_dir.as_ref(), Some(&first));
        assert_eq!(fs::read_dir(&first).unwrap().count(), 15);
    }
}

#[test]
fn wave41_e05_coverage_accepts_topology_and_typed_custom_data_not_blank_author_records() {
    let mut d = drawing("SPARSE", vec![obj(model::ObjectKind::Other, "", "")]);
    assert!(!has_engineering_data(&d));
    d.objects.clear();
    d.connectors.push(connector("pipe_out", "PEER"));
    assert!(
        has_engineering_data(&d),
        "a verified endpoint is not an empty sheet"
    );
    d.connectors.clear();
    d.segments.push(model::SummarySegment {
        line: "L-1001".into(),
        run: None,
        a: [0., 0.],
        b: [1., 0.],
        length: 1.,
        joint_a: None,
        joint_b: None,
        handle: "AB".into(),
    });
    assert!(
        has_engineering_data(&d),
        "a pipe-only sheet has engineering data"
    );
    d.segments.clear();
    d.objects
        .push(obj(model::ObjectKind::Other, "CUSTOM_TYPE", "C-1001"));
    assert!(
        has_engineering_data(&d),
        "tagged custom types appear in the combined BOM"
    );
}

// Model entities are identical except for their author metadata. Use an actual DWG
// for the closed member; a test that only injects summary rows misses the original bug.
fn coverage_document(equipment_tag: Option<&str>) -> document::Document {
    use crate::pid::persist::PidAuthor;
    use document::{entities::Circle, Document, EntityType};
    let mut doc = Document::new();
    let mut circle = Circle::new();
    circle.radius = 4.0;
    let h = doc.add_entity(EntityType::Circle(circle)).unwrap();
    if let Some(tag) = equipment_tag {
        PidAuthor {
            type_code: "EQUIPMENT".into(),
            tag: tag.into(),
            tag_source: "manual".into(),
            tag_status: "ok".into(),
            props: r#"{"名称":"测试设备"}"#.into(),
            ..Default::default()
        }
        .store(&mut doc, h);
    }
    doc
}

#[test]
fn wave41_e05_mixed_project_geometry_only_closed_member_blocks_preview_and_both_writes() {
    let _lock = crate::headless_ui_lock();
    let project = Scratch::new();
    let positive = Scratch::new();
    let denied = Scratch::new();
    let (a, b, c) = (
        project.0.join("A.dwg"),
        project.0.join("B.dwg"),
        project.0.join("C.dwg"),
    );
    let bytes = |doc: &document::Document| {
        crate::io::save_to_bytes(doc, "dwg", document::DxfVersion::AC1032).unwrap()
    };
    // All standard checks stay enabled; the previous false green required an initialized standard.
    let marker = project.0.join(crate::pid::master_data::PROJECT_FILE);
    let mut master = crate::pid::master_data::defaults("HG/T 20519");
    master.revision = 1;
    let manifest = serde_json::json!({
        "version":1, "master_data":master.to_json(),
        "drawings":[{"file":"A.dwg","drawing_id":"A-TYPED"},
                    {"file":"B.dwg","drawing_id":"B-PEER"},
                    {"file":"C.dwg","drawing_id":"C-EMPTY"}]
    })
    .to_string();
    fs::write(&marker, &manifest).unwrap();
    let typed_a = coverage_document(Some("E-1001"));
    let a_bytes = bytes(&typed_a);
    fs::write(&a, &a_bytes).unwrap();
    fs::write(&b, bytes(&coverage_document(Some("E-1002")))).unwrap();
    let blank = bytes(&document::Document::new());
    fs::write(&c, &blank).unwrap();

    let mut app = OpenCADStudio::new_for_test();
    assert!(app.show_pid_screen(PidScreen::Editor));
    let i = app.active_tab;
    app.pid_shell.tag_rules.disabled_rules.clear();
    app.tabs[i].scene.document = typed_a;
    app.tabs[i].scene.document.source_path = Some(a.display().to_string());
    app.tabs[i].current_path = Some(a.clone());
    app.tabs[i].scene.bump_geometry();
    app.pid_shell.project_index.scope = Scope::AllProject;
    let _ = update(
        &mut app,
        Message::OutputRootPicked(Some(positive.0.clone())),
    );
    let initial = preview(&app).unwrap();
    assert!(initial.gate.is_none(), "{:?}", initial.gate);
    assert_eq!(
        (
            initial.drawings,
            initial.books[1].rows.len(),
            initial.books[2].rows.len()
        ),
        (3, 2, 0)
    );
    let _ = update(&mut app, Message::SelectCatalog("02"));
    let _ = update(&mut app, Message::ExportSelectedVolume);
    let first = app
        .pid_shell
        .bom
        .last_export_dir
        .clone()
        .expect("legitimate empty valve volume");
    let single_file = first.join(initial.books[2].filename());
    let prior_output = fs::read(&single_file).unwrap();
    assert_eq!(prior_output, initial.books[2].bytes());
    assert_eq!(fs::read_dir(&first).unwrap().count(), 1);

    // Do not refresh the green preview before dispatching the first write action.
    // The fresh on-disk peer lost all engineering data but retained its geometry.
    let flattened = bytes(&coverage_document(None));
    fs::write(&b, &flattened).unwrap();
    let _ = update(&mut app, Message::OutputRootPicked(Some(denied.0.clone())));
    let named_only_bad_sheet = |why: &str| {
        assert!(
            why.contains("1 张图纸") && why.contains("B-PEER") && why.contains("识别核对"),
            "{why}"
        );
        assert!(
            !why.contains("A-TYPED") && !why.contains("C-EMPTY"),
            "{why}"
        );
    };
    for action in [Message::DeliverPackage, Message::ExportSelectedVolume] {
        let _ = update(&mut app, action);
        named_only_bad_sheet(app.pid_shell.bom.package_error.as_deref().unwrap());
        assert!(app.pid_shell.bom.package_summary.is_none());
        assert_eq!(app.pid_shell.bom.last_export_dir.as_ref(), Some(&first));
        assert_eq!(denied.entries(), 0, "no publish or staging directory");
    }
    let snap = project_index::snapshot(&app).unwrap();
    assert!(
        snap.populated_drawings.contains("A-TYPED") && snap.populated_drawings.contains("B-PEER")
    );
    assert!(!snap.populated_drawings.contains("C-EMPTY"));
    let engineering = snap.report(&app, Trigger::BeforePublish);
    assert!(
        !engineering.blocked && engineering.summary.errors == 0,
        "the engineering report alone is green"
    );
    named_only_bad_sheet(&preview(&app).expect_err("whole-project preview cannot be green"));
    assert_eq!(fs::read(&a).unwrap(), a_bytes);
    assert_eq!(fs::read(&b).unwrap(), flattened);
    assert_eq!(fs::read(&c).unwrap(), blank);
    assert_eq!(fs::read_to_string(&marker).unwrap(), manifest);
    assert_eq!(fs::read(single_file).unwrap(), prior_output);
}

#[test]
fn issue227_scope_master_and_rule_switch_agree_on_disk() {
    use crate::pid::master_data;
    let _lock = crate::headless_ui_lock();
    let project = Scratch::new();
    let mut app = OpenCADStudio::new_for_test();
    assert!(app.show_pid_screen(PidScreen::Editor));
    let i = app.active_tab;
    let path = project.0.join("A.dwg");
    let doc = coverage_document(Some("E-1001"));
    let bytes = crate::io::save_to_bytes(&doc, "dwg", document::DxfVersion::AC1032).unwrap();
    fs::write(&path, &bytes).unwrap();
    app.tabs[i].scene.document = doc;
    app.tabs[i].scene.document.source_path = Some(path.display().to_string());
    app.tabs[i].current_path = Some(path.clone());
    app.tabs[i].scene.bump_geometry();
    let mut mismatches = Vec::new();
    for (case, master) in [
        ("损坏", serde_json::json!({"version": 9999})),
        ("未配置", serde_json::Value::Null),
        ("正常", master_data::defaults("HG/T 20519").to_json()),
    ] {
        let marker = serde_json::json!({
            "version": 1, "master_data": master,
            "drawings": [{"file":"A.dwg","drawing_id":"A-200"}]
        });
        fs::write(
            project.0.join(master_data::PROJECT_FILE),
            marker.to_string(),
        )
        .unwrap();
        for scope in [Scope::Current, Scope::OpenTabs, Scope::AllProject] {
            app.pid_shell.project_index.scope = scope;
            for enabled in [true, false] {
                let output = Scratch::new();
                app.pid_shell.tag_rules.disabled_rules.clear();
                if !enabled {
                    app.pid_shell
                        .tag_rules
                        .disabled_rules
                        .insert("DR-009".into());
                }
                let _ = update(&mut app, Message::OutputRootPicked(Some(output.0.clone())));
                let _ = update(&mut app, Message::SelectCatalog("S4"));
                let label = format!("{case}/{scope:?}/DR-009={enabled}");
                let block = case == "损坏" || (case == "未配置" && enabled);
                let checked = super::super::validation::fresh_report(&app, Trigger::OnDemand);
                let forecast = preview(&app);
                let expected_skips =
                    usize::from(case != "正常") * 5 + usize::from(scope == Scope::Current) * 3;
                let s4 = forecast
                    .as_ref()
                    .ok()
                    .map(|tables| tables.books[14].bytes());
                let proof = s4
                    .as_deref()
                    .map(String::from_utf8_lossy)
                    .unwrap_or_default();
                let status = if block {
                    "拦截"
                } else if case == "未配置" {
                    "带说明放行"
                } else {
                    "通过"
                };
                let mut ok = checked.as_ref().is_some_and(|r| {
                    r.blocked == block
                        && r.summary.rules_skipped == expected_skips
                        && r.summary.errors == usize::from(enabled && case != "正常")
                }) && forecast.as_ref().is_ok_and(|r| r.gate.is_some() == block)
                    && proof.contains(status)
                    && (case == "正常"
                        || (proof.contains("A-200")
                            && proof.contains(case)
                            && proof.contains("5 条")))
                    && (scope != Scope::Current
                        || (proof.contains("不适用") && proof.contains("3 条")));
                let mut observed = Vec::new();
                for (action, files) in [
                    (Message::ExportSelectedVolume, 1),
                    (Message::DeliverPackage, 15),
                ] {
                    let previous = output.entries();
                    let _ = update(&mut app, action);
                    let st = &app.pid_shell.bom;
                    let written = if output.entries() == previous {
                        0
                    } else {
                        let dir = st.last_export_dir.as_ref().unwrap();
                        let csv = fs::read(dir.join("S4-合规校审签核底稿.csv")).unwrap();
                        ok &= Some(&csv) == s4.as_ref();
                        fs::read_dir(dir).unwrap().count()
                    };
                    observed.push(written);
                    ok &= if block {
                        written == 0
                            && st.package_summary.is_none()
                            && st
                                .package_error
                                .as_ref()
                                .is_some_and(|e| e.contains("A-200"))
                    } else {
                        written == files
                            && st.package_error.is_none()
                            && st.package_summary.as_ref().is_some_and(|s| {
                                !s.contains("全项放行")
                                    && (case != "未配置" || s.contains("未配置"))
                                    && (scope != Scope::Current || s.contains("不适用"))
                            })
                    };
                }
                eprintln!(
                    "{label} E04={:?} preview={:?} files={observed:?} match={ok}",
                    checked.as_ref().map(|r| (
                        r.summary.errors,
                        r.summary.rules_skipped,
                        r.blocked
                    )),
                    forecast.as_ref().map(|r| r.gate.is_some())
                );
                if !ok {
                    mismatches.push(format!("{label} files={observed:?} S4={proof}"));
                }
            }
        }
    }
    assert_eq!(fs::read(path).unwrap(), bytes);
    assert!(mismatches.is_empty(), "{mismatches:#?}");
}

#[test]
fn issue227_corrupt_peer_blocks_without_a_legend_error_and_recovers() {
    use crate::pid::{graph_data, master_data};
    let _lock = crate::headless_ui_lock();
    let output = Scratch::new();
    let mut app = OpenCADStudio::new_for_test();
    assert!(app.show_pid_screen(PidScreen::Editor));
    let a = app.active_tab;
    let task = app.update(AppMessage::TabNew);
    app.drive_headless_task(task).unwrap();
    let b = app.active_tab;
    let master = master_data::defaults("HG/T 20519");
    for (i, name) in [(a, "A"), (b, "B")] {
        let tab = &mut app.tabs[i];
        tab.scene.document = coverage_document(Some(&format!("E-100{i}")));
        tab.scene.document.source_path =
            Some(output.0.join(format!("{name}.dwg")).display().to_string());
        master_data::store_in_drawing(&mut tab.scene.document, &master);
        tab.scene.bump_geometry();
    }
    app.active_tab = a;
    app.pid_shell.tag_rules.disabled_rules = ["DR-009".to_owned()].into();
    app.pid_shell.project_index.scope = Scope::OpenTabs;
    let _ = update(&mut app, Message::OutputRootPicked(Some(output.0.clone())));
    assert!(preview(&app).unwrap().gate.is_none());
    graph_data::store(
        &mut app.tabs[b].scene.document,
        master_data::PID_AUTHOR_MASTERDATA,
        &[serde_json::json!({"broken":true})],
    );
    for action in [Message::DeliverPackage, Message::ExportSelectedVolume] {
        let _ = update(&mut app, action);
        let reason = app.pid_shell.bom.package_error.as_deref().unwrap();
        assert!(
            reason.contains("B · 主数据损坏") && !reason.contains("A · 主数据损坏"),
            "{reason}"
        );
        assert!(!reason.contains("0 项未整改"));
        assert!(app.pid_shell.bom.package_summary.is_none());
        assert_eq!(output.entries(), 0);
    }
    let report = super::super::validation::display_report(&app).unwrap();
    assert!(report.blocked && report.missing_required_checks());
    assert!(project_index::snapshot(&app)
        .unwrap()
        .check_batch_masters()
        .is_err());
    assert_eq!(report.summary.errors, 0);
    assert!(preview(&app).unwrap().gate.is_some());
    master_data::store_in_drawing(&mut app.tabs[b].scene.document, &master);
    assert!(preview(&app).unwrap().gate.is_none());
    let _ = update(&mut app, Message::DeliverPackage);
    assert_eq!(output.entries(), 1);
}

#[test]
fn issue228_serious_waiver_is_audit_only_after_reopening() {
    let _lock = crate::headless_ui_lock();
    let scratch = Scratch::new();
    let mut app = OpenCADStudio::new_for_test();
    assert!(app.show_pid_screen(PidScreen::Editor));
    let i = app.active_tab;
    app.pid_shell.tag_rules.disabled_rules.clear();
    let path = scratch.0.join("LEGACY.dwg");
    let mut doc = coverage_document(Some("E-1001"));
    doc.source_path = Some(path.display().to_string());
    app.tabs[i].scene.document = doc;
    app.tabs[i].current_path = Some(path.clone());
    app.tabs[i].scene.bump_geometry();
    let first = super::super::validation::fresh_report(&app, Trigger::OnDemand).unwrap();
    let error = first
        .results
        .iter()
        .find(|r| r.rule_id == "DR-009")
        .unwrap();
    let start = || super::super::validation::Message::BeginWaive {
        rule_id: error.rule_id.clone(),
        object_key: error.object_key.clone(),
    };
    let _ = super::super::validation::update(&mut app, start());
    assert!(app.pid_shell.validation.waiving.is_none());
    let cmd = format!("PIDCHECK WAIVE DR-009 \"{}\" 历史例外", error.object_key);
    let task = app.run_command_line("PIDCHECK");
    app.drive_headless_task(task).unwrap();
    let task = app.run_command_line(&cmd);
    app.drive_headless_task(task).unwrap();
    assert_eq!(
        app.command_line.last_error_code.as_deref(),
        Some("WAIVER_ERROR_FORBIDDEN")
    );
    let accepted = !drc::waivers(&app.tabs[i].scene.document).is_empty();
    let old = drc::Waiver::new("DR-009", &error.object_key, "历史例外", "复核人", 1234).unwrap();
    drc::set_waivers(&mut app.tabs[i].scene.document, std::slice::from_ref(&old));
    let data = crate::io::save_to_bytes(
        &app.tabs[i].scene.document,
        "dwg",
        document::DxfVersion::AC1032,
    )
    .unwrap();
    fs::write(&path, &data).unwrap();
    let mut reopened = crate::io::load_file(&path).unwrap();
    assert_eq!(
        drc::waivers(&reopened).as_slice(),
        std::slice::from_ref(&old)
    );
    reopened.source_path = Some(path.display().to_string());
    app.tabs[i].scene.document = reopened;
    app.tabs[i].scene.bump_geometry();
    let output = Scratch::new();
    let _ = update(&mut app, Message::OutputRootPicked(Some(output.0.clone())));
    app.pid_shell.project_index.scope = Scope::Current;
    let report = super::super::validation::fresh_report(&app, Trigger::OnDemand).unwrap();
    let tables = preview(&app).unwrap();
    let audit = String::from_utf8(tables.books[9].bytes()).unwrap();
    let s4 = String::from_utf8(tables.books[14].bytes()).unwrap();
    for msg in [Message::ExportSelectedVolume, Message::DeliverPackage] {
        let _ = update(&mut app, msg);
    }
    eprintln!(
        "legacy accepted={accepted} errors={} blocked={} disk={}",
        report.summary.errors,
        report.blocked,
        output.entries()
    );
    assert!(!accepted);
    assert!(report.blocked && tables.gate.is_some());
    assert_eq!(output.entries(), 0);
    assert_eq!(report.summary.waived, 0);
    assert!(report
        .results
        .iter()
        .any(|r| r.rule_id == "DR-009" && !r.waived && r.waiver.as_ref() == Some(&old)));
    assert!(audit.contains("历史例外") && audit.contains("复核人") && audit.contains("未生效"));
    assert!(s4.contains("拦截") && s4.contains("未生效"));
    assert_eq!(fs::read(&path).unwrap(), data);
}

fn register_report(blocked: bool) -> drc::CheckReport {
    drc::CheckReport {
        version: drc::REPORT_VERSION,
        rule_set_version: "v1".into(),
        rule_set_digest: String::new(),
        checked_at: 0,
        trigger: Trigger::BeforePublish,
        scope: drc::Scope {
            kind: drc::ScopeKind::Project,
            drawing_id: None,
            pbs: None,
            cross_drawing: true,
        },
        elapsed_ms: 0,
        summary: drc::Summary {
            errors: usize::from(blocked),
            ..Default::default()
        },
        blocked,
        results: vec![],
        notices: vec![],
        stale_waivers: vec![],
    }
}

#[test]
fn issue229_measurement_notes_survive_single_and_package() {
    use std::io::Write;
    for (unit, expected, assumed, omit) in [
        ("unitless", "1.50", true, true),
        ("mm", "1.50", false, false),
        ("cm", "15.00", false, false),
        ("m", "1500.00", false, true),
    ] {
        let mut sheet = drawing(
            "P-200",
            vec![obj(model::ObjectKind::PipeLine, "PIPE_LINE", "L-1001")],
        );
        if omit {
            let mut item = obj(model::ObjectKind::Equipment, "EQUIPMENT", "");
            item.at = [17.0, 23.0];
            sheet.objects.push(item);
        }
        sheet.length_unit = unit.into();
        sheet.segments.push(model::SummarySegment {
            line: "L-1001".into(),
            run: None,
            a: [0.0, 0.0],
            b: [1500.0, 0.0],
            length: 1500.0,
            joint_a: None,
            joint_b: None,
            handle: "10".into(),
        });
        let sheets = [sheet];
        let b = bom::build(
            &sheets,
            &BomOptions {
                scope: BomScope::project(),
                source: BomSource::Live,
                generated_at: 1,
                symbol_labels: BTreeMap::new(),
            },
        )
        .unwrap();
        assert_eq!(b.length_unit_assumed, assumed);
        assert_eq!(b.skipped.len(), usize::from(omit));
        // Exercise register construction independently of mandatory-tag checks.
        let report = register_report(false);
        let tables = Registers::new("全项目", &sheets, &[], None, &b, &report).unwrap();
        let output = Scratch::new();
        let one = export::write(&tables, &output.0, false, Selection::One("10")).unwrap();
        let all = export::write(&tables, &output.0, false, Selection::All).unwrap();
        let csv = fs::read(one.dir.join(tables.books[10].filename())).unwrap();
        assert_eq!(csv, bom::csv_bytes(&bom::rows(&b, None).unwrap()));
        assert_eq!(
            csv,
            fs::read(all.dir.join(tables.books[10].filename())).unwrap()
        );
        assert_eq!(
            fs::read(all.dir.join(tables.books[6].filename())).unwrap(),
            bom::csv_bytes(&bom::pipe_summary_rows(&b))
        );
        assert!(String::from_utf8_lossy(&csv).contains(expected));
        let summary = fs::read_to_string(all.dir.join(tables.books[0].filename())).unwrap();
        assert_eq!((one.files, all.files), (2, 15));
        let notes = fs::read_to_string(one.dir.join("计量说明.txt")).unwrap();
        for output in [&one, &all] {
            let paths = fs::read_dir(&output.dir)
                .unwrap()
                .map(|e| e.unwrap().path())
                .collect::<Vec<_>>();
            assert_eq!(paths.len(), output.files);
            assert_eq!(
                output.bytes,
                paths
                    .iter()
                    .map(|p| fs::read(p).unwrap().len())
                    .sum::<usize>()
            );
        }
        let preview = tables.measurement.join("\n");
        for text in [&notes, &summary, &preview] {
            assert!(
                text.contains("P-200") && text.contains("图面长度") && text.contains("实际管长"),
                "{text}"
            );
            assert_eq!(text.contains("按毫米算"), assumed);
            assert_eq!(text.contains("未计入"), omit);
            assert_eq!(text.contains("位号为空"), omit);
            if omit {
                assert!(text.contains("17.00, 23.00"));
            }
        }
        eprintln!(
            "P-200 unit={unit} metres={expected} assumed={assumed} skipped={} files={}/{}",
            b.skipped.len(),
            one.files,
            all.files
        );
        let dir = export::write(&tables, &output.0, false, Selection::One("00")).unwrap();
        assert_eq!(dir.files, 1);
        assert_eq!(
            fs::read_to_string(dir.dir.join(tables.books[0].filename())).unwrap(),
            summary
        );
        for short in [false, true] {
            let prior = output.entries();
            let err = export::write_with(
                &tables,
                &output.0,
                false,
                Selection::One("06"),
                |p, f, bytes| {
                    if p.ends_with("计量说明.txt") {
                        if short {
                            return f.write_all(&bytes[..1]);
                        }
                        return Err(std::io::Error::other("模拟说明写入失败"));
                    }
                    f.write_all(bytes)
                },
            )
            .err()
            .unwrap();
            assert!(
                err.contains("计量说明.txt") && err.contains("未发布任何分册"),
                "{err}"
            );
            assert_eq!(output.entries(), prior);
            assert_eq!(
                fs::read(one.dir.join(tables.books[10].filename())).unwrap(),
                csv
            );
        }
    }
    assert!(registers(false).measurement.is_empty());
}

#[test]
fn issue_292_register_identity_and_csv_across_drawings() {
    use model::ObjectKind::*;
    let mut a = drawing(
        "A",
        vec![
            obj(Equipment, "EQUIPMENT", "E-01"),
            obj(Valve, "VALVE", "V-02"),
        ],
    );
    let mut b = drawing("B", vec![obj(Instrument, "INSTRUMENT", "I-04")]);
    a.objects[0].handle = "A1".into();
    a.objects[1].handle = "A2".into();
    b.objects[0].handle = "A1".into();
    for (sheet, handle) in [(&mut a, "A3"), (&mut b, "B3")] {
        sheet.segments.push(model::SummarySegment {
            line: "L-03".into(),
            run: None,
            a: [0., 0.],
            b: [1000., 0.],
            length: 1000.,
            joint_a: None,
            joint_b: None,
            handle: handle.into(),
        });
    }
    let sheets = [a, b];
    let data = bom::build(
        &sheets,
        &BomOptions {
            scope: BomScope::project(),
            source: BomSource::Live,
            generated_at: 1,
            symbol_labels: BTreeMap::new(),
        },
    )
    .unwrap();
    let tables =
        Registers::new("全项目", &sheets, &[], None, &data, &register_report(false)).unwrap();
    let out = Scratch::new();
    let dir = export::write(&tables, &out.0, false, Selection::All)
        .unwrap()
        .dir;
    for (n, tag, index, handle) in [
        (1, "E-01", 0, 0xA1),
        (2, "V-02", 0, 0xA2),
        (3, "L-03", 0, 0xA3),
        (3, "L-03", 1, 0xB3),
        (4, "I-04", 1, 0xA1),
    ] {
        let book = &tables.books[n];
        assert_eq!(book.rows.len(), 1);
        let link = &book.links[0];
        assert_eq!(link.tag, tag);
        assert_eq!(link.handle(&sheets[index]).unwrap().value(), handle);
        if n != 3 {
            assert!(link.handle(&sheets[1 - index]).is_none());
        }
        let csv = fs::read_to_string(dir.join(book.filename())).unwrap();
        assert!(csv.contains(tag) && csv.lines().count() == 2, "{csv}");
    }
    assert_eq!(tables.books[3].links[0].drawings, ["A", "B"]);
}

#[test]
fn issue_292_register_click_rejects_same_handle_in_other_project() {
    let _lock = crate::headless_ui_lock();
    let (a, b) = (Scratch::new(), Scratch::new());
    let mut app = OpenCADStudio::new_for_test();
    assert!(app.show_pid_screen(PidScreen::Editor));
    let i = app.active_tab;
    let set = |app: &mut OpenCADStudio, dir: &Scratch| {
        let t = &mut app.tabs[i];
        t.current_path = Some(dir.0.join("same.dwg"));
        t.scene.document = coverage_document(Some("E-101"));
        t.scene.bump_geometry();
    };
    set(&mut app, &a);
    assert!(app.show_pid_screen(PidScreen::Deliverables));
    let _ = update(&mut app, Message::SelectCatalog("01"));
    let request = |app: &OpenCADStudio| {
        let tables = preview(app).unwrap();
        let row = &tables.books[1].links[0];
        Message::Locate(locate::Request::new(
            Arc::downgrade(&tables),
            "01",
            0,
            &row.drawings[0],
        ))
    };
    let stale = request(&app);
    set(&mut app, &b);
    let _ = update(&mut app, stale);
    assert!(app.pid_shell.bom.locate_error.is_some());
    assert!(app.tabs[i].scene.selected_handles_in_order().is_empty());
    let click = request(&app);
    let _ = update(&mut app, click);
    assert_eq!(app.pid_shell.bom.locate_error, None);
    assert_eq!(app.pid_shell.current(), Some(PidScreen::Editor));
    assert_eq!(app.tabs[i].scene.selected_handles_in_order().len(), 1);
}

#[cfg(not(target_arch = "wasm32"))]
#[path = "workflow292.rs"]
mod workflow292;
