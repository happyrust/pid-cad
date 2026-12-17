fn qa182_ack_software_notice(app: &mut OpenCADStudio) {
    if app.active_modal == Some(crate::app::ModalKind::GpuWarning) {
        println!("Acknowledging the software renderer notice for this test window only.");
        let _ = app.update(AppMessage::CloseModal);
    }
}
fn qa182_open_browse_fixture(app: &mut OpenCADStudio, path: &std::path::Path) {
    // The direct byte loader is DWG/DXF only. Use the app's path-based PID reader.
    let document = crate::io::load_file(path).expect("read PID by path");
    assert!(document.entities().count() > 0, "fixture cannot be empty");
    put_in_front(app, document);
    let i = app.active_tab;
    app.tabs[i].current_path = Some(path.to_owned());
    app.tabs[i].tab_title = path.file_name().unwrap().to_string_lossy().into_owned();
    app.tabs[i].is_start = false;
    println!(
        "{} opened as {} entities",
        path.file_name().unwrap().to_string_lossy(),
        doc(app).entities().count()
    );
}
// Executed against the app's real Iced view and update, never a mocked UI.
fn qa182_shot(app: &OpenCADStudio, name: &str) {
    use iced_test::core::renderer::Headless as _;
    use iced_test::core::{mouse, renderer, shell, window as core_window};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    let mut renderer = headless();
    let mut ui = UserInterface::build(app.view_main(), WINDOW, Cache::default(), &mut renderer);
    let _ = ui.update(
        &core_window::Headless,
        &shell::Waker::noop(),
        &[iced::Event::Window(iced::window::Event::RedrawRequested(
            iced::time::Instant::now(),
        ))],
        mouse::Cursor::Unavailable,
        &mut renderer,
        &mut Vec::new(),
    );
    ui.draw(
        &mut renderer,
        &app.active_theme,
        &renderer::Style {
            text_color: iced::Color::BLACK,
        },
        mouse::Cursor::Unavailable,
    );
    let rgba = renderer.screenshot(
        Size::new(WINDOW.width as u32, WINDOW.height as u32),
        1.0,
        iced::Color::BLACK,
    );
    assert!(rgba.chunks_exact(4).any(|p| p[0] != p[2]), "blank frame");
    if let Some(dir) = std::env::var_os("QA182_SHOTS") {
        image::RgbaImage::from_raw(WINDOW.width as u32, WINDOW.height as u32, rgba)
            .unwrap()
            .save(std::path::PathBuf::from(dir).join(format!("{name}.png")))
            .unwrap();
    }
}
fn qa182_app() -> OpenCADStudio {
    let mut app = launched(false);
    run(&mut app, "PIDSCREEN editor");
    qa182_ack_software_notice(&mut app);
    assert_eq!(app.pid_shell.current(), Some(PidScreen::Editor));
    app
}
fn qa182_send(app: &mut OpenCADStudio, msg: editor::Message) {
    let task = app.update(AppMessage::PidShell(Message::Editor(msg)));
    app.drive_headless_task(task).unwrap();
}
fn qa182_setup(app: &mut OpenCADStudio, tag: &str) -> (u64, document::Handle) {
    run(app, "PIDINSERT vessel");
    feed(app, &[[80., 150., 0.]]);
    let h = last_symbol(app);
    select(app, h);
    qa182_send(
        app,
        editor::Message::FieldInput {
            handle: h,
            field: "pid_tag".to_string(),
            text: tag.to_string(),
        },
    );
    qa182_send(app, editor::Message::FieldSubmit);
    assert_eq!(PidAuthor::load(doc(app), h).unwrap().tag, tag);
    run(app, "ZOOM EXTENTS");
    (app.tabs[app.active_tab].id, h)
}
fn qa182_tab(app: &mut OpenCADStudio, id: u64) {
    qa182_ack_software_notice(app);
    let p = at(&drawn(app), &format!("tab:{id}")).center();
    let sent = click(app, p);
    println!("ICED click {:?} -> {:?}", p, sent);
    assert!(sent.iter().any(|s| s.starts_with("TabSwitch(")), "{sent:?}");
    assert_eq!(app.tabs[app.active_tab].id, id);
}
fn qa182_new(app: &mut OpenCADStudio) {
    let task = app.update(AppMessage::TabNew);
    app.drive_headless_task(task).unwrap();
}
fn qa182_tag(app: &OpenCADStudio, tag: &str) {
    let result = editor::inspected(app);
    println!("expected={tag} Inspector={result:?}");
    assert!(matches!(result,Inspected::Object(ref obj) if obj.tag==tag));
    let p = drawn(app);
    let r = at(&p, "field:pid_tag");
    assert!(r.width > 2. && r.height > 2. && r.x >= 0. && r.x + r.width <= WINDOW.width);
}
#[test]
fn qa182_workspace_frames() {
    let _one = crate::headless_ui_lock();
    let mut app = launched(false);
    let _ = app.update(AppMessage::PidShell(Message::SwitchWorkspace(
        PidWorkspace::Convert,
    )));
    assert_eq!(app.pid_shell.current(), Some(PidScreen::BatchConvert));
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "01-convert");
    let _ = app.update(AppMessage::PidShell(Message::SwitchWorkspace(
        PidWorkspace::Edit,
    )));
    assert_eq!(app.pid_shell.current(), Some(PidScreen::Editor));
    let before = app.pid_shell.theme;
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "02-edit");
    let _ = app.update(AppMessage::PidShell(Message::ToggleTheme));
    assert_ne!(app.pid_shell.theme, before);
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "03-edit-theme");
    let _ = app.update(AppMessage::PidShell(Message::SwitchWorkspace(
        PidWorkspace::Convert,
    )));
    assert_eq!(app.pid_shell.current(), Some(PidScreen::BatchConvert));
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "04-convert-theme");
}
#[test]
fn qa182_tab_mouse_and_inspector() {
    let _one = crate::headless_ui_lock();
    let mut app = qa182_app();
    let (a, _) = qa182_setup(&mut app, "V-8101");
    let pose_a = qa182_pose(&app);
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "05-a");
    qa182_tag(&app, "V-8101");
    qa182_new(&mut app);
    let (b, _) = qa182_setup(&mut app, "V-8202");
    run(&mut app, "ZOOM OUT");
    let pose_b = qa182_pose(&app);
    assert_ne!(pose_a, pose_b);
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "06-b");
    qa182_tag(&app, "V-8202");
    for (id, tag, shot) in [(a, "V-8101", "07-back-a"), (b, "V-8202", "08-back-b")] {
        qa182_tab(&mut app, id);
        qa182_ack_software_notice(&mut app);
        qa182_shot(&app, shot);
        qa182_tag(&app, tag);
        assert_eq!(qa182_pose(&app), if id == a { pose_a } else { pose_b });
    }
}
#[test]
fn qa182_editor_symbol_search_per_drawing() {
    let _one = crate::headless_ui_lock();
    let mut app = qa182_app();
    let a = app.tabs[app.active_tab].id;
    qa182_send(
        &mut app,
        editor::Message::SymbolQueryChanged("阀".to_owned()),
    );
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "09-filter-A");
    qa182_new(&mut app);
    let b = app.tabs[app.active_tab].id;
    println!(
        "B before own search {:?}",
        app.pid_shell.editor.symbol_query
    );
    qa182_send(
        &mut app,
        editor::Message::SymbolQueryChanged("泵".to_owned()),
    );
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "10-filter-B");
    qa182_tab(&mut app, a);
    let observed_a = app.pid_shell.editor.symbol_query.clone();
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "11-filter-A-return");
    qa182_tab(&mut app, b);
    let observed_b = app.pid_shell.editor.symbol_query.clone();
    println!("search after return: A={observed_a} B={observed_b}");
    assert_eq!((observed_a.as_str(), observed_b.as_str()), ("阀", "泵"));
}
#[test]
fn qa182_do_not_send_pending_edit_to_other_drawings_equal_handle() {
    let _one = crate::headless_ui_lock();
    let mut app = qa182_app();
    let (a, ha) = qa182_setup(&mut app, "V-8101");
    qa182_new(&mut app);
    let (b, hb) = qa182_setup(&mut app, "V-8202");
    println!("A={a}:{ha:?} B={b}:{hb:?}");
    assert_eq!(ha, hb, "setup should produce colliding local handles");
    qa182_tab(&mut app, a);
    qa182_send(
        &mut app,
        editor::Message::FieldInput {
            handle: ha,
            field: "pid_tag".to_string(),
            text: "V-8109".to_string(),
        },
    );
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "12-draft-A");
    qa182_tab(&mut app, b);
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "13-switch-B");
    qa182_send(&mut app, editor::Message::FieldSubmit);
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "14-submit-B");
    let b_tag = PidAuthor::load(doc(&app), hb).unwrap().tag;
    qa182_tab(&mut app, a);
    let a_tag = PidAuthor::load(doc(&app), ha).unwrap().tag;
    println!("stored after submit: A={a_tag} B={b_tag}");
    assert_eq!((a_tag.as_str(), b_tag.as_str()), ("V-8101", "V-8202"));
}
#[test]
fn qa182_edit_save_reopen() {
    let _one = crate::headless_ui_lock();
    let mut app = qa182_app();
    let (_, h) = qa182_setup(&mut app, "V-8101");
    qa182_send(
        &mut app,
        editor::Message::FieldInput {
            handle: h,
            field: "pid_props_设计压力".to_string(),
            text: "1.6MPa".to_string(),
        },
    );
    qa182_send(&mut app, editor::Message::FieldSubmit);
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "15-before-save");
    let base = std::env::temp_dir().join(format!("qa182-{}-fixture", std::process::id()));
    std::fs::create_dir(&base).unwrap();
    for ext in ["dxf", "dwg"] {
        let path = base.join(format!("test-{ext}.{ext}"));
        let r = app.automation_op(&json!({"op":"save","path":path}).to_string());
        println!("save {ext}: {r:?}");
        assert!(path.is_file());
        let mut cold = qa182_app();
        let r = cold.automation_op(&json!({"op":"open","path":path}).to_string());
        println!("open {ext}: {r:?}");
        let hh = last_symbol(&cold);
        assert_eq!(PidAuthor::load(doc(&cold), hh).unwrap().tag, "V-8101");
        select(&mut cold, hh);
        run(&mut cold, "ZOOM EXTENTS");
        qa182_ack_software_notice(&mut cold);
        qa182_shot(&cold, &format!("16-reopened-{ext}"));
        qa182_tag(&cold, "V-8101");
        assert!(
            matches!(editor::inspected(&cold),Inspected::Object(obj) if obj.fields.contains(&("设计压力".to_owned(),"1.6MPa".to_owned())))
        );
    }
}

