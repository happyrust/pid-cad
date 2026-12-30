use super::*;
use crate::app::pid_shell::{
    asset_frames as frames, editor, properties, review, tag_rules as rules, Message,
};
use crate::app::{Message as AppMessage, OpenCADStudio};
use std::fs;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "AutoPID-frame-rules-{}-{}",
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

fn launch(dir: &Path) -> OpenCADStudio {
    // Same application constructor and deserializer as a desktop restart. Only the local
    // profile directory is supplied; no user's settings or drawings are used.
    OpenCADStudio::new_with_pid_shell(PidShell::with_local_settings_at(Some(dir)))
}
fn frame(app: &mut OpenCADStudio, msg: frames::Message) {
    let _ = app.update(AppMessage::PidShell(Message::AssetFrames(msg)));
}
fn rule(app: &mut OpenCADStudio, msg: rules::Message) {
    let _ = app.update(AppMessage::PidShell(Message::TagRules(msg)));
}
fn title(app: &OpenCADStudio) -> review::TitleBlockOverride {
    review::read_title_block_override(&app.tabs[app.active_tab].scene.document)
}

#[test]
fn wave4_local_settings_frame_save_restarts_in_editor_and_review_not_from_unsaved_draft() {
    let _ui = crate::headless_ui_lock();
    let scratch = Scratch::new();
    let mut first = launch(&scratch.0);
    assert_eq!(first.pid_shell.asset_frames.selected_size, "A1");
    assert!(first.pid_shell.editor.template_dwg_no.is_empty()); // legacy no-profile state
    assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 0);
    let _ = first.update(AppMessage::TabNew);
    frame(&mut first, frames::Message::SelectSize("A3"));
    frame(&mut first, frames::Message::DwgNoChanged(" P-7 ".into()));
    frame(&mut first, frames::Message::DwgTitleChanged("泵房".into()));
    frame(&mut first, frames::Message::RevisionChanged("B".into()));
    frame(&mut first, frames::Message::UnitCodeChanged("U-3".into()));
    frame(&mut first, frames::Message::PipeSpecChanged("L4".into()));
    frame(&mut first, frames::Message::ToggleSafeMargin(false));
    frame(&mut first, frames::Message::SaveAndSync);
    assert!(first.pid_shell.asset_frames.error.is_none());
    assert_eq!(title(&first).unit_code, "U-3");
    assert_eq!(first.pid_shell.editor.template_dwg_no, "P-7");
    assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 1);
    drop(first);
    let mut next = launch(&scratch.0);
    assert_eq!(next.pid_shell.editor.template_size, "A3");
    assert_eq!(next.pid_shell.editor.template_dwg_no, "P-7");
    assert_eq!(next.pid_shell.editor.template_dwg_title, "泵房");
    assert!(!next.pid_shell.asset_frames.show_safe_margin);
    frame(&mut next, frames::Message::RevisionChanged("未保存".into()));
    let _ = next.update(AppMessage::PidShell(Message::Editor(
        editor::Message::OpenTemplateModal,
    )));
    let _ = next.update(AppMessage::PidShell(Message::Editor(
        editor::Message::ConfirmCreateFromTemplate,
    )));
    let record = title(&next);
    assert_eq!(
        record,
        review::TitleBlockOverride {
            drawing_number: "P-7".into(),
            drawing_title: "泵房".into(),
            revision: "B".into(),
            unit_code: "U-3".into(),
            seed_template: "A3".into(),
            main_pipe_spec: "L4".into()
        }
    );
    assert_eq!(
        review::read_title_block_from_doc(&next.tabs[next.active_tab].scene.document)
            .revision
            .as_deref(),
        Some("B")
    );
}

