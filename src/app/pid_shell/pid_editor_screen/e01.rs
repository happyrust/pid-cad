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

#[test]
fn e01_duplicate_tag_never_changes_another_object_or_enters_history() {
    use editor::Message as E;
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false);
    template(&mut app, "E01-TAG");
    let mut make = |x| {
        run(&mut app, "PIDINSERT vessel");
        feed(&mut app, &[[x, 150., 0.]]);
        last_symbol(&app)
    };
    let a = make(80.);
    let b = make(220.);
    let a0 = PidAuthor::load(doc(&app), a).unwrap();
    let b0 = PidAuthor::load(doc(&app), b).unwrap();
    assert_ne!(a0.tag, b0.tag);
    select(&mut app, b);
    let n = app.tabs[app.active_tab].history.undo_stack.len();
    send_editor(
        &mut app,
        E::FieldInput {
            handle: b,
            field: "pid_tag".into(),
            text: a0.tag.clone(),
        },
    );
    send_editor(&mut app, E::FieldSubmit);
    assert_eq!(PidAuthor::load(doc(&app), b).unwrap(), b0);
    assert_eq!(PidAuthor::load(doc(&app), a).unwrap(), a0);
    assert_eq!(app.tabs[app.active_tab].history.undo_stack.len(), n);
    send_editor(
        &mut app,
        E::FieldInput {
            handle: b,
            field: "pid_props_设计压力".into(),
            text: "1.8 MPa".into(),
        },
    );
    send_editor(&mut app, E::FieldSubmit);
    let b1 = PidAuthor::load(doc(&app), b).unwrap();
    assert_ne!(b1.props, b0.props);
    assert_eq!(app.tabs[app.active_tab].history.undo_stack.len(), n + 1);
    let _ = app.update(AppMessage::Undo);
    assert_eq!(PidAuthor::load(doc(&app), b).unwrap(), b0);
    let _ = app.update(AppMessage::Redo);
    assert_eq!(PidAuthor::load(doc(&app), b).unwrap(), b1);
    assert_eq!(PidAuthor::load(doc(&app), a).unwrap(), a0);
}

#[test]
fn e01_duplicate_custom_symbol_is_rejected_and_stock_is_immutable() {
    use super::super::assets_studio::{self, Message as M};
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false);
    template(&mut app, "E01-SYM");
    let id = app.tabs[app.active_tab].id;
    let stock = app.pid_symbols.block_names();
    for _ in 0..2 {
        let _ = assets_studio::update(&mut app, M::OpenNewSymbol);
        let _ = assets_studio::update(&mut app, M::DraftNameChanged("E01 试验符号".into()));
        let _ = assets_studio::update(&mut app, M::SaveCustomSymbol);
    }
    assert_eq!(app.pid_symbols.block_names().len(), stock.len() + 1);
    assert!(stock
        .iter()
        .all(|name| app.pid_symbols.symbol(name).is_some()));
    assert!(app.pid_shell.assets_studio.editor_error.is_some());
    assert_eq!(app.tabs[app.active_tab].id, id);
    assert!(app.tabs[app.active_tab].history.undo_stack.is_empty());
}

