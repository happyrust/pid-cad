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
