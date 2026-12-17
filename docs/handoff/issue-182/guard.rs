// Additional candidate-only checks for widget events issued before a tab switch.
#[test]
fn qa182_stale_input_after_roundtrip_and_neighbour_close() {
    let _one = crate::headless_ui_lock();
    let mut app = qa182_app();
    let (a, h) = qa182_setup(&mut app, "V-8101");
    let epoch = app.pid_shell.input_generation;
    let stale = |action| {
        AppMessage::PidShell(Message::DrawingInput {
            tab: a,
            generation: epoch,
            screen: PidScreen::Editor,
            action: Box::new(Message::Editor(action)),
        })
    };
    let late = stale(editor::Message::FieldInput {
        handle: h,
        field: "pid_tag".to_owned(),
        text: "V-8190".to_owned(),
    });
    qa182_new(&mut app);
    let neighbor = app.tabs[app.active_tab].id;
    qa182_tab(&mut app, a);
    assert_ne!(
        epoch, app.pid_shell.input_generation,
        "generation must retire even when the same tab returns"
    );
    let _ = app.update(late);
    qa182_send(&mut app, editor::Message::FieldSubmit);
    assert_eq!(PidAuthor::load(doc(&app), h).unwrap().tag, "V-8101");
    qa182_send(
        &mut app,
        editor::Message::FieldInput {
            handle: h,
            field: "pid_tag".to_owned(),
            text: "V-8123".to_owned(),
        },
    );
    let _ = app.update(stale(editor::Message::FieldSubmit));
    assert_eq!(
        PidAuthor::load(doc(&app), h).unwrap().tag,
        "V-8101",
        "the old submit must not accept a new draft"
    );
    let at = at(&drawn(&app), &format!("tab-close:{neighbor}")).center();
    println!(
        "close neighbouring empty drawing: {:?}",
        click(&mut app, at)
    );
    assert_eq!(app.tabs[app.active_tab].id, a);
    assert!(!app.tabs.iter().any(|t| t.id == neighbor));
    qa182_send(&mut app, editor::Message::FieldSubmit);
    assert_eq!(PidAuthor::load(doc(&app), h).unwrap().tag, "V-8123");
}

#[test]
fn qa182_previous_xml_result_does_not_retarget() {
    use sppid_files::Message as S;
    let _one = crate::headless_ui_lock();
    let mut app = qa182_app();
    let src = std::path::PathBuf::from(std::env::var_os("QA182_FIXTURES").unwrap());
    let a = src.join("exploded.pid");
    let b = src.join("symbols.pid");
    qa182_open_browse_fixture(&mut app, &a);
    let id_a = app.tabs[app.active_tab].id;
    qa182_new(&mut app);
    qa182_open_browse_fixture(&mut app, &b);
    assert!(app.show_pid_screen(PidScreen::SppidFiles));
    qa182_s07(&mut app, S::PickedPidFiles(vec![a, b]));
    assert_eq!(app.tabs[app.active_tab].id, id_a);
    let epoch = app.pid_shell.input_generation;
    let delayed = AppMessage::PidShell(Message::DrawingInput {
        tab: id_a,
        generation: epoch,
        screen: PidScreen::SppidFiles,
        action: Box::new(Message::SppidFiles(S::PickedXml(Some(
            src.join("stale-A.xml"),
        )))),
    });
    qa182_s07_click(&mut app, 1, "symbols.pid");
    let _ = app.update(delayed.clone());
    assert_eq!(
        app.pid_shell.sppid_files.single.xml_path,
        Some(src.join("symbols_Data.xml"))
    );
    qa182_s07_click(&mut app, 0, "exploded.pid");
    let _ = app.update(delayed);
    assert_eq!(
        app.pid_shell.sppid_files.single.xml_path,
        Some(src.join("exploded_Data.xml"))
    );
    let labels = qa182_text_widgets(&app);
    assert!(!labels.iter().any(|(s, _)| s.contains("属性全量对齐")));
    assert!(labels.iter().any(|(s, _)| s.contains("关联待核验")));
}

#[test]
fn qa182_pair_edit_save_reopen_by_button() {
    let _one = crate::headless_ui_lock();
    let base = std::env::temp_dir().join(format!("qa182-{}-manual", std::process::id()));
    std::fs::create_dir(&base).unwrap();
    for (ext, tag) in [("dxf", "V-8101"), ("dwg", "V-8202")] {
        let mut app = qa182_app();
        let (_, h) = qa182_setup(&mut app, tag);
        let path = base.join(format!("{tag}.{ext}"));
        let saved = app.automation_op(&json!({"op":"save","path":path}).to_string());
        assert_eq!(saved["ok"], true, "{saved}");
        assert!(path.is_file());
        let mut reopened = qa182_app();
        reopened.open_drawing_headless(&path).unwrap();
        let handle = last_symbol(&reopened);
        select(&mut reopened, handle);
        run(&mut reopened, "ZOOM EXTENTS");
        assert_eq!(PidAuthor::load(doc(&reopened), handle).unwrap().tag, tag);
        assert_eq!(
            reopened.tabs[reopened.active_tab].current_path.as_deref(),
            Some(path.as_path())
        );
        qa182_real_field(&mut reopened, "pid_props_设计压力", "1.6MPa");
        let p = at(&drawn(&reopened), "save").center();
        let click_result = click(&mut reopened, p);
        println!("save {tag} via {click_result:?}");
        assert!(click_result.iter().any(|s| s.contains("QSAVE")));
        assert!(!reopened.tabs[reopened.active_tab].dirty, "must be saved");
        drop(reopened);
        drop(app);
        let mut cold = qa182_app();
        cold.open_drawing_headless(&path).unwrap();
        let h2 = last_symbol(&cold);
        select(&mut cold, h2);
        run(&mut cold, "ZOOM EXTENTS");
        qa182_tag(&cold, tag);
        qa182_shot(&cold, &format!("23-readback-{ext}"));
        assert!(
            matches!(editor::inspected(&cold),Inspected::Object(obj) if obj.fields.contains(&("设计压力".to_owned(),"1.6MPa".to_owned())))
        );
    }
}