#[test]
fn e01_standard_symbol_roundtrip_conflicts_and_restart() {
    use super::super::assets_studio::{self, Message as M, ShapePreset};
    let _guard = crate::headless_ui_lock();
    let root = std::env::temp_dir().join(format!("e01-local-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut app = launched(false);
    app.pid_shell.assets_studio.restore_custom(Some(&root));
    template(&mut app, "E01-SYNC");
    let tag = "E01 测试泵";
    let send = |app: &mut OpenCADStudio, m| {
        let _ = assets_studio::update(app, m);
    };
    send(&mut app, M::OpenNewSymbol);
    send(&mut app, M::DraftNameChanged(tag.into()));
    send(&mut app, M::DraftCategoryChanged("equipment".into()));
    send(
        &mut app,
        M::DraftPresetChanged(ShapePreset::CentrifugalPump),
    );
    send(&mut app, M::ToggleDraftTwoPorts(false));
    send(&mut app, M::SaveCustomSymbol);
    assert!(app.pid_shell.assets_studio.editor_error.is_none());
    let block = app.pid_shell.assets_studio.selected_symbol.clone().unwrap();
    run(&mut app, &format!("PIDINSERT {block}"));
    feed(&mut app, &[[140., 110., 0.]]);
    let h = last_symbol(&app);
    let a = PidAuthor::load(doc(&app), h).unwrap();
    let count = app.tabs[app.active_tab].history.undo_stack.len();
    let previous = doc(&app).entities_in_block(&block).count();
    let file = root.join("custom-symbols.json");
    let initial = std::fs::read(&file).unwrap();
    send(&mut app, M::EditCustomSymbol(block.clone()));
    send(&mut app, M::ToggleDraftTwoPorts(true));
    send(&mut app, M::SaveCustomSymbol);
    assert!(app.pid_shell.assets_studio.editor_error.is_some());
    assert_eq!(std::fs::read(&file).unwrap(), initial);
    assert_eq!(app.tabs[app.active_tab].history.undo_stack.len(), count);
    send(&mut app, M::ToggleDraftTwoPorts(false));
    send(&mut app, M::DraftPresetChanged(ShapePreset::VerticalVessel));
    send(&mut app, M::SaveCustomSymbol);
    assert!(app.pid_shell.assets_studio.editor_error.is_none());
    let after = doc(&app).entities_in_block(&block).count();
    assert_ne!(previous, after);
    assert_eq!(PidAuthor::load(doc(&app), h).unwrap(), a);
    let _ = app.update(AppMessage::Undo);
    assert_eq!(doc(&app).entities_in_block(&block).count(), previous);
    let _ = app.update(AppMessage::Redo);
    assert_eq!(doc(&app).entities_in_block(&block).count(), after);
    let mut next = launched(false);
    next.pid_shell.assets_studio.restore_custom(Some(&root));
    next.pid_shell
        .assets_studio
        .install_custom(&mut next.pid_symbols);
    let def = next.pid_symbols.symbol(&block).unwrap();
    assert_eq!(def.label, tag);
    assert_eq!(def.geometry, ShapePreset::VerticalVessel.geometry());
    std::fs::remove_file(file).unwrap();
    let _ = std::fs::remove_dir(root);
}

#[test]
fn e01_revision_change_makes_connection_pending_and_blocks_export() {
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false);
    let [(a, _), (b, hb)] = sheet_pair(&mut app);
    select(&mut app, hb);
    send_editor(
        &mut app,
        editor::Message::SetConnectorTarget {
            handle: hb,
            drawing: "E01-A".into(),
        },
    );
    let mut title = review::read_title_block_override(&app.tabs[a].scene.document);
    title.revision = "new".into();
    review::store_title_block_override(&mut app.tabs[a].scene.document, &title);
    assert!(editor::flow::peer(&app, b, hb).is_none());
    assert!(editor::flow::conflict(&app, b).is_some());
    let _ = app.update(AppMessage::ShortcutPressed("CTRL+S".into()));
    assert!(app.pid_shell.editor.edit_error.is_some());
    let _ = export_modal::open_for(&mut app, export_modal::ExportScope::SingleTab(b));
    let pf = export_modal::compute_preflight(&app);
    assert!(!pf.can_export);
    assert!(app.tabs[b].dirty);
}

#[test]
#[ignore = "requires a verified seed, private palette, and unique evidence directory"]
fn e01_joint_export_after_cold_open() {
    let _guard = crate::headless_ui_lock();
    let root = std::path::PathBuf::from(std::env::var_os("E01_TEST_OUTPUT").unwrap());
    let seed = std::path::PathBuf::from(std::env::var_os("E01_SEED").unwrap());
    let path = root.join("E01-A.dwg");
    let mut app = launched(false);
    app.pid_symbols = crate::pid::symbols::SymbolLibrary::from_path(&std::path::PathBuf::from(
        std::env::var_os("QA194_NATIVE_PALETTE").unwrap(),
    ))
    .unwrap();
    let task = app.update(AppMessage::OpenRecent(path.clone()));
    app.drive_headless_task(task).unwrap();
    assert_eq!(app.tabs[app.active_tab].current_path.as_ref(), Some(&path));
    let ti = app.active_tab;
    let before = TopologyTable::load(doc(&app));
    assert_eq!(before.fittings.len(), 1);
    let h = crate::pid::topology::parse_handle(&before.fittings[0].handle).unwrap();
    select(&mut app, h);
    send_editor(
        &mut app,
        editor::Message::FieldInput {
            handle: h,
            field: "pid_props_设计压力".into(),
            text: "1.8 MPa".into(),
        },
    );
    send_editor(&mut app, editor::Message::FieldSubmit);
    assert!(PidAuthor::load(doc(&app), h)
        .unwrap()
        .props
        .contains("1.8 MPa"));
    let task = app.update(AppMessage::ShortcutPressed("CTRL+S".into()));
    app.drive_headless_task(task).unwrap();
    assert!(!app.tabs[ti].dirty, "Ctrl+S did not save");
    let back = crate::io::load_file(&path).unwrap();
    assert_eq!(TopologyTable::load(&back), before);
    assert!(PidAuthor::load(&back, h).unwrap().props.contains("1.8 MPa"));
    let out = root.join("five");
    let _ = export_modal::open_for(&mut app, export_modal::ExportScope::SingleTab(ti));
    let m = &mut app.pid_shell.export_modal;
    m.out_dir = out.to_string_lossy().into_owned();
    m.seed_path = seed.to_string_lossy().into_owned();
    m.write_pid = true;
    m.write_xml = true;
    m.write_pdf = true;
    m.verify_ab = true;
    let task = app.update(AppMessage::PidShell(Message::ExportModal(
        export_modal::Message::StartExport,
    )));
    app.drive_headless_task(task).unwrap();
    let modal = &app.pid_shell.export_modal;
    assert!(modal.error.is_none(), "{:?}", modal.error);
    let result = modal.result.as_ref().unwrap();
    assert!(result.failure.is_none(), "{:?}", result.failure);
    assert_eq!(result.artifacts.len(), 5);
    let coverage: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out.join("E01-A_Coverage.json")).unwrap()).unwrap();
    assert_eq!(coverage["title_block"]["drawing_number"], "E01-A");
    assert_eq!(coverage["title_block"]["drawing_title"], "E01 test");
    assert_eq!(coverage["piping_synthesis"]["pipelines"], 1);
    assert_eq!(coverage["piping_synthesis"]["piping_branch_points"], 1);
    assert_eq!(coverage["pipe_network_census"]["labeled_runs"], 2);
    let xml = std::fs::read_to_string(out.join("E01-A_Data.xml")).unwrap();
    assert!(xml.contains(&before.pipe_lines[0].tag));
    assert!(
        xml.matches("PipingConnectors").count() >= 4,
        "every exported connector must reference its pipeline"
    );
    assert_eq!(
        coverage["pipe_network_census"]["dead_end_attribution"]["snapped_to_tee"],
        3
    );
    assert_eq!(
        coverage["pipe_network_census"]["dead_end_attribution"]["open_free_end"],
        3
    );
    assert!(xml.contains(&before.fittings[0].tag.clone().unwrap()));
    let saved: Vec<_> = result
        .artifacts
        .iter()
        .map(|(p, _)| (p.clone(), std::fs::read(p).unwrap()))
        .collect();
    let task = app.update(AppMessage::PidShell(Message::ExportModal(
        export_modal::Message::StartExport,
    )));
    app.drive_headless_task(task).unwrap();
    for (p, bytes) in saved {
        assert_eq!(std::fs::read(p).unwrap(), bytes);
    }
}