#[test]
fn wave4_local_settings_rules_apply_reset_and_restart_independently_of_frames() {
    let _ui = crate::headless_ui_lock();
    let scratch = Scratch::new();
    let mut app = launch(&scratch.0);
    frame(&mut app, frames::Message::SelectSize("A2"));
    frame(&mut app, frames::Message::SaveAndSync);
    let frame_path = scratch.0.join("frame-template.json");
    let frame_bytes = fs::read(&frame_path).unwrap();
    let cat = properties::CategoryFilter::Equipment;
    let (base, step) = app.pid_shell.tag_rules.renum_defaults(cat);
    rule(
        &mut app,
        rules::Message::BumpTagStart {
            type_code: "EQUIPMENT".into(),
            delta: 10,
        },
    );
    rule(
        &mut app,
        rules::Message::BumpTagStep {
            type_code: "EQUIPMENT".into(),
            delta: 2,
        },
    );
    rule(
        &mut app,
        rules::Message::ToggleRule {
            id: "DR-009".into(),
            enabled: false,
        },
    );
    assert!(app.pid_shell.tag_rules.error.is_none());
    assert!(
        !app.pid_shell
            .tag_rules
            .effective_ruleset()
            .rule("DR-009")
            .unwrap()
            .enabled
    );
    assert_eq!(fs::read(&frame_path).unwrap(), frame_bytes);
    drop(app);
    let mut next = launch(&scratch.0);
    assert_eq!(next.pid_shell.editor.template_size, "A2");
    assert_eq!(
        (
            next.pid_shell.properties.renum_start,
            next.pid_shell.properties.renum_step
        ),
        (base + 10, step + 2)
    );
    let _ = next.update(AppMessage::PidShell(Message::Properties(
        properties::Message::SetCategory(cat),
    )));
    assert_eq!(next.pid_shell.properties.renum_start, base + 10);
    assert!(
        !next
            .pid_shell
            .tag_rules
            .effective_ruleset()
            .rule("DR-009")
            .unwrap()
            .enabled
    );
    rule(&mut next, rules::Message::ResetDefaults);
    assert!(next.pid_shell.tag_rules.error.is_none());
    drop(next);
    let reset = launch(&scratch.0);
    assert!(
        reset
            .pid_shell
            .tag_rules
            .effective_ruleset()
            .rule("DR-009")
            .unwrap()
            .enabled
    );
    assert_eq!(reset.pid_shell.tag_rules.renum_defaults(cat), (base, step));
    assert_eq!(fs::read(&frame_path).unwrap(), frame_bytes);
}

#[test]
fn wave4_local_settings_invalid_future_or_externally_changed_file_is_never_overwritten() {
    let _ui = crate::headless_ui_lock();
    let scratch = Scratch::new();
    let fp = scratch.0.join("frame-template.json");
    let rp = scratch.0.join("engineering-rules.json");
    for invalid in [br#"{"version":99,"future":"keep"}"#.as_slice(), b"{broken"] {
        fs::write(&fp, invalid).unwrap();
        let mut app = launch(&scratch.0);
        assert_eq!(app.pid_shell.asset_frames.selected_size, "A1");
        assert!(app
            .pid_shell
            .asset_frames
            .error
            .as_deref()
            .unwrap()
            .contains("frame-template.json"));
        let _ = app.update(AppMessage::TabNew);
        let before = title(&app);
        let dirty = app.tabs[app.active_tab].dirty;
        frame(&mut app, frames::Message::DwgNoChanged("draft".into()));
        frame(&mut app, frames::Message::SaveAndSync);
        assert_eq!(fs::read(&fp).unwrap(), invalid);
        assert!(app.pid_shell.asset_frames.notice.is_none());
        assert!(app.pid_shell.editor.template_dwg_no.is_empty());
        assert_eq!(title(&app), before);
        assert_eq!(app.tabs[app.active_tab].dirty, dirty);
        rule(
            &mut app,
            rules::Message::ToggleRule {
                id: "DR-009".into(),
                enabled: false,
            },
        );
        assert!(app.pid_shell.tag_rules.error.is_none());
        assert!(
            !app.pid_shell
                .tag_rules
                .effective_ruleset()
                .rule("DR-009")
                .unwrap()
                .enabled
        );
    }
    let mut app = launch(&scratch.0);
    let outside = br#"{"version":2,"renamed":"preserve"}"#;
    fs::write(&rp, outside).unwrap();
    rule(&mut app, rules::Message::ResetDefaults);
    assert_eq!(fs::read(&rp).unwrap(), outside);
    assert!(
        !app.pid_shell
            .tag_rules
            .effective_ruleset()
            .rule("DR-009")
            .unwrap()
            .enabled
    );
    assert!(app
        .pid_shell
        .tag_rules
        .error
        .as_deref()
        .unwrap()
        .contains("更改"));
    let mut restarted = launch(&scratch.0);
    assert!(restarted
        .pid_shell
        .tag_rules
        .error
        .as_deref()
        .unwrap()
        .contains("engineering-rules.json"));
    rule(&mut restarted, rules::Message::ResetDefaults);
    assert_eq!(fs::read(&rp).unwrap(), outside);
}

#[test]
fn wave4_local_settings_readonly_drawings_and_busy_configuration_are_not_mutated() {
    let _ui = crate::headless_ui_lock();
    let scratch = Scratch::new();
    let mut app = launch(&scratch.0);
    let _ = app.update(AppMessage::TabNew);
    let before = title(&app);
    let dirty = app.tabs[app.active_tab].dirty;
    app.read_only = true;
    frame(
        &mut app,
        frames::Message::DwgTitleChanged("只作本机默认".into()),
    );
    frame(&mut app, frames::Message::SaveAndSync);
    assert!(app
        .pid_shell
        .asset_frames
        .notice
        .as_deref()
        .unwrap()
        .contains("只读"));
    assert_eq!(title(&app), before);
    assert_eq!(app.tabs[app.active_tab].dirty, dirty);
    assert_eq!(
        launch(&scratch.0).pid_shell.editor.template_dwg_title,
        "只作本机默认"
    );
    let pending = scratch.0.join("engineering-rules.json.pending");
    fs::write(&pending, b"other writer").unwrap();
    let start = app.pid_shell.properties.renum_start;
    rule(
        &mut app,
        rules::Message::BumpTagStart {
            type_code: "EQUIPMENT".into(),
            delta: 10,
        },
    );
    assert!(app
        .pid_shell
        .tag_rules
        .error
        .as_deref()
        .unwrap()
        .contains("pending"));
    assert_eq!(app.pid_shell.properties.renum_start, start);
    assert!(app.pid_shell.tag_rules.tag_start_override.is_empty());
    assert!(!scratch.0.join("engineering-rules.json").exists());
    assert_eq!(fs::read(&pending).unwrap(), b"other writer");
}

