//! Drawing-local input must not survive a change of document.
use super::*;

fn front(app: &mut OpenCADStudio, id: u64) {
    let i = app.tabs.iter().position(|t| t.id == id).unwrap();
    let _ = app.update(AppMessage::TabSwitch(i));
    assert_eq!(app.tabs[app.active_tab].id, id);
}

fn history(app: &OpenCADStudio) -> Vec<(u64, bool, usize, u64)> {
    app.tabs
        .iter()
        .map(|t| (t.id, t.dirty, t.history.undo_stack.len(), t.edit_revision))
        .collect()
}

fn give(app: &mut OpenCADStudio, action: Message) {
    let task = app.update(AppMessage::PidShell(action));
    app.drive_headless_task(task).unwrap();
}

fn vessel(app: &mut OpenCADStudio, tag: &str) -> (u64, document::Handle) {
    run(app, "PIDINSERT vessel");
    feed(app, &[[80., 150., 0.]]);
    let h = last_symbol(app);
    select(app, h);
    give(
        app,
        Message::Editor(editor::Message::FieldInput {
            handle: h,
            field: "pid_tag".into(),
            text: tag.into(),
        }),
    );
    give(app, Message::Editor(editor::Message::FieldSubmit));
    assert_eq!(PidAuthor::load(doc(app), h).unwrap().tag, tag);
    (app.tabs[app.active_tab].id, h)
}

fn new_tab(app: &mut OpenCADStudio) -> u64 {
    let task = app.update(AppMessage::TabNew);
    app.drive_headless_task(task).unwrap();
    app.tabs[app.active_tab].id
}

#[test]
fn title_enter_after_tab_switch_leaves_both_histories_untouched() {
    use review::Message as R;
    let _one = crate::headless_ui_lock();
    let mut app = launched(false);
    assert!(app.show_pid_screen(PidScreen::Editor));
    let a = app.tabs[app.active_tab].id;
    let b = new_tab(&mut app);
    front(&mut app, a);
    assert!(app.show_pid_screen(PidScreen::Review));
    let before = history(&app);
    give(
        &mut app,
        Message::Review(R::TitleBlockInput {
            field: "drawing_number".into(),
            text: "AUDIT-FROM-A".into(),
        }),
    );
    front(&mut app, b);
    give(&mut app, Message::Review(R::TitleBlockSubmit));
    assert_eq!(
        review::read_title_block_override(doc(&app)).drawing_number,
        ""
    );
    front(&mut app, a);
    give(&mut app, Message::Review(R::TitleBlockSubmit));
    assert_eq!(
        review::read_title_block_override(doc(&app)).drawing_number,
        ""
    );
    assert_eq!(history(&app), before);
    give(
        &mut app,
        Message::Review(R::TitleBlockInput {
            field: "drawing_number".into(),
            text: "QA-A".into(),
        }),
    );
    give(&mut app, Message::Review(R::TitleBlockSubmit));
    assert_eq!(
        review::read_title_block_override(doc(&app)).drawing_number,
        "QA-A"
    );
    assert_eq!(
        app.tabs[app.active_tab].history.undo_stack.len(),
        before[app.active_tab].2 + 1
    );
}

#[test]
fn same_handle_is_local_to_its_drawing() {
    let _one = crate::headless_ui_lock();
    let mut app = launched(false);
    assert!(app.show_pid_screen(PidScreen::Editor));
    let (a, h) = vessel(&mut app, "V-8101");
    new_tab(&mut app);
    let (b, hb) = vessel(&mut app, "V-8202");
    assert_eq!(h, hb);
    for screen in [PidScreen::Editor, PidScreen::Review] {
        front(&mut app, a);
        assert!(app.show_pid_screen(screen));
        let before = history(&app);
        let (input, submit) = if screen == PidScreen::Editor {
            (
                Message::Editor(editor::Message::FieldInput {
                    handle: h,
                    field: "pid_tag".into(),
                    text: "V-8109".into(),
                }),
                Message::Editor(editor::Message::FieldSubmit),
            )
        } else {
            (
                Message::Review(review::Message::FieldInput {
                    handle: h,
                    field: "pid_tag".into(),
                    text: "V-8109".into(),
                }),
                Message::Review(review::Message::FieldSubmit),
            )
        };
        give(&mut app, input);
        front(&mut app, b);
        give(&mut app, submit.clone());
        assert_eq!(PidAuthor::load(doc(&app), hb).unwrap().tag, "V-8202");
        front(&mut app, a);
        give(&mut app, submit);
        assert_eq!(PidAuthor::load(doc(&app), h).unwrap().tag, "V-8101");
        assert_eq!(history(&app), before);
    }
}