#[test]
fn e01_delete_and_cancel_do_not_leave_a_torn_route() {
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false);
    template(&mut app, "E01-DELETE");
    e01_pipe(&mut app, Tool::Pipe, &[[10., 60., 0.], [270., 60., 0.]]);
    let before = TopologyTable::load(doc(&app));
    run(&mut app, "PIDFITTING gate_valve");
    let _ = app.update(AppMessage::CommandEscape);
    assert_eq!(TopologyTable::load(doc(&app)), before);
    run(&mut app, "PIDFITTING gate_valve");
    feed(&mut app, &[[120., 60., 0.]]);
    let connected = TopologyTable::load(doc(&app));
    let h = crate::pid::topology::parse_handle(&connected.fittings[0].handle).unwrap();
    select(&mut app, h);
    let task = app.update(AppMessage::DeleteSelected);
    app.drive_headless_task(task).unwrap();
    let after = TopologyTable::load(doc(&app));
    assert!(doc(&app).get_entity(h).is_none());
    assert!(after.fittings.is_empty());
    assert!(after
        .pipe_segments
        .iter()
        .all(|s| s.start.peer.is_none() && s.end.peer.is_none()));
    let _ = app.update(AppMessage::Undo);
    assert_eq!(TopologyTable::load(doc(&app)), connected);
    let _ = app.update(AppMessage::Redo);
    assert_eq!(TopologyTable::load(doc(&app)), after);
}

#[test]
fn e01_different_lines_cross_without_a_branch_or_a_valve() {
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false);
    template(&mut app, "E01-X");
    e01_pipe(&mut app, Tool::Pipe, &[[10., 100., 0.], [250., 100., 0.]]);
    e01_pipe(&mut app, Tool::Pipe, &[[100., 10., 0.], [100., 200., 0.]]);
    let before = TopologyTable::load(doc(&app));
    assert_eq!(before.pipe_runs.len(), 2);
    let depth = app.tabs[app.active_tab].history.undo_stack.len();
    run(&mut app, "PIDFITTING gate_valve");
    feed(&mut app, &[[100., 100., 0.]]);
    assert_eq!(TopologyTable::load(doc(&app)), before);
    assert_eq!(depth, app.tabs[app.active_tab].history.undo_stack.len());
    e01_pipe(
        &mut app,
        Tool::Branch,
        &[[100., 100., 0.], [100., 215., 0.]],
    );
    assert_eq!(TopologyTable::load(doc(&app)), before);
    let h = crate::pid::topology::parse_handle(&before.pipe_segments[0].handle).unwrap();
    select(&mut app, h);
    assert!(editor::flow::trace(&app).is_empty());
}

