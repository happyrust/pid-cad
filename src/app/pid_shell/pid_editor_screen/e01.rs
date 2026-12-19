use super::*;

fn template(app: &mut OpenCADStudio, number: &str) {
    let send = |app: &mut OpenCADStudio, msg| {
        let task = app.update(AppMessage::PidShell(Message::Editor(msg)));
        app.drive_headless_task(task).unwrap();
    };
    send(app, editor::Message::OpenTemplateModal);
    send(app, editor::Message::TemplateDwgNoChanged(number.into()));
    send(
        app,
        editor::Message::TemplateDwgTitleChanged("E01 test".into()),
    );
    send(app, editor::Message::ConfirmCreateFromTemplate);
}

#[test]
fn e01_standard_sheet_is_metric_and_has_no_edit_history() {
    let _ui = crate::headless_ui_lock();
    let mut app = launched(false);
    let previous = app.tabs[app.active_tab].id;
    let units = app.tabs[app.active_tab]
        .scene
        .document
        .header
        .insertion_units;
    template(&mut app, "E01-A");
    let tab = &app.tabs[app.active_tab];
    assert_ne!(tab.id, previous);
    assert!(tab.dirty && tab.history.undo_stack.is_empty());
    assert_eq!(tab.scene.document.header.insertion_units, 4);
    assert_eq!(
        review::read_title_block_override(&tab.scene.document).drawing_number,
        "E01-A"
    );
    assert_eq!(
        app.tabs
            .iter()
            .find(|t| t.id == previous)
            .unwrap()
            .scene
            .document
            .header
            .insertion_units,
        units
    );
}

fn send_editor(app: &mut OpenCADStudio, msg: editor::Message) {
    let task = app.update(AppMessage::PidShell(Message::Editor(msg)));
    app.drive_headless_task(task).unwrap();
}

#[test]
fn e01_invalid_reference_and_late_picker_never_change_another_sheet() {
    use editor::Message::*;
    let _ui = crate::headless_ui_lock();
    let mut app = launched(false);
    let count = app.tabs.len();
    send_editor(&mut app, OpenTemplateModal);
    send_editor(&mut app, ToggleTemplateUnderlay(true));
    send_editor(&mut app, ReferenceValue(0, "missing.dxf".into()));
    send_editor(&mut app, ConfirmCreateFromTemplate);
    assert_eq!(app.tabs.len(), count);
    assert!(app.pid_shell.editor.template_modal_open);
    send_editor(&mut app, CloseTemplateModal);
    send_editor(&mut app, OpenTemplateModal);
    send_editor(&mut app, ReferencePicked(1, Some("late.dxf".into())));
    assert!(!app.pid_shell.editor.template_with_underlay);
    send_editor(&mut app, ConfirmCreateFromTemplate);
    assert_eq!(app.tabs.len(), count + 1);
    assert!(doc(&app).layers.get("PID-REFERENCE").is_none());
}