fn delayed(app: &OpenCADStudio, action: Message) -> Message {
    Message::DrawingInput {
        tab: app.tabs[app.active_tab].id,
        generation: app.pid_shell.input_generation,
        screen: app.pid_shell.current().unwrap(),
        action: Box::new(action),
    }
}

#[test]
fn retired_inputs_cannot_reach_returned_tab_or_new_draft() {
    use editor::Message as E;
    let _one = crate::headless_ui_lock();
    let mut app = launched(false);
    assert!(app.show_pid_screen(PidScreen::Editor));
    let left = app.tabs[app.active_tab].id;
    new_tab(&mut app);
    let (a, h) = vessel(&mut app, "V-8101");
    let input = |text: &str| {
        Message::Editor(E::FieldInput {
            handle: h,
            field: "pid_tag".into(),
            text: text.into(),
        })
    };
    let late = delayed(&app, input("V-8190"));
    let submit = delayed(&app, Message::Editor(E::FieldSubmit));
    let pick = delayed(&app, Message::Editor(E::SelectOutlineHandle(h)));
    let right = new_tab(&mut app);
    let before = history(&app);
    give(&mut app, pick.clone());
    assert!(app.tabs[app.active_tab]
        .scene
        .selected_handles_in_order()
        .is_empty());
    front(&mut app, a);
    give(&mut app, late);
    give(&mut app, Message::Editor(E::FieldSubmit));
    give(&mut app, input("V-8191"));
    give(&mut app, submit);
    assert_eq!(history(&app), before);
    assert_eq!(PidAuthor::load(doc(&app), h).unwrap().tag, "V-8101");
    for id in [left, right] {
        let p = at(&drawn(&app), &format!("tab-close:{id}")).center();
        click(&mut app, p);
        assert!(!app.tabs.iter().any(|t| t.id == id));
        assert_eq!(app.tabs[app.active_tab].id, a);
    }
    give(&mut app, Message::Editor(E::FieldSubmit));
    assert_eq!(PidAuthor::load(doc(&app), h).unwrap().tag, "V-8191");
    let _ = app.automation_op(r#"{"op":"select","clear":true}"#);
    give(&mut app, pick);
    assert_eq!(editor::inspected(&app), Inspected::Nothing);
}

#[test]
fn leaving_the_review_page_invalidates_even_a_return_to_the_same_document() {
    use review::Message as R;
    let _one = crate::headless_ui_lock();
    let mut app = launched(false);
    assert!(app.show_pid_screen(PidScreen::Review));
    let input = Message::Review(R::TitleBlockInput {
        field: "drawing_number".into(),
        text: "QA-OLD".into(),
    });
    let old = delayed(&app, input.clone());
    give(&mut app, input);
    let before = history(&app);
    assert!(app.show_pid_screen(PidScreen::Editor));
    assert!(app.show_pid_screen(PidScreen::Review));
    give(&mut app, old);
    give(&mut app, Message::Review(R::TitleBlockSubmit));
    assert_eq!(history(&app), before);
    assert_eq!(
        review::read_title_block_override(doc(&app)).drawing_number,
        ""
    );
}

#[test]
fn opening_in_a_blank_tab_retires_title_and_filters() {
    use review::Message as R;
    let _one = crate::headless_ui_lock();
    let mut app = launched(false);
    assert!(app.show_pid_screen(PidScreen::Review));
    let id = app.tabs[app.active_tab].id;
    give(
        &mut app,
        Message::Review(R::SetFacet(review::ReviewFacet::Low)),
    );
    let draft = Message::Review(R::TitleBlockInput {
        field: "drawing_number".into(),
        text: "REPLACED".into(),
    });
    let late = delayed(&app, draft.clone());
    give(&mut app, draft);
    let tmp = Scratch::new();
    let path = tmp.0.join("replacement.dxf");
    std::fs::write(
        &path,
        b"0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n5\n21\n5\n0\nENDSEC\n0\nEOF\n",
    )
    .unwrap();
    let t = app.update(AppMessage::OpenRecent(path.clone()));
    app.drive_headless_task(t).unwrap();
    assert_eq!(app.tabs[app.active_tab].current_path.as_ref(), Some(&path));
    assert_eq!(app.tabs[app.active_tab].id, id);
    assert_eq!(app.pid_shell.review.facet, review::ReviewFacet::All);
    let before = history(&app);
    give(&mut app, late);
    give(&mut app, Message::Review(R::TitleBlockSubmit));
    assert_eq!(history(&app), before);
}

use std::fs;
use std::path::PathBuf;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "AutoPID-drawing-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("test directory: {e}"),
            }
        }
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn keyboard_and_pointer_restore_drawing_filters_view_and_selection() {
    use editor::Message as E;
    let _one = crate::headless_ui_lock();
    let mut app = launched(false);
    let (a, h) = vessel(&mut app, "V-8101");
    let pose = |app: &OpenCADStudio| {
        let c = app.tabs[app.active_tab].scene.camera.borrow();
        (c.target, c.distance)
    };
    run(&mut app, "ZOOM EXTENTS");
    let pose_a = pose(&app);
    give(
        &mut app,
        Message::Editor(E::SymbolQueryChanged("阀".into())),
    );
    give(
        &mut app,
        Message::Editor(E::SelectSymbolCategory(Some("A".into()))),
    );
    new_tab(&mut app);
    let (b, _) = vessel(&mut app, "V-8202");
    assert_eq!(app.pid_shell.editor.symbol_query, "");
    assert_eq!(app.pid_shell.editor.symbol_category, None);
    give(
        &mut app,
        Message::Editor(E::SymbolQueryChanged("泵".into())),
    );
    run(&mut app, "ZOOM EXTENTS");
    run(&mut app, "ZOOM OUT");
    let pose_b = pose(&app);
    assert_ne!(pose_a, pose_b);
    let _ = app.update(AppMessage::ShortcutPressed("CTRL+TAB".into()));
    assert_eq!(app.tabs[app.active_tab].id, a);
    assert_eq!(pose(&app), pose_a);
    assert_eq!(app.pid_shell.editor.symbol_query, "阀");
    assert_eq!(app.pid_shell.editor.symbol_category.as_deref(), Some("A"));
    assert!(
        matches!(editor::inspected(&app), Inspected::Object(o) if o.tag=="V-8101" && o.handle==h)
    );
    let _ = app.update(AppMessage::ShortcutPressed("CTRL+SHIFT+TAB".into()));
    assert_eq!(app.tabs[app.active_tab].id, b);
    assert_eq!(pose(&app), pose_b);
    assert_eq!(app.pid_shell.editor.symbol_query, "泵");
    assert!(matches!(editor::inspected(&app), Inspected::Object(o) if o.tag=="V-8202"));
    let _ = app.automation_op(r#"{"op":"select","clear":true}"#);
    for id in [a, b] {
        let p = at(&drawn(&app), &format!("tab:{id}")).center();
        click(&mut app, p);
        assert_eq!(app.tabs[app.active_tab].id, id);
    }
    assert_eq!(editor::inspected(&app), Inspected::Nothing);
}

#[test]
fn delayed_xml_does_not_retarget_on_keyboard_switch_close_or_reopen() {
    use sppid_files::{Message as S, OutlineGroup as G};
    let _one = crate::headless_ui_lock();
    let tmp = Scratch::new();
    let a = tmp.0.join("A.pid");
    let b = tmp.0.join("B.pid");
    let ax = tmp.0.join("A_Data.xml");
    let bx = tmp.0.join("B_Data.xml");
    let custom = tmp.0.join("override.xml");
    for file in [&a, &b, &ax, &bx, &custom] {
        fs::write(file, b"").unwrap();
    }
    let mut app = launched(false);
    let ai = app.active_tab;
    let aid = app.tabs[ai].id;
    app.tabs[ai].current_path = Some(a.clone());
    let bid = new_tab(&mut app);
    let bi = app.active_tab;
    app.tabs[bi].current_path = Some(b.clone());
    assert!(app.show_pid_screen(PidScreen::SppidFiles));
    let send = |app: &mut OpenCADStudio, msg| give(app, Message::SppidFiles(msg));
    send(&mut app, S::PickedPidFiles(vec![a.clone(), b.clone()]));
    assert_eq!(app.tabs[app.active_tab].id, aid);
    assert_eq!(
        app.pid_shell.sppid_files.single.xml_path.as_ref(),
        Some(&ax)
    );
    assert!(says(&app, "发现同名 XML，关联待核验"));
    assert!(!says(&app, "已挂载 XML 增强 · 属性全量对齐"));
    send(&mut app, S::SetOutlineGroup(G::Valve));
    send(&mut app, S::OutlineQueryChanged("A-01".into()));
    send(&mut app, S::PickedXml(Some(custom.clone())));
    assert!(says(&app, "已选择 XML，关联待核验"));
    let callback = delayed(
        &app,
        Message::SppidFiles(S::PickedXml(Some(tmp.0.join("stale.xml")))),
    );
    let _ = app.update(AppMessage::ShortcutPressed("CTRL+TAB".into()));
    assert_eq!(app.tabs[app.active_tab].id, bid);
    give(&mut app, callback.clone());
    assert_eq!(
        app.pid_shell.sppid_files.single.xml_path.as_ref(),
        Some(&bx)
    );
    assert_eq!(app.pid_shell.sppid_files.single.outline_query, "");
    send(&mut app, S::SetOutlineGroup(G::Equipment));
    send(&mut app, S::OutlineQueryChanged("B-02".into()));
    let _ = app.update(AppMessage::ShortcutPressed("CTRL+SHIFT+TAB".into()));
    give(&mut app, callback.clone());
    let single = &app.pid_shell.sppid_files.single;
    assert_eq!(single.xml_path.as_ref(), Some(&custom));
    assert_eq!(single.outline_group, G::Valve);
    assert_eq!(single.outline_query, "A-01");
    let _ = app.update(AppMessage::TabClose(aid));
    give(&mut app, callback.clone());
    assert_eq!(app.tabs[app.active_tab].id, bid);
    assert_eq!(app.pid_shell.sppid_files.single.open_files, vec![b]);
    assert_eq!(
        app.pid_shell.sppid_files.single.xml_path.as_ref(),
        Some(&bx)
    );
    assert_eq!(app.pid_shell.sppid_files.single.outline_query, "B-02");
    new_tab(&mut app);
    let i = app.active_tab;
    app.tabs[i].current_path = Some(a.clone());
    send(&mut app, S::PickedPidFiles(vec![a]));
    give(&mut app, callback);
    assert_eq!(
        app.pid_shell.sppid_files.single.xml_path.as_ref(),
        Some(&ax)
    );
    assert_eq!(app.pid_shell.sppid_files.single.outline_group, G::All);
    assert!(app.pid_shell.sppid_files.single.outline_query.is_empty());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn failed_save_is_visible_only_on_its_tab_and_retry_clears_it() {
    let _one = crate::headless_ui_lock();
    let tmp = Scratch::new();
    let dest = tmp.0.join("locked.dxf");
    let mut owner = launched(false);
    vessel(&mut owner, "V-8101");
    let saved = request(&mut owner, json!({"op":"save","path":dest}));
    assert_eq!(saved["ok"], true, "{saved}");
    let original = fs::read(&dest).unwrap();
    let mut app = launched(false);
    let _ = request(&mut app, json!({"op":"open","path":dest}));
    let i = app.active_tab;
    let a = app.tabs[i].id;
    assert_eq!(app.tabs[i].current_path.as_ref(), Some(&dest));
    assert!(app.tabs[i].edit_lock_conflict);
    let h = last_symbol(&app);
    select(&mut app, h);
    give(
        &mut app,
        Message::Editor(editor::Message::FieldInput {
            handle: h,
            field: "pid_props_设计压力".into(),
            text: "1.8MPa".into(),
        }),
    );
    give(&mut app, Message::Editor(editor::Message::FieldSubmit));
    assert!(app.tabs[i].dirty);
    let result = app.update(AppMessage::SaveFile);
    app.drive_headless_task(result).unwrap();
    assert!(app.tabs[i].dirty);
    assert_eq!(fs::read(&dest).unwrap(), original);
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::FileInUse));
    let reason = app.tabs[i]
        .pid_save_failure
        .expect("the hidden command line is insufficient");
    assert!(reason.contains("保存失败"));
    assert!(says(&app, reason));
    let _ = app.update(AppMessage::CloseModal);
    new_tab(&mut app);
    assert!(!says(&app, reason));
    front(&mut app, a);
    let result = app.update(AppMessage::SaveFile);
    app.drive_headless_task(result).unwrap();
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::FileInUse));
    drop(owner);
    let result = app.update(AppMessage::SaveFileInUseRetry);
    app.drive_headless_task(result).unwrap();
    assert!(!app.tabs[i].dirty);
    assert!(app.tabs[i].pid_save_failure.is_none());
    assert!(!says(&app, reason));
    assert_ne!(fs::read(&dest).unwrap(), original);
    drop(app);
    let mut cold = launched(false);
    cold.open_drawing_headless(&dest).unwrap();
    let h = last_symbol(&cold);
    select(&mut cold, h);
    assert!(
        matches!(editor::inspected(&cold),Inspected::Object(o) if o.tag=="V-8101" && o.fields.contains(&("设计压力".to_owned(),"1.8MPa".to_owned())))
    );
}