#[test]
#[ignore = "requires a private approved library and a new isolated output folder"]
fn e01_same_sheet_through_eight_workflows() {
    use super::super::assets_studio::{self, Message as Asset};
    use editor::Message as E;
    let _guard = crate::headless_ui_lock();
    let root = std::path::PathBuf::from(std::env::var_os("E01_TEST_OUTPUT").unwrap());
    let a_path = root.join("A.dwg");
    let b_path = root.join("B.dwg");
    let reference = root.join("reference.dxf");
    std::fs::write(&reference,b"0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n10\n20\n50\n11\n50\n21\n50\n0\nENDSEC\n0\nEOF\n").unwrap();
    let original = std::fs::read(&reference).unwrap();
    let library = crate::pid::symbols::SymbolLibrary::from_path(&std::path::PathBuf::from(
        std::env::var_os("QA194_NATIVE_PALETTE").unwrap(),
    ))
    .unwrap();
    let mut app = launched(false);
    app.pid_symbols = library.clone();
    app.pid_shell.assets_studio.restore_custom(Some(&root));
    let _ = app.update(AppMessage::ShortcutPressed("CTRL+N".into()));
    send_editor(&mut app, E::TemplateDwgNoChanged("E01-A".into()));
    send_editor(&mut app, E::TemplateDwgTitleChanged("E01 test".into()));
    send_editor(&mut app, E::TemplateRevisionChanged("A".into()));
    send_editor(&mut app, E::ToggleTemplateUnderlay(true));
    send_editor(
        &mut app,
        E::ReferenceValue(0, reference.to_string_lossy().into_owned()),
    );
    send_editor(&mut app, E::ConfirmCreateFromTemplate);
    assert!(doc(&app).layers.get("PID-REFERENCE").unwrap().flags.locked);
    assert_eq!(doc(&app).header.insertion_units, 4);
    let a = app.active_tab;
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
    send_editor(&mut app, E::SelectSymbolCategory(Some("valve".into())));
    send_editor(&mut app, E::SymbolQueryChanged("G2 0°".into()));
    let rect = at(&drawn(&app), &format!("symbol:{block}"));
    click(&mut app, rect.center());
    feed(&mut app, &[[40., 30., 0.]]);
    let t = TopologyTable::load(doc(&app));
    assert_eq!(t.pipe_segments.len(), 3);
    let valve = crate::pid::topology::parse_handle(&t.fittings[0].handle).unwrap();
    let valve_tag = PidAuthor::load(doc(&app), valve).unwrap().tag;
    e01_pipe(
        &mut app,
        Tool::Connector(ConnectorKind::parse("pipe_out").unwrap()),
        &[[180., 30., 0.]],
    );
    let ca = TopologyTable::load(doc(&app)).connectors[0].clone();
    let ha = crate::pid::topology::parse_handle(&ca.handle).unwrap();
    template(&mut app, "E01-B");
    let b = app.active_tab;
    assert!(doc(&app).layers.get("PID-REFERENCE").is_none());
    e01_pipe(&mut app, Tool::Pipe, &[[20., 130., 0.], [320., 130., 0.]]);
    e01_pipe(
        &mut app,
        Tool::Connector(ConnectorKind::parse("pipe_in").unwrap()),
        &[[20., 130., 0.]],
    );
    let hb =
        crate::pid::topology::parse_handle(&TopologyTable::load(doc(&app)).connectors[0].handle)
            .unwrap();
    select(&mut app, hb);
    send_editor(
        &mut app,
        E::SetConnectorTarget {
            handle: hb,
            drawing: "E01-A".into(),
        },
    );
    assert_eq!(editor::flow::peer(&app, a, ha), Some((b, hb)));
    let _ = app.update(AppMessage::TabSwitch(a));
    select(&mut app, valve);
    for _ in 0..2 {
        let path = editor::flow::trace(&app);
        assert!(path
            .iter()
            .any(|s| s.tab == app.tabs[b].id && s.handle == hb));
        let _ = app.update(AppMessage::ShortcutPressed("SHIFT+F10".into()));
        assert!(app.pid_shell.editor.context_open);
        send_editor(&mut app, E::TraceContext);
        assert!(says(&app, "工艺流路追踪"));
        let dest = app.tabs[b].id;
        send_editor(&mut app, E::FocusTrace(dest, hb));
        assert_eq!(app.active_tab, b);
        send_editor(&mut app, E::ReturnFromTrace);
        assert_eq!(app.active_tab, a);
        assert!(app.tabs[a]
            .scene
            .selected_handles_in_order()
            .contains(&valve));
        let _ = app.update(AppMessage::PidShell(Message::ToggleTheme));
    }
    let unchanged = TopologyTable::load(&app.tabs[b].scene.document);
    send_editor(
        &mut app,
        E::FieldInput {
            handle: valve,
            field: "pid_props_设计压力".into(),
            text: "1.8 MPa".into(),
        },
    );
    send_editor(&mut app, E::FieldSubmit);
    let changed = PidAuthor::load(doc(&app), valve).unwrap();
    assert!(changed.props.contains("1.8 MPa"));
    let _ = app.update(AppMessage::Undo);
    assert_ne!(PidAuthor::load(doc(&app), valve).unwrap(), changed);
    let _ = app.update(AppMessage::Redo);
    assert_eq!(PidAuthor::load(doc(&app), valve).unwrap(), changed);
    let old = app.tabs[a].history.undo_stack.len();
    send_editor(&mut app, E::OpenAssetSymbols);
    let _ = assets_studio::update(&mut app, Asset::DraftNameChanged("E01-S".into()));
    let _ = assets_studio::update(&mut app, Asset::SaveCustomSymbol);
    assert!(app.pid_shell.assets_studio.editor_error.is_none());
    let _ = assets_studio::update(&mut app, Asset::GoToEditor);
    assert_eq!(app.active_tab, a);
    assert_eq!(app.tabs[a].history.undo_stack.len(), old);
    assert_eq!(PidAuthor::load(doc(&app), valve).unwrap(), changed);
    assert_eq!(TopologyTable::load(&app.tabs[b].scene.document), unchanged);
    assert!(editor::flow::conflict(&app, a).is_none());
    let expected = TopologyTable::load(doc(&app));
    crate::io::save(doc(&app), &a_path).unwrap();
    crate::io::save(&app.tabs[b].scene.document, &b_path).unwrap();
    drop(app);
    let mut app = launched(false);
    app.pid_symbols = library;
    app.pid_shell.assets_studio.restore_custom(Some(&root));
    app.pid_shell
        .assets_studio
        .install_custom(&mut app.pid_symbols);
    for path in [&b_path, &a_path] {
        let task = app.update(AppMessage::OpenRecent(path.clone()));
        app.drive_headless_task(task).unwrap();
        if app.missing_fonts.is_some() {
            let _ = app.update(AppMessage::MissingFontsDismiss);
        }
    }
    let i = app.active_tab;
    assert_eq!(TopologyTable::load(doc(&app)), expected);
    assert_eq!(PidAuthor::load(doc(&app), valve).unwrap(), changed);
    assert_eq!(PidAuthor::load(doc(&app), valve).unwrap().tag, valve_tag);
    assert_eq!(std::fs::read(&reference).unwrap(), original);
    assert!(editor::flow::peer(&app, i, ha).is_some());
    let _ = export_modal::open_for(&mut app, export_modal::ExportScope::SingleTab(i));
    let m = &mut app.pid_shell.export_modal;
    m.out_dir = root.join("bundle").to_string_lossy().into_owned();
    m.seed_path = std::env::var("E01_SEED").unwrap();
    m.write_pid = true;
    m.write_xml = true;
    m.write_pdf = true;
    m.verify_ab = true;
    let task = app.update(AppMessage::PidShell(Message::ExportModal(
        export_modal::Message::StartExport,
    )));
    app.drive_headless_task(task).unwrap();
    let modal = &app.pid_shell.export_modal;
    assert!(modal.error.is_none(), "{:?}", modal.error);
    let result = modal.result.as_ref().unwrap();
    assert!(result.failure.is_none(), "{:?}", result.failure);
    assert_eq!(result.artifacts.len(), 5);
    let bundle = root.join("bundle");
    let coverage_path = std::fs::read_dir(&bundle)
        .unwrap()
        .filter_map(Result::ok)
        .map(|f| f.path())
        .find(|p| p.to_string_lossy().ends_with("_Coverage.json"))
        .unwrap();
    let report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&coverage_path).unwrap()).unwrap();
    assert_eq!(
        report["offpage_connectors"][0]["target_dwg_number"],
        "E01-B"
    );
    assert_eq!(report["offpage_connectors"][0]["line_label"], "L-1001");
    assert_eq!(report["piping_synthesis"]["piping_branch_points"], 1);
    assert_eq!(
        report["pipe_network_census"]["dead_end_attribution"]["snapped_to_offpage"],
        1
    );
    let data = std::fs::read_to_string(
        coverage_path
            .to_string_lossy()
            .replace("_Coverage.json", "_Data.xml"),
    )
    .unwrap();
    assert!(data.contains("PIDBranchPoint") && data.contains("ToFromText=\"E01-B\""));
    assert_eq!(report["pid_verification"]["xml_rep_count"], 6);
}

#[test]
fn e01_rebinding_and_removal_never_bridge_the_old_sheet() {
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
    assert_eq!(editor::flow::peer(&app, a, ha), Some((b, hb)));
    template(&mut app, "E01-C");
    let c = app.active_tab;
    e01_pipe(&mut app, Tool::Pipe, &[[20., 90., 0.], [220., 90., 0.]]);
    e01_pipe(
        &mut app,
        Tool::Connector(ConnectorKind::parse("pipe_in").unwrap()),
        &[[20., 90., 0.]],
    );
    let hc =
        crate::pid::topology::parse_handle(&TopologyTable::load(doc(&app)).connectors[0].handle)
            .unwrap();
    let _ = app.update(AppMessage::TabSwitch(a));
    select(&mut app, ha);
    send_editor(
        &mut app,
        editor::Message::SetConnectorTarget {
            handle: ha,
            drawing: "E01-C".into(),
        },
    );
    assert_eq!(editor::flow::peer(&app, a, ha), Some((c, hc)));
    assert!(editor::flow::peer(&app, b, hb).is_none());
    let _ = app.update(AppMessage::Undo);
    assert_eq!(editor::flow::peer(&app, b, hb), Some((a, ha)));
    assert!(editor::flow::peer(&app, c, hc).is_none());
    let _ = app.update(AppMessage::Redo);
    select(&mut app, ha);
    let _ = app.update(AppMessage::DeleteSelected);
    assert!(editor::flow::peer(&app, c, hc).is_none());
    assert!(TopologyTable::load(doc(&app)).connectors.is_empty());
    let _ = app.update(AppMessage::Undo);
    assert_eq!(editor::flow::peer(&app, c, hc), Some((a, ha)));
}