#[test]
fn e01_dxf_reference_is_locked_and_undoable_on_its_own() {
    use editor::Message::*;
    let _ui = crate::headless_ui_lock();
    let mut app = launched(false);
    let tmp = std::env::temp_dir().join(format!("e01-ref-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let input = tmp.join("reference.dxf");
    std::fs::write(
        &input,
        b"0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n5\n21\n5\n0\nENDSEC\n0\nEOF\n",
    )
    .unwrap();
    let before = std::fs::read(&input).unwrap();
    send_editor(&mut app, OpenTemplateModal);
    send_editor(&mut app, ToggleTemplateUnderlay(true));
    for (n, s) in [input.to_str().unwrap(), "23.5", "-7", "2"]
        .iter()
        .enumerate()
    {
        send_editor(&mut app, ReferenceValue(n, s.to_string()));
    }
    send_editor(&mut app, ConfirmCreateFromTemplate);
    let count = |app: &OpenCADStudio| {
        doc(app)
            .model_space_entities()
            .filter(|e| e.common().layer == "PID-REFERENCE")
            .count()
    };
    assert!(!app.pid_shell.editor.template_modal_open);
    assert_eq!(count(&app), 1);
    let layer = doc(&app).layers.get("PID-REFERENCE").unwrap();
    assert!(layer.flags.locked && !layer.is_plottable);
    assert_eq!(app.tabs[app.active_tab].history.undo_stack.len(), 1);
    send_editor(
        &mut app,
        ToggleLayerVisibility("PID-REFERENCE".into(), false),
    );
    assert!(doc(&app).layers.get("PID-REFERENCE").unwrap().flags.off);
    send_editor(
        &mut app,
        ToggleLayerVisibility("PID-REFERENCE".into(), true),
    );
    let _ = app.update(AppMessage::Undo);
    assert_eq!(count(&app), 0);
    assert_eq!(doc(&app).header.insertion_units, 4);
    let _ = app.update(AppMessage::Redo);
    assert_eq!(count(&app), 1);
    assert_eq!(std::fs::read(&input).unwrap(), before);
    let output = tmp.join("sheet.dwg");
    crate::io::save(doc(&app), &output).unwrap();
    let fresh = crate::io::load_file(&output).unwrap();
    assert_eq!(fresh.header.insertion_units, 4);
    assert_eq!(fresh.header.model_space_limits_max.x, 841.);
    assert!(fresh.layers.get("PID-REFERENCE").unwrap().flags.locked);
    assert!(fresh.model_space_entities().any(|e|matches!(e,document::EntityType::Insert(v) if v.insert_point.x==23.5 && v.insert_point.y== -7.)));
    for f in [output, input] {
        std::fs::remove_file(f).unwrap();
    }
    let _ = std::fs::remove_dir(tmp);
}

#[test]
fn e01_pdf_cold_reopen_and_missing_reference() {
    use editor::Message::*;
    let _ui = crate::headless_ui_lock();
    if let Some(dir) = std::env::var_os("E01_REOPEN_PDF") {
        let dir = std::path::PathBuf::from(dir);
        let path = dir.join("a.dwg");
        let mut other = launched(false);
        let task = other.update(AppMessage::OpenRecent(path.clone()));
        other.drive_headless_task(task).unwrap();
        assert_eq!(
            other.tabs[other.active_tab].current_path.as_ref(),
            Some(&path)
        );
        let d = doc(&other);
        assert_eq!(d.header.insertion_units, 4);
        let title = review::read_title_block_override(d);
        assert_eq!(title.drawing_number, "E01-TEST-A");
        assert_eq!(title.seed_template, "A2");
        assert_eq!(title.revision, "A");
        assert!(d.layers.get("PID-REFERENCE").unwrap().flags.locked);
        assert!(d.model_space_entities().any(|ent|matches!(ent,document::EntityType::Underlay(u)
            if (u.x_scale - 12.7).abs() < 1e-8 && u.insertion_point.x == 10. && u.insertion_point.y == 20.)));
        assert!(d
            .model_space_entities()
            .any(|ent| PidAuthor::load(d, ent.common().handle).is_some_and(|a| !a.tag.is_empty())));
        assert!(!editor::template::missing_reference(d));
        std::fs::rename(dir.join("ref.pdf"), dir.join("saved.pdf")).unwrap();
        assert!(editor::template::missing_reference(d));
        std::fs::rename(dir.join("saved.pdf"), dir.join("ref.pdf")).unwrap();
        return;
    }
    let dir = std::env::temp_dir().join(format!("e01-cold-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let pdf = dir.join("ref.pdf");
    let mut bytes = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, obj) in [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 288 144] /Resources << >> /Contents 4 0 R >>",
        "<< /Length 16 >>\nstream\n0 0 m 20 20 l S\n\nendstream",
    ]
    .iter()
    .enumerate()
    {
        offsets.push(bytes.len());
        bytes.extend(format!("{} 0 obj\n{obj}\nendobj\n", i + 1).as_bytes());
    }
    let xref = bytes.len();
    bytes.extend(b"xref\n0 5\n0000000000 65535 f \n");
    for o in offsets {
        bytes.extend(format!("{o:010} 00000 n \n").as_bytes());
    }
    bytes.extend(
        format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    std::fs::write(&pdf, &bytes).unwrap();
    let mut app = launched(false);
    let _ = app.update(AppMessage::ShortcutPressed("CTRL+N".into()));
    assert!(app.pid_shell.editor.template_modal_open);
    send_editor(&mut app, SetTemplateSize("A2"));
    send_editor(&mut app, TemplateDwgNoChanged("E01-TEST-A".into()));
    send_editor(&mut app, TemplateRevisionChanged("A".into()));
    send_editor(&mut app, ToggleTemplateUnderlay(true));
    for (index, value) in [pdf.to_str().unwrap(), "10", "20", "0.5"]
        .into_iter()
        .enumerate()
    {
        send_editor(&mut app, ReferenceValue(index, value.into()));
    }
    send_editor(&mut app, ConfirmCreateFromTemplate);
    assert!(!app.pid_shell.editor.template_modal_open);
    run(&mut app, "PIDINSERT vessel");
    feed(&mut app, &[[230., 200., 0.]]);
    assert!(doc(&app)
        .model_space_entities()
        .any(|e| matches!(e, document::EntityType::Underlay(_))));
    crate::io::save(doc(&app), &dir.join("a.dwg")).unwrap();
    drop(app);
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .env("E01_REOPEN_PDF", &dir)
        .args([
            "--exact",
            "app::pid_shell::pid_editor_screen::e01::e01_pdf_cold_reopen_and_missing_reference",
            "--nocapture",
        ])
        .output()
        .unwrap();
    let output = String::from_utf8_lossy(&status.stdout);
    assert!(
        status.status.success() && output.contains("1 passed"),
        "{output}\n{}",
        String::from_utf8_lossy(&status.stderr)
    );
    assert_eq!(std::fs::read(&pdf).unwrap(), bytes);
    for p in [pdf, dir.join("a.dwg")] {
        std::fs::remove_file(p).unwrap();
    }
    let _ = std::fs::remove_dir(dir);
}

fn e01_pipe(app: &mut OpenCADStudio, tool: Tool, path: &[[f64; 3]]) {
    send_editor(app, editor::Message::Tool(tool));
    feed(app, path);
}

#[test]
fn e01_route_has_real_segments_and_branch_uses_the_hit_line() {
    let _ui = crate::headless_ui_lock();
    let mut app = launched(false);
    template(&mut app, "E01-A");
    e01_pipe(
        &mut app,
        Tool::Pipe,
        &[[20., 30., 0.], [220., 30., 0.], [220., 30., 0.]],
    );
    let a = TopologyTable::load(doc(&app));
    assert_eq!(
        (a.pipe_lines.len(), a.pipe_runs.len(), a.pipe_segments.len()),
        (1, 1, 1)
    );
    assert_eq!(app.tabs[app.active_tab].history.undo_stack.len(), 1);
    e01_pipe(&mut app, Tool::Pipe, &[[20., 150., 0.], [220., 150., 0.]]);
    e01_pipe(&mut app, Tool::Branch, &[[100., 30., 0.], [100., 95., 0.]]);
    let b = TopologyTable::load(doc(&app));
    assert_eq!(b.pipe_runs.len(), 3);
    assert_eq!(b.pipe_runs[2].line_tag, a.pipe_lines[0].tag);
    e01_pipe(
        &mut app,
        Tool::Branch,
        &[[555., 200., 0.], [555., 280., 0.]],
    );
    assert_eq!(TopologyTable::load(doc(&app)), b);
    let _ = app.update(AppMessage::Undo);
    assert_eq!(TopologyTable::load(doc(&app)).pipe_runs.len(), 2);
    let _ = app.update(AppMessage::Redo);
    assert_eq!(TopologyTable::load(doc(&app)), b);
}

#[test]
fn e01_fitting_reciprocal_and_geometry_survive_save_and_undo() {
    let _ui = crate::headless_ui_lock();
    for (a, b, mid) in [
        ([50., 100., 0.], [300., 100., 0.], [150., 100., 0.]),
        ([300., 100., 0.], [50., 100., 0.], [150., 100., 0.]),
        ([150., 50., 0.], [150., 300., 0.], [150., 100., 0.]),
    ] {
        let mut app = launched(false);
        template(&mut app, "E01-PIPE");
        e01_pipe(&mut app, Tool::Pipe, &[a, b]);
        let original = TopologyTable::load(doc(&app));
        run(&mut app, "PIDFITTING gate_valve");
        feed(&mut app, &[mid]);
        let after = TopologyTable::load(doc(&app));
        assert_eq!(after.pipe_segments.len(), 2);
        let f = &after.fittings[0];
        for (name, peer) in &f.ports {
            let segment = after
                .pipe_segments
                .iter()
                .find(|s| Some(&s.handle) == peer.as_ref())
                .unwrap();
            let target = format!("{}:{name}", f.handle);
            assert!([&segment.start, &segment.end]
                .iter()
                .any(|e| e.peer.as_deref() == Some(target.as_str())));
        }
        let _ = app.update(AppMessage::Undo);
        assert_eq!(TopologyTable::load(doc(&app)), original);
        let _ = app.update(AppMessage::Redo);
        assert_eq!(TopologyTable::load(doc(&app)), after);
        let file = std::env::temp_dir().join(format!("pipe-{}.dwg", std::process::id()));
        crate::io::save(doc(&app), &file).unwrap();
        assert_eq!(
            TopologyTable::load(&crate::io::load_file(&file).unwrap()),
            after
        );
        std::fs::remove_file(file).unwrap();
    }
}

#[test]
#[ignore = "requires an independently verified private valve profile"]
fn e01_native_route_from_card_reopens() {
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false);
    let path = std::path::PathBuf::from(std::env::var_os("QA194_NATIVE_PALETTE").unwrap());
    app.pid_symbols = crate::pid::symbols::SymbolLibrary::from_path(&path).unwrap();
    template(&mut app, "E01-A");
    let block = app
        .pid_symbols
        .block_names()
        .into_iter()
        .find(|b| {
            app.pid_symbols
                .inline_mm(b)
                .is_some_and(|p| p.angle_deg == 0 && !p.nominal.contains('/'))
        })
        .unwrap();
    let nominal = app.pid_symbols.inline_mm(&block).unwrap().nominal.clone();
    e01_pipe(&mut app, Tool::Pipe, &[[10., 30., 0.], [180., 30., 0.]]);
    run(
        &mut app,
        &format!("PIDSETPROP L-1001-01 公称直径 {nominal}"),
    );
    e01_pipe(&mut app, Tool::Branch, &[[110., 30., 0.], [110., 85., 0.]]);
    send_editor(
        &mut app,
        editor::Message::SelectSymbolCategory(Some("valve".to_owned())),
    );
    send_editor(&mut app, editor::Message::SymbolQueryChanged("G2".into()));
    let rect = at(&drawn(&app), &format!("symbol:{block}"));
    click(&mut app, rect.center());
    assert_eq!(running(&app), Some("PIDFITTING"));
    feed(&mut app, &[[40., 30., 0.]]);
    let table = TopologyTable::load(doc(&app));
    assert_eq!(table.fittings.len(), 1, "{table:?}");
    assert_eq!(table.pipe_segments.len(), 3);
    let handle = crate::pid::topology::parse_handle(&table.fittings[0].handle).unwrap();
    let document::EntityType::Insert(insert) = doc(&app).get_entity(handle).unwrap() else {
        panic!("expected fitting")
    };
    let ports = crate::pid::symbols::placed_ports(doc(&app), insert);
    assert_eq!(ports.len(), 2);
    for (n, (x, y)) in ports.into_iter().enumerate() {
        let name = format!("连接点{}", n + 1);
        let seg = table.fittings[0].ports[&name].as_ref().unwrap();
        let host = table
            .pipe_segments
            .iter()
            .find(|s| &s.handle == seg)
            .unwrap();
        assert!([&host.start, &host.end].iter().any(|e| e.peer.as_ref()
            == Some(&format!("{}:{name}", table.fittings[0].handle))
            && (e.point[0] - x).abs() < 1e-7
            && (e.point[1] - y).abs() < 1e-7));
    }
    let _ = app.update(AppMessage::Undo);
    assert!(TopologyTable::load(doc(&app)).fittings.is_empty());
    let _ = app.update(AppMessage::Redo);
    let dir = std::path::PathBuf::from(std::env::var_os("E01_TEST_OUTPUT").unwrap());
    let path = dir.join("E01-A.dwg");
    crate::io::save(doc(&app), &path).unwrap();
    let back = crate::io::load_file(&path).unwrap();
    assert_eq!(TopologyTable::load(&back), table);
    assert_eq!(
        PidAuthor::load(&back, handle).unwrap().tag,
        PidAuthor::load(doc(&app), handle).unwrap().tag
    );
}

fn sheet_pair(app: &mut OpenCADStudio) -> [(usize, document::Handle); 2] {
    let mut add = |num: &str, kind: ConnectorKind, at: f64| {
        template(app, num);
        e01_pipe(app, Tool::Pipe, &[[20., 80., 0.], [220., 80., 0.]]);
        e01_pipe(app, Tool::Connector(kind), &[[at, 80., 0.]]);
        let t = TopologyTable::load(doc(app));
        assert_eq!(
            t.connectors.len(),
            1,
            "connector should land on the actual run"
        );
        (
            app.active_tab,
            crate::pid::topology::parse_handle(&t.connectors[0].handle).unwrap(),
        )
    };
    [
        add("E01-A", ConnectorKind::PipeOut, 220.),
        add("E01-B", ConnectorKind::PipeIn, 20.),
    ]
}

#[test]
fn e01_cross_sheet_bind_is_reciprocal_and_survives_reverse_open() {
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false);
    let [(a, ha), (b, hb)] = sheet_pair(&mut app);
    select(&mut app, hb);
    send_editor(
        &mut app,
        editor::Message::SetConnectorTarget {
            handle: hb,
            drawing: "E01-A".into(),
        },
    );
    let peer = |app: &OpenCADStudio, i: usize| {
        TopologyTable::load(&app.tabs[i].scene.document).connectors[0]
            .peer
            .clone()
    };
    assert!(peer(&app, a).is_some() && peer(&app, b).is_some());
    let dir = std::env::temp_dir().join(format!("e01-opc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path_a = dir.join("unrelated-a.dwg");
    let path_b = dir.join("unknown-b.dwg");
    for (i, dest) in [(a, &path_a), (b, &path_b)] {
        crate::io::save(&app.tabs[i].scene.document, dest).unwrap();
    }
    drop(app);
    let mut app = launched(false);
    for dest in [&path_b, &path_a] {
        let task = app.update(AppMessage::OpenRecent(dest.clone()));
        app.drive_headless_task(task).unwrap();
    }
    let i = app.active_tab;
    assert_eq!(
        review::read_title_block_override(doc(&app)).drawing_number,
        "E01-A"
    );
    select(&mut app, ha);
    send_editor(&mut app, editor::Message::JumpConnector(ha));
    assert_ne!(i, app.active_tab);
    assert_eq!(
        review::read_title_block_override(doc(&app)).drawing_number,
        "E01-B"
    );
    assert!(app.tabs[app.active_tab]
        .scene
        .selected_handles_in_order()
        .contains(&hb));
    send_editor(
        &mut app,
        editor::Message::SetConnectorTarget {
            handle: hb,
            drawing: String::new(),
        },
    );
    assert!(peer(&app, app.active_tab).is_none());
    let back = app.active_tab;
    send_editor(&mut app, editor::Message::JumpConnector(hb));
    assert_eq!(app.active_tab, back);
    let _ = app.update(AppMessage::Undo);
    send_editor(&mut app, editor::Message::JumpConnector(hb));
    assert_eq!(app.active_tab, i);
    drop(app);
    for f in [path_a, path_b] {
        std::fs::remove_file(f).unwrap();
    }
    let _ = std::fs::remove_dir(dir);
}

#[test]
fn e01_trace_requires_a_unique_peer_and_ignores_unconnected_objects() {
    use editor::Message as E;
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false);
    let [(a, ha), (b, hb)] = sheet_pair(&mut app);
    let bind = |app: &mut OpenCADStudio, num: &str| {
        send_editor(
            app,
            E::SetConnectorTarget {
                handle: hb,
                drawing: num.into(),
            },
        )
    };
    bind(&mut app, "missing");
    assert!(editor::flow::peer(&app, b, hb).is_none());
    bind(&mut app, "E01-A");
    assert_eq!(editor::flow::peer(&app, b, hb), Some((a, ha)));
    run(&mut app, "PIDINSERT vessel");
    feed(&mut app, &[[360., 260., 0.]]);
    let unrelated = last_symbol(&app);
    select(&mut app, hb);
    let steps = editor::flow::trace(&app);
    assert!(steps
        .iter()
        .any(|step| step.tab == app.tabs[a].id && step.handle == ha));
    assert!(!steps
        .iter()
        .any(|step| step.tab == app.tabs[b].id && step.handle == unrelated));
    let old = app.tabs[b].history.undo_stack.len();
    send_editor(&mut app, E::ToggleOverlay(editor::CanvasOverlay::Flow));
    send_editor(&mut app, E::JumpConnector(hb));
    assert_eq!(app.active_tab, a);
    send_editor(&mut app, E::ReturnFromTrace);
    assert_eq!(app.active_tab, b);
    assert_eq!(app.tabs[b].history.undo_stack.len(), old);
    template(&mut app, "E01-A");
    assert!(editor::flow::peer(&app, b, hb).is_none());
    assert!(editor::flow::peer(&app, a, ha).is_none());
    let _ = app.update(AppMessage::TabSwitch(b));
    send_editor(&mut app, E::JumpConnector(hb));
    assert_eq!(app.active_tab, b);
}