/// Run the same widget operation that the application returns after an in-page change.
fn assert_view_focus(app: &mut OpenCADStudio, second: bool, name: &str) {
    use iced::futures::{executor::block_on, StreamExt};
    use iced_test::core::widget::{self, operation::Outcome, Operation};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    let screen = app.pid_shell.current().unwrap();
    let task = app.update(AppMessage::PidShell(Message::SetPageView(screen, second)));
    let mut renderer = headless();
    let (w, h) = app.pid_shell.window().unwrap();
    let mut ui = UserInterface::build(
        app.view_main(),
        Size::new(w, h),
        Cache::default(),
        &mut renderer,
    );
    let mut actions = iced_runtime::task::into_stream(task).expect("restore the draft focus");
    while let Some(action) = block_on(actions.next()) {
        if let iced_runtime::Action::Widget(mut op) = action {
            loop {
                ui.operate(&renderer, op.as_mut());
                match op.finish() {
                    Outcome::Chain(next) => op = next,
                    _ => break,
                }
            }
        }
    }
    let mut find = widget::operation::focusable::find_focused();
    ui.operate(&renderer, &mut widget::operation::black_box(&mut find));
    let Outcome::Some(id) = find.finish() else {
        panic!("no focused draft: {name}")
    };
    assert_eq!(id, widget::Id::from(name.to_owned()));
    struct Visible {
        pane: Option<(Rectangle, iced::Vector)>,
        field: Option<Rectangle>,
    }
    impl Operation for Visible {
        fn traverse(&mut self, children: &mut dyn FnMut(&mut dyn Operation)) {
            children(self)
        }
        fn scrollable(
            &mut self,
            id: Option<&widget::Id>,
            bounds: Rectangle,
            _: Rectangle,
            translation: iced::Vector,
            _: &mut dyn widget::operation::Scrollable,
        ) {
            if id == Some(&widget::Id::from(view_switch::PROPERTIES)) {
                self.pane = Some((bounds, translation));
            }
        }
        fn focusable(
            &mut self,
            _: Option<&widget::Id>,
            bounds: Rectangle,
            state: &mut dyn widget::operation::Focusable,
        ) {
            if state.is_focused() {
                self.field = Some(bounds);
            }
        }
    }
    let mut visible = Visible {
        pane: None,
        field: None,
    };
    ui.operate(&renderer, &mut visible);
    let (pane, offset) = visible.pane.unwrap();
    let field = visible.field.unwrap() - offset;
    assert!(
        field.y >= pane.y - 1. && field.y + field.height <= pane.y + pane.height + 1.,
        "{name}: {field:?} outside {pane:?}"
    );
}