#[test]
fn e01_signal_peer_is_separate_from_process_lines() {
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false);
    let mut make = |number: &str, kind: &str| {
        template(&mut app, number);
        e01_pipe(&mut app, Tool::Signal, &[[10., 150., 0.], [240., 150., 0.]]);
        e01_pipe(
            &mut app,
            Tool::Connector(ConnectorKind::parse(kind).unwrap()),
            &[[240., 150., 0.]],
        );
        let t = TopologyTable::load(doc(&app));
        (
            app.active_tab,
            crate::pid::topology::parse_handle(&t.connectors[0].handle).unwrap(),
        )
    };
    let (a, ha) = make("SIG-A", "signal_out");
    let (b, hb) = make("SIG-B", "signal_in");
    select(&mut app, hb);
    send_editor(
        &mut app,
        editor::Message::SetConnectorTarget {
            handle: hb,
            drawing: "SIG-A".into(),
        },
    );
    assert_eq!(editor::flow::peer(&app, a, ha), Some((b, hb)));
    send_editor(
        &mut app,
        editor::Message::SetConnectorTarget {
            handle: hb,
            drawing: String::new(),
        },
    );
    assert!(editor::flow::peer(&app, a, ha).is_none());
    let _ = app.update(AppMessage::Undo);
    assert_eq!(editor::flow::peer(&app, b, hb), Some((a, ha)));
}

#[test]
fn e01_command_jump_and_trace_follow_the_same_pair_as_the_inspector() {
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
    let depths = |app: &OpenCADStudio| [a, b].map(|i| app.tabs[i].history.undo_stack.len());
    let before = depths(&app);
    run(&mut app, &format!("PIDCONNECTOR JUMP {:X}", hb.value()));
    assert_eq!(
        app.active_tab, a,
        "a jump must really change the active sheet"
    );
    assert!(app.tabs[a].scene.selected_handles_in_order().contains(&ha));
    run(&mut app, "PIDTRACE ALLTABS");
    assert!(app.tabs[b].scene.selected_handles_in_order().contains(&hb));
    assert_eq!(depths(&app), before);
    let _ = app.update(AppMessage::TabSwitch(a));
    select(&mut app, ha);
    run(&mut app, &format!("PIDPAIR {:X} DISCONNECT", ha.value()));
    assert!(editor::flow::peer(&app, a, ha).is_none());
    assert!(editor::flow::peer(&app, b, hb).is_none());
    run(&mut app, &format!("PIDCONNECTOR JUMP {:X}", ha.value()));
    assert_eq!(app.active_tab, a);
    let to = app.tabs[b].id;
    run(
        &mut app,
        &format!("PIDPAIR {:X} {to}:{:X}", ha.value(), hb.value()),
    );
    assert_eq!(editor::flow::peer(&app, a, ha), Some((b, hb)));
}
#[test]
fn e01_trace_navigation_keeps_clean_views_clean() {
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
    app.tabs[a].dirty = false;
    assert!(app.tabs[b].dirty);
    let depths = [a, b].map(|i| app.tabs[i].history.undo_stack.len());
    send_editor(&mut app, editor::Message::JumpConnector(hb));
    assert_eq!(app.active_tab, a);
    assert_eq!(
        app.tabs[a].last_synced_camera_gen,
        app.tabs[a].scene.camera_generation
    );
    assert!(!app.tabs[a].dirty);
    run(&mut app, &format!("PIDCONNECTOR JUMP {:X}", ha.value()));
    assert_eq!(app.active_tab, b);
    assert!(app.tabs[b].dirty);
    assert!(!app.tabs[a].dirty);
    assert_eq!([a, b].map(|i| app.tabs[i].history.undo_stack.len()), depths);
}

#[test]
fn e01_focus_and_modal_cancellation_keep_the_canvas_untouched() {
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false);
    template(&mut app, "E01-FOCUS");
    run(&mut app, "PIDINSERT vessel");
    feed(&mut app, &[[140., 110., 0.]]);
    let h = last_symbol(&app);
    select(&mut app, h);
    let initial = drawing(&app);
    let history = app.tabs[app.active_tab].history.undo_stack.len();
    for _ in 0..2 {
        send_editor(
            &mut app,
            editor::Message::FieldInput {
                handle: h,
                field: "pid_tag".into(),
                text: "L B S C R".into(),
            },
        );
        for key in [
            AppMessage::DeleteSelected,
            AppMessage::CommandBackspace,
            AppMessage::CommandSpace,
            AppMessage::Undo,
            AppMessage::Redo,
        ] {
            let _ = app.update(key);
        }
        assert_eq!(drawing(&app), initial);
        assert!(app.pid_shell.editor.has_draft());
        let _ = app.update(AppMessage::ShortcutPressed("ESCAPE".into()));
        assert!(!app.pid_shell.editor.has_draft());
        assert_eq!(drawing(&app), initial);
        let _ = app.update(AppMessage::ShortcutPressed("CTRL+N".into()));
        assert!(app.pid_shell.editor.template_modal_open);
        let n = app.tabs.len();
        for key in ["CTRL+K", "CTRL+S", "CTRL+Z", "DELETE", "B", "S", "C"] {
            let _ = app.update(AppMessage::ShortcutPressed(key.into()));
        }
        assert!(app.pid_shell.editor.template_modal_open);
        assert!(!app.pid_shell.command_palette.open);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        let _ = app.update(AppMessage::CommandEscape);
        assert!(!app.pid_shell.editor.template_modal_open);
        assert_eq!(app.tabs.len(), n);
        assert_eq!(app.tabs[app.active_tab].history.undo_stack.len(), history);
        assert_eq!(drawing(&app), initial);
        let _ = app.update(AppMessage::PidShell(Message::ToggleTheme));
    }
}

