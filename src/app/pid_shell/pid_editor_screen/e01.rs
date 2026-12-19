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