#[test]
fn ui287_in_page_changes_preserve_focus_drafts_camera_and_history() {
    use review::Message as R;
    let _one = crate::headless_ui_lock();
    let mut app = launched(false);
    let (tab, h) = vessel(&mut app, "V-2871");
    let _ = app.update(AppMessage::WindowResized(854., 480.));
    run(&mut app, "ZOOM EXTENTS");
    let check = |app: &mut OpenCADStudio, name: &str| {
        let i = app.active_tab;
        let before = history(app);
        let pose = |app: &OpenCADStudio| {
            let camera = app.tabs[i].scene.camera.borrow();
            (camera.target, camera.distance, camera.rotation)
        };
        let camera = pose(app);
        let selected = app.tabs[i].scene.selected_handles_in_order();
        let state = drawing(app);
        let generation = app.pid_shell.input_generation;
        let facet = app.pid_shell.review.facet;
        let cursor = app.pid_shell.review.selected_queue_handle;
        for second in [true, false] {
            assert_view_focus(app, second, name);
            assert_eq!(app.tabs[app.active_tab].id, tab);
            assert_eq!(app.pid_shell.input_generation, generation);
            assert_eq!(pose(app), camera);
            assert_eq!(history(app), before);
            assert_eq!(drawing(app), state);
            assert_eq!(app.tabs[i].scene.selected_handles_in_order(), selected);
            assert_eq!(app.pid_shell.review.selected_queue_handle, cursor);
            assert_eq!(app.pid_shell.review.facet, facet);
        }
    };
    give(
        &mut app,
        Message::Editor(editor::Message::FieldInput {
            handle: h,
            field: "pid_tag".into(),
            text: "V-2872".into(),
        }),
    );
    check(&mut app, &format!("pid-editor:{}:pid_tag", h.value()));
    give(&mut app, Message::Editor(editor::Message::FieldSubmit));
    assert_eq!(PidAuthor::load(doc(&app), h).unwrap().tag, "V-2872");
    give(
        &mut app,
        Message::Editor(editor::Message::FieldInput {
            handle: h,
            field: "pid_props_操作压力".into(),
            text: "10".into(),
        }),
    );
    check(
        &mut app,
        &format!("pid-editor:{}:pid_props_操作压力", h.value()),
    );
    give(&mut app, Message::Editor(editor::Message::FieldSubmit));
    assert!(app.show_pid_screen(PidScreen::Review));
    give(
        &mut app,
        Message::Review(R::SetFacet(review::ReviewFacet::High)),
    );
    give(&mut app, Message::Review(R::SelectQueueItem(h)));
    give(
        &mut app,
        Message::Review(R::FieldInput {
            handle: h,
            field: "pid_tag".into(),
            text: "V-2873".into(),
        }),
    );
    check(&mut app, &format!("pid-review:{}:pid_tag", h.value()));
    give(&mut app, Message::Review(R::FieldSubmit));
    assert_eq!(PidAuthor::load(doc(&app), h).unwrap().tag, "V-2873");
    let _ = app.automation_op(r#"{"op":"select","clear":true}"#);
    give(
        &mut app,
        Message::Review(R::TitleBlockInput {
            field: "drawing_number".into(),
            text: "D-287".into(),
        }),
    );
    check(&mut app, "pid-review:title:drawing_number");
    give(&mut app, Message::Review(R::TitleBlockSubmit));
    assert_eq!(
        review::read_title_block_override(doc(&app)).drawing_number,
        "D-287"
    );
}

#[test]
fn ui287_original_requires_the_open_version_and_tracks_the_active_sheet() {
    let _one = crate::headless_ui_lock();
    let temp = Scratch::new();
    let file = temp.0.join("synthetic.dxf");
    let raw =
        b"0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n5\n21\n5\n0\nENDSEC\n0\nEOF\n";
    fs::write(&file, raw).unwrap();
    let mut app = launched(false);
    let t = app.update(AppMessage::OpenRecent(file.clone()));
    app.drive_headless_task(t).unwrap();
    let tab = app.tabs[app.active_tab].id;
    assert!(app.show_pid_screen(PidScreen::Review));
    let paired = Message::SetPageView(PidScreen::Review, true);
    let late = delayed(&app, Message::SetPageView(PidScreen::Review, false));
    give(&mut app, paired.clone());
    assert!(drawn(&app).contains_key("PID_REVIEW:verified"));
    for change in ["COLORTHEME 0", "COLORTHEME 1"] {
        run(&mut app, change);
        assert!(drawn(&app).contains_key("PID_REVIEW:verified"));
        assert_eq!(
            app.pid_shell.review.original_colour(),
            Some(app.tabs[app.active_tab].scene.bg_color)
        );
    }
    give(&mut app, Message::ToggleTheme);
    assert_eq!(
        app.pid_shell.review.original_colour(),
        Some(app.tabs[app.active_tab].scene.bg_color)
    );
    let other = new_tab(&mut app);
    assert_ne!(tab, other);
    assert!(app.show_pid_screen(PidScreen::Review));
    assert!(drawn(&app).contains_key("PID_REVIEW:unverified"));
    give(&mut app, late);
    assert!(app.pid_shell.review.paired);
    front(&mut app, tab);
    assert!(drawn(&app).contains_key("PID_REVIEW:verified"));
    let before = history(&app);
    app.pid_shell
        .batch_convert
        .source_versions
        .insert(file.clone(), "changed".into());
    assert!(drawn(&app).contains_key("PID_REVIEW:unverified"));
    give(&mut app, Message::SetPageView(PidScreen::Review, false));
    give(&mut app, paired.clone());
    assert!(drawn(&app).contains_key("PID_REVIEW:unverified"));
    app.pid_shell.batch_convert.source_versions.clear();
    give(&mut app, Message::SetPageView(PidScreen::Review, false));
    // Keep the edit lease intact. A second version supplies the stale opening fingerprint.
    let alternate = temp.0.join("other-version.dxf");
    fs::write(&alternate, [raw.as_slice(), b"\n"].concat()).unwrap();
    app.tabs[app.active_tab].disk_fingerprint =
        Some(crate::io::edit_lock::FileFingerprint::capture(&alternate).unwrap());
    give(&mut app, paired);
    assert!(drawn(&app).contains_key("PID_REVIEW:unverified"));
    assert_eq!(history(&app), before);
}

#[test]
fn ui287_switch_cannot_enable_review_writes_or_retire_an_active_tool() {
    use review::Message as R;
    let _one = crate::headless_ui_lock();
    let mut app = launched(false);
    let (_, h) = vessel(&mut app, "V-2874");
    run(&mut app, "PIDINSERT vessel");
    let command = running(&app).unwrap();
    for second in [true, false] {
        give(&mut app, Message::SetPageView(PidScreen::Editor, second));
        assert_eq!(running(&app), Some(command));
    }
    let _ = app.update(AppMessage::CommandEscape);
    assert!(app.show_pid_screen(PidScreen::Review));
    give(&mut app, Message::Review(R::SelectQueueItem(h)));
    for client in [true, false] {
        app.read_only = client;
        app.collab.readonly = !client;
        let before = history(&app);
        let data = drawing(&app);
        for second in [true, false] {
            give(&mut app, Message::SetPageView(PidScreen::Review, second));
            assert_eq!(app.pid_shell.review.paired, second);
            for msg in [
                R::FieldInput {
                    handle: h,
                    field: "pid_tag".into(),
                    text: "BLOCK".into(),
                },
                R::FieldSubmit,
                R::TitleBlockInput {
                    field: "drawing_number".into(),
                    text: "BLOCK".into(),
                },
                R::TitleBlockSubmit,
                R::AcceptSelected,
                R::RejectSelected,
                R::PromoteCurrent,
                R::ChangeSelectedClass("VALVE".into()),
                R::ApplyClassToSameBlock,
                R::DedupAll,
                R::Undo,
                R::Redo,
            ] {
                give(&mut app, Message::Review(msg));
            }
            assert_eq!(history(&app), before);
            assert_eq!(drawing(&app), data);
            assert_eq!(
                review::read_title_block_override(doc(&app)).drawing_number,
                ""
            );
        }
    }
}

#[test]
fn ui287_selected_review_card_is_visible_in_both_narrow_views() {
    use review::Message as R;
    let _one = crate::headless_ui_lock();
    let mut app = launched(false);
    let mut last = None;
    for x in [80., 160., 240., 320.] {
        run(&mut app, "PIDINSERT vessel");
        feed(&mut app, &[[x, 150., 0.]]);
        last = Some(last_symbol(&app));
    }
    let h = last.unwrap();
    select(&mut app, h);
    run(&mut app, "PIDREVIEW ACCEPT");
    select(&mut app, h);
    assert!(app.show_pid_screen(PidScreen::Review));
    let _ = app.update(AppMessage::WindowResized(854., 480.));
    let original = history(&app);
    for second in [true, false] {
        give(&mut app, Message::SetPageView(PidScreen::Review, second));
        let b = drawn_at(&app, Size::new(854., 480.));
        let queue = b["PID_REVIEW:queue"];
        let item = b[&format!("PID_REVIEW:item:{}", h.value())];
        assert!(item.x >= queue.x && item.x + item.width <= queue.x + queue.width);
        assert!(
            item.y >= queue.y
                && item.y + item.height <= queue.y + queue.height - if second { 0. } else { 33. }
        );
        assert_eq!(history(&app), original);
        assert_eq!(
            app.tabs[app.active_tab].scene.selected_handles_in_order(),
            [h]
        );
    }
    give(
        &mut app,
        Message::Review(R::SetFacet(review::ReviewFacet::Low)),
    );
    give(&mut app, Message::SetPageView(PidScreen::Review, true));
    assert!(says(&app, "当前筛选条件下无匹配项"));
}