#[test]
fn e01_custom_update_preserves_same_shape_insulation_and_identifiers() {
    use super::super::assets_studio::{self, Message as M, ShapePreset};
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false);
    template(&mut app, "E01-EXCEPTION");
    let send = |app: &mut OpenCADStudio, m| {
        let _ = assets_studio::update(app, m);
    };
    send(&mut app, M::OpenNewSymbol);
    send(&mut app, M::DraftNameChanged("E01 本地阀门".into()));
    send(&mut app, M::DraftCategoryChanged("valve".into()));
    send(
        &mut app,
        M::DraftPresetChanged(ShapePreset::JacketedBallValve),
    );
    send(&mut app, M::ToggleDraftTwoPorts(true));
    send(&mut app, M::SaveCustomSymbol);
    let block = app.pid_shell.assets_studio.selected_symbol.clone().unwrap();
    let mut add = |x, value: &str| {
        run(&mut app, &format!("PIDINSERT {block}"));
        feed(&mut app, &[[x, 160., 0.]]);
        let h = last_symbol(&app);
        select(&mut app, h);
        send_editor(
            &mut app,
            editor::Message::FieldInput {
                handle: h,
                field: "pid_props_绝热等级".into(),
                text: value.to_owned(),
            },
        );
        send_editor(&mut app, editor::Message::FieldSubmit);
        h
    };
    let ha = add(100., "保温");
    let hb = add(300., "不保温");
    let values = |doc: &document::Document| {
        [ha, hb].map(|h| {
            let a = PidAuthor::load(doc, h).unwrap();
            let document::EntityType::Insert(ins) = doc.get_entity(h).unwrap() else {
                panic!("missing instance")
            };
            (a, crate::pid::symbols::placed_ports(doc, ins))
        })
    };
    let original = values(doc(&app));
    assert_ne!(original[0].0.tag, original[1].0.tag);
    assert_ne!(original[0].0.props, original[1].0.props);
    let original_geometry = doc(&app).entities_in_block(&block).count();
    send(&mut app, M::EditCustomSymbol(block.clone()));
    send(
        &mut app,
        M::DraftPresetChanged(ShapePreset::InstrumentBubble),
    );
    send(&mut app, M::SaveCustomSymbol);
    assert!(app.pid_shell.assets_studio.editor_error.is_none());
    assert_eq!(values(doc(&app)), original);
    let new_geometry = doc(&app).entities_in_block(&block).count();
    assert_ne!(original_geometry, new_geometry);
    let _ = app.update(AppMessage::Undo);
    assert_eq!(values(doc(&app)), original);
    assert_eq!(
        doc(&app).entities_in_block(&block).count(),
        original_geometry
    );
    let _ = app.update(AppMessage::Redo);
    assert_eq!(values(doc(&app)), original);
    assert_eq!(doc(&app).entities_in_block(&block).count(), new_geometry);
    let tmp = std::env::temp_dir().join(format!("e01-exceptions-{}.dwg", std::process::id()));
    crate::io::save(doc(&app), &tmp).unwrap();
    let reopened = crate::io::load_file(&tmp).unwrap();
    assert_eq!(values(&reopened), original);
    assert_eq!(reopened.entities_in_block(&block).count(), new_geometry);
    std::fs::remove_file(tmp).unwrap();
}

#[test]
#[ignore = "requires a new non-system test output directory"]
fn e01_write_rebind_target_and_exception_samples() {
    use super::super::assets_studio::{self, Message as M, ShapePreset};
    let _guard = crate::headless_ui_lock();
    let dir = std::path::PathBuf::from(std::env::var_os("E01_TEST_OUTPUT").unwrap());
    let mut app = launched(false);
    template(&mut app, "E01-C");
    e01_pipe(&mut app, Tool::Pipe, &[[20., 90., 0.], [220., 90., 0.]]);
    e01_pipe(
        &mut app,
        Tool::Connector(ConnectorKind::parse("pipe_in").unwrap()),
        &[[20., 90., 0.]],
    );
    assert_eq!(TopologyTable::load(doc(&app)).connectors.len(), 1);
    crate::io::save(doc(&app), &dir.join("C.dwg")).unwrap();
    template(&mut app, "E01-EXCEPT");
    let send = |app: &mut OpenCADStudio, m| {
        let _ = assets_studio::update(app, m);
    };
    send(&mut app, M::OpenNewSymbol);
    send(&mut app, M::DraftNameChanged("E01 隔热对照".into()));
    send(&mut app, M::DraftCategoryChanged("valve".into()));
    send(
        &mut app,
        M::DraftPresetChanged(ShapePreset::JacketedBallValve),
    );
    send(&mut app, M::ToggleDraftTwoPorts(true));
    send(&mut app, M::SaveCustomSymbol);
    let block = app.pid_shell.assets_studio.selected_symbol.clone().unwrap();
    for (x, attr) in [(180., "保温"), (500., "不保温")] {
        run(&mut app, &format!("PIDINSERT {block}"));
        feed(&mut app, &[[x, 280., 0.]]);
        let h = last_symbol(&app);
        select(&mut app, h);
        send_editor(
            &mut app,
            editor::Message::FieldInput {
                handle: h,
                field: "pid_props_绝热等级".into(),
                text: attr.into(),
            },
        );
        send_editor(&mut app, editor::Message::FieldSubmit);
    }
    crate::io::save(doc(&app), &dir.join("before.dwg")).unwrap();
    send(&mut app, M::EditCustomSymbol(block.clone()));
    send(
        &mut app,
        M::DraftPresetChanged(ShapePreset::InstrumentBubble),
    );
    send(&mut app, M::SaveCustomSymbol);
    assert!(app.pid_shell.assets_studio.editor_error.is_none());
    crate::io::save(doc(&app), &dir.join("after.dwg")).unwrap();
}