fn qa182_review(app: &mut OpenCADStudio, msg: review::Message) {
    let task = app.update(AppMessage::PidShell(Message::Review(msg)));
    app.drive_headless_task(task).unwrap();
}
#[test]
fn qa182_reviewer_no_cross_tab_title() {
    let _one = crate::headless_ui_lock();
    let mut app = qa182_app();
    let a = app.tabs[app.active_tab].id;
    qa182_new(&mut app);
    let b = app.tabs[app.active_tab].id;
    qa182_tab(&mut app, a);
    assert!(app.show_pid_screen(PidScreen::Review));
    qa182_review(
        &mut app,
        review::Message::TitleBlockInput {
            field: "drawing_number".to_owned(),
            text: "QA-A-DRAFT".to_owned(),
        },
    );
    let i = app.tabs.iter().position(|t| t.id == b).unwrap();
    let _ = app.update(AppMessage::TabSwitch(i));
    assert_eq!(app.tabs[app.active_tab].id, b);
    qa182_review(&mut app, review::Message::TitleBlockSubmit);
    let leaked = review::read_title_block_override(doc(&app)).drawing_number;
    assert_ne!(leaked, "QA-A-DRAFT", "draft from A must not reach B");
    qa182_review(
        &mut app,
        review::Message::TitleBlockInput {
            field: "drawing_number".to_owned(),
            text: "QA-B".to_owned(),
        },
    );
    qa182_review(&mut app, review::Message::TitleBlockSubmit);
    assert_eq!(
        review::read_title_block_override(doc(&app)).drawing_number,
        "QA-B"
    );
}
#[test]
fn qa182_reviewer_no_cross_tab_field() {
    let _one = crate::headless_ui_lock();
    let mut app = qa182_app();
    let (a, ha) = qa182_setup(&mut app, "V-8101");
    qa182_new(&mut app);
    let (b, hb) = qa182_setup(&mut app, "V-8202");
    assert_eq!(ha, hb);
    qa182_tab(&mut app, a);
    assert!(app.show_pid_screen(PidScreen::Review));
    qa182_review(
        &mut app,
        review::Message::FieldInput {
            handle: ha,
            field: "pid_tag".to_owned(),
            text: "V-8109".to_owned(),
        },
    );
    let i = app.tabs.iter().position(|t| t.id == b).unwrap();
    let _ = app.update(AppMessage::TabSwitch(i));
    assert_eq!(app.tabs[app.active_tab].id, b);
    qa182_review(&mut app, review::Message::FieldSubmit);
    assert_eq!(PidAuthor::load(doc(&app), hb).unwrap().tag, "V-8202");
    qa182_review(
        &mut app,
        review::Message::FieldInput {
            handle: hb,
            field: "pid_tag".to_owned(),
            text: "V-8299".to_owned(),
        },
    );
    qa182_review(&mut app, review::Message::FieldSubmit);
    assert_eq!(PidAuthor::load(doc(&app), hb).unwrap().tag, "V-8299");
}
fn qa182_s07(app: &mut OpenCADStudio, msg: sppid_files::Message) {
    let task = app.update(AppMessage::PidShell(Message::SppidFiles(msg)));
    app.drive_headless_task(task).unwrap();
}
fn qa182_pose(app: &OpenCADStudio) -> (glam::DVec3, f32) {
    let c = app.tabs[app.active_tab].scene.camera.borrow();
    (c.target, c.distance)
}
fn qa182_text_widgets(app: &OpenCADStudio) -> Vec<(String, iced::Rectangle)> {
    use iced_test::core::widget::{self, Id, Operation};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    struct Collect(Vec<(String, iced::Rectangle)>);
    impl Operation<()> for Collect {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
            operate(self);
        }
        fn text(&mut self, _id: Option<&Id>, bounds: iced::Rectangle, text: &str) {
            self.0.push((text.to_owned(), bounds));
        }
    }
    let mut rr = headless();
    let mut ui = UserInterface::build(app.view_main(), WINDOW, Cache::default(), &mut rr);
    let mut c = Collect(Vec::new());
    ui.operate(&rr, &mut widget::operation::black_box(&mut c));
    c.0
}
fn qa182_s07_click(app: &mut OpenCADStudio, which: usize, name: &str) {
    qa182_ack_software_notice(app);
    let widgets = qa182_text_widgets(app);
    for (_s, r) in widgets.iter().filter(|(s, _)| s == name) {
        let sent = told(&press(app, r.center()));
        if sent
            .iter()
            .any(|v| v.contains(&format!("SwitchOpenFile({which})")))
        {
            let triggered = click(app, r.center());
            println!("S07 Mouse {name} at {:?}: {triggered:?}", r.center());
            return;
        }
    }
    panic!(
        "No real S07 tab click for {name} {:?}",
        widgets
            .iter()
            .filter(|(s, _)| s.ends_with(".pid"))
            .collect::<Vec<_>>()
    );
}
#[test]
fn qa182_s07_two_drawing_filter_and_view() {
    use sppid_files::{Message as S, OutlineGroup as G};
    let _one = crate::headless_ui_lock();
    let mut app = qa182_app();
    let src = std::path::PathBuf::from(
        std::env::var_os("QA182_FIXTURES").expect("Set QA182_FIXTURES to the two synthetic files"),
    );
    let a = src.join("exploded.pid");
    let b = src.join("symbols.pid");
    assert!(a.is_file() && b.is_file());
    qa182_open_browse_fixture(&mut app, &a);
    let id_a = app.tabs[app.active_tab].id;
    qa182_new(&mut app);
    qa182_open_browse_fixture(&mut app, &b);
    let id_b = app.tabs[app.active_tab].id;
    assert!(app.show_pid_screen(PidScreen::SppidFiles));
    qa182_s07(&mut app, S::PickedPidFiles(vec![a.clone(), b.clone()]));
    assert_eq!(app.tabs[app.active_tab].id, id_a);
    qa182_s07(&mut app, S::SetOutlineGroup(G::Valve));
    qa182_s07(&mut app, S::OutlineQueryChanged("A-01".to_owned()));
    run(&mut app, "ZOOM EXTENTS");
    let pose_a = qa182_pose(&app);
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "17-s07-a");
    qa182_s07_click(&mut app, 1, "symbols.pid");
    assert_eq!(app.tabs[app.active_tab].id, id_b);
    assert_eq!(app.pid_shell.sppid_files.single.outline_query, "");
    qa182_s07(&mut app, S::SetOutlineGroup(G::Equipment));
    qa182_s07(&mut app, S::OutlineQueryChanged("B-02".to_owned()));
    run(&mut app, "ZOOM EXTENTS");
    run(&mut app, "ZOOM OUT");
    let pose_b = qa182_pose(&app);
    assert_ne!(pose_a, pose_b, "different viewports required");
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "18-s07-b");
    qa182_s07_click(&mut app, 0, "exploded.pid");
    assert_eq!(app.tabs[app.active_tab].id, id_a);
    assert_eq!(qa182_pose(&app), pose_a);
    let s = &app.pid_shell.sppid_files.single;
    assert_eq!(s.pid_path.as_ref(), Some(&a));
    assert_eq!(s.xml_path.as_ref(), Some(&src.join("exploded_Data.xml")));
    let state_a = (s.outline_group, s.outline_query.clone());
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "19-s07-back-a");
    qa182_s07_click(&mut app, 1, "symbols.pid");
    assert_eq!(app.tabs[app.active_tab].id, id_b);
    assert_eq!(qa182_pose(&app), pose_b);
    let s = &app.pid_shell.sppid_files.single;
    assert_eq!(s.pid_path.as_ref(), Some(&b));
    assert_eq!(s.xml_path.as_ref(), Some(&src.join("symbols_Data.xml")));
    let state_b = (s.outline_group, s.outline_query.clone());
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "20-s07-back-b");
    println!("S07 after return: {state_a:?}, {state_b:?}; poses A={pose_a:?}, B={pose_b:?}");
    assert_eq!(
        (state_a, state_b),
        (
            (G::Valve, "A-01".to_owned()),
            (G::Equipment, "B-02".to_owned())
        )
    );
}
fn qa182_shell_click(app: &mut OpenCADStudio, part: &str, msg: &str) {
    qa182_ack_software_notice(app);
    let r = drawn(app)[&format!("PID_CHROME:{part}")];
    let sent = click(app, r.center());
    println!("Iced click {part} at {:?}: {sent:?}", r.center());
    assert!(sent.iter().any(|s| s.contains(msg)));
}
#[test]
fn qa182_real_shell_pointers() {
    let _one = crate::headless_ui_lock();
    let mut app = launched(false);
    qa182_shell_click(&mut app, "ws:convert", "SwitchWorkspace(Convert)");
    assert_eq!(app.pid_shell.current(), Some(PidScreen::BatchConvert));
    qa182_shell_click(&mut app, "ws:edit", "SwitchWorkspace(Edit)");
    assert_eq!(app.pid_shell.current(), Some(PidScreen::Editor));
    let old = app.pid_shell.theme;
    qa182_shell_click(&mut app, "theme", "ToggleTheme");
    assert_ne!(app.pid_shell.theme, old);
    qa182_shell_click(&mut app, "ws:convert", "SwitchWorkspace(Convert)");
    assert_eq!(app.pid_shell.current(), Some(PidScreen::BatchConvert));
    qa182_shell_click(&mut app, "theme", "ToggleTheme");
    assert_eq!(app.pid_shell.theme, old);
}
#[test]
fn qa182_real_canvas_click() {
    let _one = crate::headless_ui_lock();
    let mut app = qa182_app();
    put_in_front(
        &mut app,
        crate::io::pid::sheet_of_two_valves_a_note_and_a_pipe(),
    );
    let i = app.active_tab;
    let view = drawn(&app)[crate::app::view::VIEWPORT_CAPTURE_BOUNDS_ID];
    println!("viewport = {view:?}");
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (view.width, view.height);
    app.tabs[i].scene.camera.borrow_mut().fit_to_bounds_f64(
        glam::DVec3::new(40., 40., 0.),
        glam::DVec3::new(240., 190., 0.),
        view.width / view.height,
    );
    for (x, y, expected) in [(85., 100., 100.), (155., 100., 170.)] {
        let _ = app.update(AppMessage::CommandEscape);
        let scene = &app.tabs[i].scene;
        let tile = scene.active_model_tile_bounds(view.width, view.height);
        let local = scene
            .camera
            .borrow()
            .project(
                glam::DVec3::new(x, y, 0.),
                Rectangle {
                    x: 0.,
                    y: 0.,
                    width: tile.width,
                    height: tile.height,
                },
            )
            .unwrap();
        let p = Point::new(view.x + tile.x + local.x, view.y + tile.y + local.y);
        app.move_pass_due = None;
        app.last_vp_click_time = None;
        let sent = click(&mut app, p);
        let found = app.tabs[i].scene.selected_handles_in_order();
        let wanted = reference(&app, VALVE, (expected, 100.));
        println!("Iced canvas pointer {p:?} => {sent:?}, selected={found:?}, want={wanted:?}");
        assert!(sent
            .iter()
            .any(|s| s.contains("ViewportLeftPressAt") || s.contains("PanePressAt(")));
        assert_eq!(found.as_slice(), &[wanted]);
        assert!(matches!(editor::inspected(&app), Inspected::Symbol(_)));
        qa182_ack_software_notice(&mut app);
        qa182_shot(&app, &format!("21-click-valve-{expected}"));
    }
}
fn qa182_real_field(app: &mut OpenCADStudio, row: &str, value: &str) {
    qa182_ack_software_notice(app);
    use iced::keyboard::{
        self,
        key::{Code, Named, Physical},
        Key, Modifiers,
    };
    use iced_test::core::{mouse, shell, window as win};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    let p = at(&drawn(app), &format!("field:{row}")).center();
    let mut events = vec![
        iced::Event::Mouse(mouse::Event::CursorMoved { position: p }),
        iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ];
    for c in value.chars().map(Some).chain(std::iter::once(None)) {
        let key = match c {
            Some(k) => Key::Character(k.to_string().into()),
            None => Key::Named(Named::Enter),
        };
        let code = match c {
            Some('1') => Code::Digit1,
            Some('.') => Code::Period,
            Some('6') => Code::Digit6,
            Some('M') => Code::KeyM,
            Some('P') => Code::KeyP,
            Some('a') => Code::KeyA,
            None => Code::Enter,
            _ => panic!("unsupported key"),
        };
        events.push(iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: Physical::Code(code),
            location: keyboard::Location::Standard,
            modifiers: Modifiers::empty(),
            text: c.map(|s| s.to_string().into()),
            repeat: false,
        }));
    }
    let mut renderer = headless();
    let mut cache = Cache::default();
    let mut messages = Vec::new();
    for ev in events {
        let mut result = Vec::new();
        let mut ui = UserInterface::build(app.view_main(), WINDOW, cache, &mut renderer);
        let _ = ui.update(
            &win::Headless,
            &shell::Waker::noop(),
            &[ev],
            mouse::Cursor::Available(p),
            &mut renderer,
            &mut result,
        );
        cache = ui.into_cache();
        messages.extend(told(&result));
        for m in result {
            let task = app.update(m);
            app.drive_headless_task(task).unwrap();
        }
    }
    println!("Iced field pointer {p:?} + keyboard: {messages:?}");
    assert!(messages.iter().any(|s| s.contains("FieldInput")));
    assert!(messages.iter().any(|s| s.contains("FieldSubmit")));
}
#[test]
fn qa182_real_pressure_row_input() {
    let _one = crate::headless_ui_lock();
    let mut app = qa182_app();
    qa182_setup(&mut app, "V-8101");
    qa182_real_field(&mut app, "pid_props_设计压力", "1.6MPa");
    qa182_ack_software_notice(&mut app);
    qa182_shot(&app, "22-pressure-keyboard");
    assert!(
        matches!(editor::inspected(&app),Inspected::Object(obj) if obj.fields.contains(&("设计压力".to_owned(),"1.6MPa".to_owned())))
    );
}