#[test]
fn wave4_local_settings_two_windows_preserve_newer_rules_and_unknown_legacy_ids() {
    let _ui = crate::headless_ui_lock();
    let scratch = Scratch::new();
    let rp = scratch.0.join("engineering-rules.json");
    let seed = br#"{"version":1,"settings":{"disabled_rules":["OLD-DOC-RULE"],"tag_start_override":{"RETIRED":77},"tag_step_override":{"RETIRED":9}}}"#;
    fs::write(&rp, seed).unwrap();
    let mut first = launch(&scratch.0);
    let mut stale = launch(&scratch.0);
    rule(
        &mut first,
        rules::Message::ToggleRule {
            id: "DR-009".into(),
            enabled: false,
        },
    );
    let expected = fs::read(&rp).unwrap();
    assert_ne!(expected, seed);
    rule(
        &mut stale,
        rules::Message::BumpTagStep {
            type_code: "EQUIPMENT".into(),
            delta: 1,
        },
    );
    assert!(stale.pid_shell.tag_rules.error.is_some());
    assert_eq!(fs::read(&rp).unwrap(), expected);
    let restored = launch(&scratch.0);
    assert!(restored
        .pid_shell
        .tag_rules
        .disabled_rules
        .contains("OLD-DOC-RULE"));
    assert_eq!(
        restored.pid_shell.tag_rules.tag_start_override["RETIRED"],
        77
    );
    assert_eq!(restored.pid_shell.tag_rules.tag_step_override["RETIRED"], 9);
}

#[test]
fn desktop_appearance_survives_restart_and_never_overwrites_a_newer_choice() {
    use crate::ui::style::pid_tokens::PidTheme;
    let _guard = crate::headless_ui_lock();
    let scratch = Scratch::new();
    let mut first = launch(&scratch.0);
    assert!(first.show_pid_screen(crate::app::pid_shell::PidScreen::BatchConvert));
    let mut stale = launch(&scratch.0);
    assert!(!scratch.0.join("appearance.json").exists());
    let _ = first.update(AppMessage::PidShell(Message::ToggleTheme));
    assert_eq!(first.pid_shell.theme, PidTheme::Dark);
    let mut next = launch(&scratch.0);
    assert!(next.show_pid_screen(crate::app::pid_shell::PidScreen::AssetSymbols));
    assert_eq!(next.pid_shell.theme, PidTheme::Dark);
    let _ = next.update(AppMessage::PidShell(Message::ToggleTheme));
    let path = scratch.0.join("appearance.json");
    let bytes = fs::read(&path).unwrap();
    assert!(String::from_utf8_lossy(&bytes).contains("gradient"));
    let _ = stale.update(AppMessage::PidShell(Message::ToggleTheme));
    assert!(stale.pid_shell.appearance.warning.is_some());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    fs::write(&path, br#"{"version":1,"settings":"unknown"}"#).unwrap();
    let mut invalid = launch(&scratch.0);
    let _ = invalid.update(AppMessage::PidShell(Message::ToggleTheme));
    assert!(invalid.pid_shell.appearance.warning.is_some());
    assert_eq!(
        fs::read(&path).unwrap(),
        br#"{"version":1,"settings":"unknown"}"#
    );
}

#[test]
fn desktop_legacy_light_modes_open_as_gradient_and_save_only_current_modes() {
    use crate::ui::style::pid_tokens::PidTheme;
    let _guard = crate::headless_ui_lock();
    for legacy in ["light", "solid"] {
        let scratch = Scratch::new();
        let path = scratch.0.join("appearance.json");
        let initial = serde_json::json!({"version": 1, "settings": legacy}).to_string();
        fs::write(&path, &initial).unwrap();
        let mut app = launch(&scratch.0);
        assert!(app.show_pid_screen(crate::app::pid_shell::PidScreen::BatchConvert));
        assert_eq!(app.pid_shell.theme, PidTheme::Light);
        assert!(app.pid_shell.appearance.warning.is_none());
        assert_eq!(fs::read_to_string(&path).unwrap(), initial);
        for mode in ["dark", "gradient"] {
            let _ = app.update(AppMessage::PidShell(Message::ToggleTheme));
            let doc: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            assert_eq!(doc["settings"], mode);
        }
    }
}