#[test]
fn e01_readonly_pipe_tool_explains_why_and_cannot_start_a_command() {
    use iced_test::core::{mouse, renderer, shell, window as core_window};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    use std::time::Duration;
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false);
    template(&mut app, "E01-LOCKED");
    app.read_only = true;
    for _ in 0..2 {
        let before = drawing(&app);
        let parts = drawn(&app);
        let point = at(&parts, "tool:pipe").center();
        assert!(press(&app, point).is_empty());
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        assert_eq!(drawing(&app), before);
        let mut renderer = headless();
        let el = editor::tool_button(
            &app,
            Tool::Pipe,
            "管线".into(),
            include_bytes!("../../../../assets/icons/line.svg"),
            None,
            false,
        );
        let size = Size::new(620., 160.);
        let mut ui = UserInterface::build(
            iced::widget::container(el)
                .center_x(iced::Fill)
                .center_y(iced::Fill),
            size,
            Cache::default(),
            &mut renderer,
        );
        let at = Point::new(310., 80.);
        let cursor = mouse::Cursor::Available(at);
        let mut messages = Vec::new();
        let start = iced::time::Instant::now();
        let (state, _) = ui.update(
            &core_window::Headless,
            &shell::Waker::noop(),
            &[iced::Event::Mouse(mouse::Event::CursorMoved {
                position: at,
            })],
            cursor,
            &mut renderer,
            &mut messages,
        );
        let iced_test::runtime::user_interface::State::Updated {
            redraw_request: core_window::RedrawRequest::At(deadline),
            ..
        } = state
        else {
            panic!("no tooltip deadline")
        };
        let delay = Duration::from_millis(400);
        assert!(deadline >= start + delay && deadline <= iced::time::Instant::now() + delay);
        let mut capture = |cursor| {
            for _ in 0..2 {
                let _ = ui.update(
                    &core_window::Headless,
                    &shell::Waker::noop(),
                    &[iced::Event::Window(iced::window::Event::RedrawRequested(
                        iced::time::Instant::now(),
                    ))],
                    cursor,
                    &mut renderer,
                    &mut Vec::new(),
                );
            }
            ui.draw(
                &mut renderer,
                &app.active_theme,
                &renderer::Style::default(),
                cursor,
            );
            use iced_test::core::renderer::Headless;
            renderer.screenshot(Size::new(620, 160), 1.0, iced::Color::BLACK)
        };
        let closed = capture(cursor);
        std::thread::sleep(
            deadline.saturating_duration_since(iced::time::Instant::now())
                + Duration::from_millis(8),
        );
        let shown = capture(cursor);
        assert!(closed != shown);
        assert!(closed == capture(mouse::Cursor::Unavailable));
        drop(ui);
        let _ = app.update(AppMessage::PidShell(Message::ToggleTheme));
    }
}

#[test]
fn e01_pending_peer_is_not_shown_as_paired() {
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false);
    let [(a, ha), (b, hb)] = sheet_pair(&mut app);
    let check = |app: &OpenCADStudio, h, paired| {
        let author = PidAuthor::load(doc(app), h).unwrap();
        let info = super::super::collab_ui::inspect_connector(app, doc(app), h, &author).unwrap();
        let badges = super::super::collab_ui::canvas_connector_badges(app);
        assert_eq!(badges.len(), 1);
        assert_eq!(editor::flow::peer(app, app.active_tab, h).is_some(), paired);
        assert_eq!(info.paired, paired, "inspector disagrees with traversal");
        assert_eq!(badges[0].paired, paired, "badge disagrees with traversal");
        assert!(!badges[0].label.contains("e01:"));
        if !paired && info.target_drawing.is_some() {
            assert!(badges[0].label.contains("待核"));
            assert!(info.unpaired_reason.is_some());
        }
    };
    check(&app, hb, false);
    editor::flow::bind(&mut app, hb, "E01-A").unwrap();
    check(&app, hb, true);
    editor::flow::bind(&mut app, hb, "").unwrap();
    let _ = app.update(AppMessage::TabSwitch(a));
    check(&app, ha, false);
    let _ = app.update(AppMessage::TabSwitch(b));
    let _ = app.update(AppMessage::Undo);
    let _ = app.update(AppMessage::TabSwitch(a));
    check(&app, ha, true);
}

#[test]
fn e01_backspace_reanchors_the_unfinished_route() {
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false);
    template(&mut app, "E01-BACK");
    run(&mut app, "PIDPIPE");
    let i = app.active_tab;
    let a = glam::DVec3::new(20., 40., 0.);
    let b = glam::DVec3::new(110., 40., 0.);
    for p in [a, b] {
        app.last_point = Some(p);
        let task = app.feed_command(crate::command::StepInput::Point(p));
        app.drive_headless_task(task).unwrap();
    }
    let preview = app.tabs[i]
        .active_cmd
        .as_mut()
        .unwrap()
        .on_preview_wires(glam::DVec3::new(110., 120., 0.));
    assert_eq!(
        preview[0].points,
        [[20., 40., 0.], [110., 40., 0.], [110., 120., 0.]]
    );
    for expected in [Some(a), None] {
        let task = app.update(AppMessage::CommandBackspace);
        app.drive_headless_task(task).unwrap();
        assert_eq!(app.last_point, expected);
        assert_eq!(
            app.tabs[i].active_cmd.as_ref().unwrap().resolved_anchor(),
            expected
        );
    }
    assert!(app.tabs[i].history.undo_stack.is_empty());
    feed(&mut app, &[[60., 20., 0.], [60., 130., 0.]]);
    let table = TopologyTable::load(doc(&app));
    assert_eq!(table.pipe_segments.len(), 1);
    assert_eq!(table.pipe_segments[0].start.point, [60., 20.]);
    assert_eq!(app.tabs[i].history.undo_stack.len(), 1);
}

#[test]
fn e01_canvas_snaps_within_pixels_and_keeps_crossings_separate() {
    use editor::drafting;
    use glam::DVec3;
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false);
    template(&mut app, "E01-SNAP");
    let i = app.active_tab;
    let bounds = Rectangle::with_size(Size::new(800., 600.));
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800., 600.);
    app.snapper.snap_enabled = true;
    let screen = |app: &OpenCADStudio, p: DVec3| {
        let q = app.tabs[i]
            .scene
            .camera
            .borrow()
            .project(p, bounds)
            .unwrap();
        Point::new(q.x, q.y)
    };
    e01_pipe(&mut app, Tool::Pipe, &[[20., 100., 0.], [280., 100., 0.]]);
    run(&mut app, "PIDFITTING gate_valve");
    let at = screen(&app, DVec3::new(150., 100., 0.));
    let cursor = Point::new(at.x, at.y + 2.);
    let hit = drafting::snap(&app, i, cursor, bounds).unwrap();
    assert_eq!(hit.world.y, 100.);
    app.snapper.snap_enabled = false;
    assert!(drafting::snap(&app, i, cursor, bounds).is_none());
    app.snapper.snap_enabled = true;
    let _ = app.update(AppMessage::CommandEscape);
    e01_pipe(&mut app, Tool::Pipe, &[[150., 16., 0.], [150., 220., 0.]]);
    run(&mut app, "PIDFITTING gate_valve");
    assert!(drafting::snap(&app, i, at, bounds).is_none());
    let _ = app.update(AppMessage::CommandEscape);
    assert!(drafting::overlay(&app).is_some());
    let _ = app.update(AppMessage::Undo);
    assert!(drafting::overlay(&app).is_none());
    let _ = app.update(AppMessage::Redo);
    assert!(drafting::overlay(&app).is_some());
    let table = TopologyTable::load(doc(&app));
    assert_eq!(table.pipe_segments.len(), 2);
    assert!(table.fittings.is_empty());
    let dir = std::env::temp_dir().join(format!("e01-cross-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cross.dwg");
    crate::io::save(doc(&app), &path).unwrap();
    let task = app.update(AppMessage::OpenRecent(path.clone()));
    app.drive_headless_task(task).unwrap();
    app.tabs[app.active_tab]
        .scene
        .selection
        .borrow_mut()
        .view
        .vp_size = (800., 600.);
    assert_eq!(TopologyTable::load(doc(&app)), table);
    let _ = app.run_command_line("ZOOM E");
    let current = &app.tabs[app.active_tab];
    let projected = current
        .scene
        .camera
        .borrow()
        .project(DVec3::new(150., 100., 0.), bounds)
        .unwrap();
    assert!(
        bounds.contains(Point::new(projected.x, projected.y)),
        "fit must show the crossing at {projected:?}"
    );
    assert!(
        drafting::overlay(&app).is_some(),
        "reopened sheet at {projected:?}, layout {}, viewport {:?}, standard {}",
        current.scene.current_layout,
        current.scene.selection.borrow().view.vp_size,
        editor::flow::standard(&app, app.active_tab)
    );
    drop(app);
    std::fs::remove_file(path).unwrap();
    let _ = std::fs::remove_dir(dir);
}

#[test]
fn e01_canvas_snap_reads_placed_ports_and_ignores_occupied_ends() {
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false);
    template(&mut app, "E01-PORT");
    run(&mut app, "PIDINSERT vessel");
    feed(&mut app, &[[180., 160., 0.]]);
    let h = last_symbol(&app);
    let document::EntityType::Insert(insert) = doc(&app).get_entity(h).unwrap() else {
        panic!()
    };
    let (x, y) = crate::pid::symbols::placed_ports(doc(&app), insert)[0];
    let pt = glam::DVec3::new(x, y, 0.);
    let i = app.active_tab;
    let bounds = Rectangle::with_size(Size::new(1600., 1000.));
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600., 1000.);
    let cursor = app.tabs[i]
        .scene
        .camera
        .borrow()
        .project(pt, bounds)
        .unwrap();
    let cursor = Point::new(cursor.x + 1., cursor.y);
    app.snapper.snap_enabled = true;
    app.snapper.osnap_radius_px = 3.;
    run(&mut app, "PIDPIPE");
    let hit = editor::drafting::snap(&app, i, cursor, bounds).unwrap();
    assert_eq!(hit.source_handle(), Some(h));
    assert_eq!(hit.world, pt);
    feed(&mut app, &[pt.to_array(), [x + 90., y, 0.]]);
    run(&mut app, "PIDPIPE");
    assert!(editor::drafting::snap(&app, i, cursor, bounds).is_none());
}

#[test]
fn e01_export_checks_marker_ownership_on_both_sides_of_a_branch() {
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false);
    let [(a, _), (b, hb)] = sheet_pair(&mut app);
    editor::flow::bind(&mut app, hb, "E01-A").unwrap();
    let report = |doc: &document::Document| {
        let saved = crate::io::pid_convert::promote::save_author_document_to_dual(
            doc,
            "E01-test",
            &Default::default(),
        )
        .unwrap();
        serde_json::to_value(&saved.report).unwrap()
    };
    for i in [a, b] {
        let _ = app.update(AppMessage::TabSwitch(i));
        e01_pipe(&mut app, Tool::Branch, &[[105., 80., 0.], [105., 200., 0.]]);
        let original = TopologyTable::load(doc(&app));
        let observed = report(doc(&app));
        let ends = &observed["pipe_network_census"]["dead_end_attribution"];
        assert_eq!(ends["snapped_to_offpage"], 1);
        assert_eq!(ends["snapped_to_tee"], 3);
        assert_eq!(ends["open_free_end"], 2);
        assert_eq!(observed["offpage_connectors"][0]["line_label"], "L-1001");
        assert_eq!(TopologyTable::load(doc(&app)), original);
        let mut bad = doc(&app).clone();
        let h = crate::pid::topology::parse_handle(&original.connectors[0].handle).unwrap();
        let mut marker = PidAuthor::load(&bad, h).unwrap();
        marker.owner = original.pipe_segments[1].handle.clone();
        marker.store(&mut bad, h);
        let unbound = report(&bad);
        assert_eq!(
            unbound["pipe_network_census"]["dead_end_attribution"]["snapped_to_offpage"],
            0
        );
        assert!(unbound["offpage_connectors"][0]["line_label"].is_null());
        let mut duplicate = original.clone();
        duplicate.connectors.push(original.connectors[0].clone());
        let mut bad = doc(&app).clone();
        duplicate.store(&mut bad);
        assert_eq!(
            report(&bad)["pipe_network_census"]["dead_end_attribution"]["snapped_to_offpage"],
            0
        );
    }
}
