use super::{Message as Studio, ShapePreset};
use crate::app::pid_shell::{tag_rules::Message as Rule, Message as Shell};
use crate::app::{Message as AppMessage, OpenCADStudio};
use std::fs;
use std::path::{Path, PathBuf};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "studio274-{}-{}",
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
    let mut app = OpenCADStudio::new_for_test();
    app.pid_symbols = crate::pid::symbols::SymbolLibrary::builtin();
    let shell = &mut app.pid_shell;
    shell.assets_studio.restore_custom(Some(dir));
    shell.assets_studio.install_custom(&mut app.pid_symbols);
    shell.tag_rules.restore(Some(dir), &mut shell.properties);
    app
}

fn studio(app: &mut OpenCADStudio, msg: Studio) {
    let _ = app.update(AppMessage::PidShell(Shell::AssetsStudio(msg)));
}

fn create(app: &mut OpenCADStudio, label: &str) -> String {
    studio(app, Studio::OpenNewSymbol);
    studio(app, Studio::DraftNameChanged(label.into()));
    studio(app, Studio::SaveCustomSymbol);
    assert!(app.pid_shell.assets_studio.editor_error.is_none());
    app.pid_shell.assets_studio.selected_symbol.clone().unwrap()
}

#[test]
fn cancel_discards_edits_and_late_save_cannot_replace_the_original() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let block = create(&mut app, "合成阀");
    let file = root.0.join("custom-symbols.json");
    let before = fs::read(&file).unwrap();
    let original = app.pid_symbols.symbol(&block).unwrap().clone();
    studio(&mut app, Studio::EditCustomSymbol(block.clone()));
    studio(&mut app, Studio::DraftNameChanged("已放弃".into()));
    studio(
        &mut app,
        Studio::DraftPresetChanged(ShapePreset::VerticalVessel),
    );
    studio(&mut app, Studio::ToggleDraftTwoPorts(false));
    studio(&mut app, Studio::CloseEditor);
    studio(&mut app, Studio::SaveCustomSymbol);
    assert_eq!(app.pid_symbols.symbol(&block), Some(&original));
    assert_eq!(fs::read(&file).unwrap(), before);
    assert_eq!(launch(&root.0).pid_symbols.symbol(&block), Some(&original));
    studio(&mut app, Studio::OpenNewSymbol);
    let editor = &app.pid_shell.assets_studio;
    assert!(editor.draft_name.is_empty());
    assert_eq!(editor.draft_preset, ShapePreset::default());
    assert!(editor.draft_two_ports);
}

#[test]
fn read_only_rule_change_does_not_write_or_change_effective_numbering() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let start = app.pid_shell.properties.renum_start;
    app.read_only = true;
    let _ = app.update(AppMessage::PidShell(Shell::TagRules(Rule::BumpTagStart {
        type_code: "EQUIPMENT".into(),
        delta: 5,
    })));
    assert!(!root.0.join("engineering-rules.json").exists());
    assert_eq!(app.pid_shell.properties.renum_start, start);
    assert!(app.pid_shell.tag_rules.tag_start_override.is_empty());
    assert!(app
        .pid_shell
        .tag_rules
        .error
        .as_deref()
        .unwrap()
        .contains("只读"));
}

fn rule(app: &mut OpenCADStudio, msg: Rule) {
    let _ = app.update(AppMessage::PidShell(Shell::TagRules(msg)));
}

#[test]
fn read_only_sessions_can_browse_but_not_reset_or_override_existing_rules() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let file = root.0.join("engineering-rules.json");
    let mut app = launch(&root.0);
    rule(
        &mut app,
        Rule::ToggleRule {
            id: "DR-009".into(),
            enabled: false,
        },
    );
    rule(
        &mut app,
        Rule::BumpTagStep {
            type_code: "EQUIPMENT".into(),
            delta: 3,
        },
    );
    let current = fs::read(&file).unwrap();
    let step = app.pid_shell.properties.renum_step;
    for collab in [false, true] {
        app.read_only = !collab;
        app.collab.readonly = collab;
        rule(
            &mut app,
            Rule::SwitchTab(crate::app::pid_shell::tag_rules::RuleTab::DrcSwitches),
        );
        rule(&mut app, Rule::QueryChanged("DR-009".into()));
        assert_eq!(app.pid_shell.tag_rules.rule_query, "DR-009");
        for edit in [
            Rule::ToggleRule {
                id: "DR-009".into(),
                enabled: true,
            },
            Rule::BumpTagStep {
                type_code: "EQUIPMENT".into(),
                delta: 1,
            },
            Rule::BumpTagStart {
                type_code: "EQUIPMENT".into(),
                delta: 10,
            },
            Rule::ResetDefaults,
        ] {
            rule(&mut app, edit);
            assert_eq!(fs::read(&file).unwrap(), current);
            assert!(app.pid_shell.tag_rules.notice.is_none());
            assert!(
                !app.pid_shell
                    .tag_rules
                    .effective_ruleset()
                    .rule("DR-009")
                    .unwrap()
                    .enabled
            );
            assert_eq!(app.pid_shell.properties.renum_step, step);
        }
    }
}

#[test]
fn unregistered_rule_or_type_cannot_create_a_local_override() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    for msg in [
        Rule::ToggleRule {
            id: "DRAFT-274".into(),
            enabled: false,
        },
        Rule::BumpTagStart {
            type_code: "DRAFT-274".into(),
            delta: 1,
        },
        Rule::BumpTagStep {
            type_code: "DRAFT-274".into(),
            delta: 1,
        },
    ] {
        rule(&mut app, msg);
        assert!(!root.0.join("engineering-rules.json").exists());
        assert!(app.pid_shell.tag_rules.error.is_some());
    }
}

#[test]
fn late_save_after_the_session_becomes_read_only_keeps_the_saved_custom_symbol() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let block = create(&mut app, "合成泵");
    let file = root.0.join("custom-symbols.json");
    let before = fs::read(&file).unwrap();
    studio(&mut app, Studio::EditCustomSymbol(block.clone()));
    studio(&mut app, Studio::DraftNameChanged("权限已变".into()));
    app.collab.readonly = true;
    studio(&mut app, Studio::SaveCustomSymbol);
    assert_eq!(app.pid_symbols.symbol(&block).unwrap().label, "合成泵");
    assert_eq!(fs::read(&file).unwrap(), before);
    assert!(app
        .pid_shell
        .assets_studio
        .editor_error
        .as_deref()
        .unwrap()
        .contains("只读"));
}

#[test]
fn unknown_symbol_is_refused_before_leaving_the_workshop() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let _ = app.update(AppMessage::TabNew);
    let _ = app.show_pid_screen(super::PidScreen::AssetSymbols);
    let before = app.pid_shell.current();
    studio(&mut app, Studio::InsertIntoEditor("pending:274:1".into()));
    assert_eq!(app.pid_shell.current(), before);
    assert!(app
        .pid_shell
        .assets_studio
        .notice
        .as_deref()
        .is_some_and(|m| m.contains("不能放置")));
}

#[test]
fn editing_a_local_symbol_offers_a_separate_revision_action() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let block = create(&mut app, "试验阀");
    studio(&mut app, Studio::EditCustomSymbol(block));
    assert!(has_text(super::view(&app), "另存修订"));
}

fn has_text(view: iced::Element<'_, AppMessage>, label: &str) -> bool {
    use iced_test::core::{renderer, widget};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    let mut renderer = iced_test::futures::futures::executor::block_on(
        <iced::Renderer as renderer::Headless>::new(
            renderer::Settings::default(),
            Some("tiny-skia"),
        ),
    )
    .unwrap();
    let mut ui = UserInterface::build(
        view,
        iced::Size::new(1440., 900.),
        Cache::default(),
        &mut renderer,
    );
    let mut find = iced_test::Selector::find(label);
    ui.operate(&renderer, &mut widget::operation::black_box(&mut find));
    matches!(
        widget::Operation::finish(&find),
        widget::operation::Outcome::Some(Some(_))
    )
}

fn open_revision(app: &mut OpenCADStudio, block: &str, number: u32) {
    studio(app, Studio::OpenRevision(block.to_owned(), number));
    assert!(
        app.pid_shell.assets_studio.editor_open,
        "{:?}",
        app.pid_shell.assets_studio.notice
    );
}

fn save_revision(app: &mut OpenCADStudio) {
    studio(app, Studio::SaveRevision);
    let st = &app.pid_shell.assets_studio;
    assert!(!st.editor_open, "{:?}", st.editor_error);
    assert!(st.notice.as_deref().unwrap().contains("待审"));
}

#[test]
fn same_label_revisions_reopen_separately_and_cannot_overwrite_either_version() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let block = create(&mut app, "修订阀");
    let original = app.pid_symbols.symbol(&block).unwrap().clone();
    let path = root.0.join("custom-symbols.json");
    let before = fs::read(&path).unwrap();
    let revisions = root.0.join("custom-revisions.json");
    studio(&mut app, Studio::EditCustomSymbol(block.clone()));
    studio(
        &mut app,
        Studio::DraftPresetChanged(ShapePreset::VerticalVessel),
    );
    studio(&mut app, Studio::ToggleDraftTwoPorts(false));
    save_revision(&mut app);
    let one = fs::read(&revisions).unwrap();
    let mut app = launch(&root.0);
    open_revision(&mut app, &block, 1);
    assert_eq!(app.pid_shell.assets_studio.draft_name, "修订阀");
    assert!(!app.pid_shell.assets_studio.draft_two_ports);
    assert_eq!(
        app.pid_shell.assets_studio.draft_preset,
        ShapePreset::VerticalVessel
    );
    studio(&mut app, Studio::SaveCustomSymbol);
    assert!(app
        .pid_shell
        .assets_studio
        .editor_error
        .as_deref()
        .unwrap()
        .contains("待审"));
    assert_eq!(fs::read(&revisions).unwrap(), one);
    studio(
        &mut app,
        Studio::DraftPresetChanged(ShapePreset::CentrifugalPump),
    );
    studio(&mut app, Studio::ToggleDraftTwoPorts(true));
    save_revision(&mut app);
    let both = fs::read(&revisions).unwrap();
    let mut app = launch(&root.0);
    open_revision(&mut app, &block, 1);
    assert_eq!(
        app.pid_shell.assets_studio.draft_preset,
        ShapePreset::VerticalVessel
    );
    studio(&mut app, Studio::SaveRevision);
    assert!(app.pid_shell.assets_studio.editor_error.is_some());
    studio(&mut app, Studio::CloseEditor);
    open_revision(&mut app, &block, 2);
    assert_eq!(app.pid_shell.assets_studio.draft_name, "修订阀");
    assert_eq!(
        app.pid_shell.assets_studio.draft_preset,
        ShapePreset::CentrifugalPump
    );
    assert!(app.pid_shell.assets_studio.draft_two_ports);
    studio(&mut app, Studio::DraftNameChanged("撤回的编辑".into()));
    studio(&mut app, Studio::CloseEditor);
    studio(&mut app, Studio::SaveRevision);
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(fs::read(&revisions).unwrap(), both);
    assert_eq!(app.pid_symbols.symbol(&block), Some(&original));
}

#[test]
fn busy_stale_and_corrupt_revision_files_never_replace_saved_data() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let file = root.0.join("custom-revisions.json");
    let pending = file.with_extension("json.pending");
    let mut first = launch(&root.0);
    let block = create(&mut first, "多窗口合成件");
    let mut stale = launch(&root.0);
    for app in [&mut first, &mut stale] {
        studio(app, Studio::EditCustomSymbol(block.clone()));
        studio(app, Studio::DraftNameChanged("候选甲".into()));
    }
    fs::write(&pending, b"unrelated writer").unwrap();
    studio(&mut first, Studio::SaveRevision);
    assert_eq!(fs::read(&pending).unwrap(), b"unrelated writer");
    assert!(!file.exists());
    fs::remove_file(pending).unwrap();
    save_revision(&mut first);
    let saved = fs::read(&file).unwrap();
    studio(&mut stale, Studio::DraftNameChanged("候选乙".into()));
    studio(&mut stale, Studio::SaveRevision);
    assert!(stale.pid_shell.assets_studio.editor_open);
    assert!(stale.pid_shell.assets_studio.editor_error.is_some());
    assert_eq!(stale.pid_shell.assets_studio.draft_name, "候选乙");
    assert_eq!(fs::read(&file).unwrap(), saved);
    let mut doc: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    doc["settings"]["revisions"][0]["approved"] = true.into();
    let invalid = serde_json::to_vec(&doc).unwrap();
    fs::write(&file, &invalid).unwrap();
    let mut restart = launch(&root.0);
    studio(&mut restart, Studio::OpenRevision(block.clone(), 1));
    assert!(!restart.pid_shell.assets_studio.editor_open);
    studio(&mut restart, Studio::EditCustomSymbol(block.clone()));
    studio(&mut restart, Studio::SaveRevision);
    assert!(restart.pid_shell.assets_studio.editor_error.is_some());
    assert_eq!(fs::read(&file).unwrap(), invalid);
    assert_eq!(
        restart.pid_symbols.symbol(&block).unwrap().label,
        "多窗口合成件"
    );
}

#[test]
fn revision_requires_the_exact_current_local_source_and_a_non_conflicting_label() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let stock = app.pid_symbols.block_names()[0].clone();
    let block = create(&mut app, "泵一");
    let other = create(&mut app, "第二台");
    let file = root.0.join("custom-revisions.json");
    studio(&mut app, Studio::EditCustomSymbol(stock.clone()));
    studio(&mut app, Studio::SaveRevision);
    assert!(!app.pid_shell.assets_studio.editor_open);
    studio(&mut app, Studio::EditCustomSymbol(block.clone()));
    for label in ["  ", " 第二台 "] {
        studio(&mut app, Studio::DraftNameChanged(label.into()));
        studio(&mut app, Studio::SaveRevision);
        assert!(app.pid_shell.assets_studio.editor_error.is_some());
        assert!(!file.exists());
    }
    studio(&mut app, Studio::DraftNameChanged("待审泵".into()));
    app.read_only = true;
    studio(&mut app, Studio::SaveRevision);
    assert!(!file.exists());
    app.read_only = false;
    let mut writer = launch(&root.0);
    studio(&mut writer, Studio::EditCustomSymbol(block.clone()));
    studio(&mut writer, Studio::DraftNameChanged("源已换版".into()));
    studio(&mut writer, Studio::SaveCustomSymbol);
    assert_eq!(writer.pid_symbols.symbol(&block).unwrap().label, "源已换版");
    studio(&mut app, Studio::SaveRevision);
    assert!(app.pid_shell.assets_studio.editor_error.is_some());
    assert!(!file.exists());
    assert_eq!(app.pid_symbols.symbol(&other).unwrap().label, "第二台");
    app.pid_symbols = crate::pid::symbols::SymbolLibrary::blocked("缺少项目版本".into());
    studio(&mut app, Studio::SaveRevision);
    assert!(app.pid_shell.assets_studio.editor_error.is_some());
    assert!(!file.exists());
}

#[test]
fn separate_revision_preserves_placed_geometry_ports_author_and_undo_after_dwg_reopen() {
    use crate::pid::persist::PidAuthor;
    use crate::pid::symbols::placed_ports;
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let _ = app.update(AppMessage::TabNew);
    let block = create(&mut app, "原位阀");
    let command = app.dispatch_command(&format!("PIDINSERT {block}"));
    app.drive_headless_task(command).unwrap();
    let point = glam::DVec3::new(85., 120., 0.);
    let i = app.active_tab;
    app.tabs[i].last_cursor_world = point;
    let task = app.feed_command(crate::command::StepInput::Point(point));
    app.drive_headless_task(task).unwrap();
    let task = app.feed_command(crate::command::StepInput::Enter);
    app.drive_headless_task(task).unwrap();
    let snapshot = |doc: &document::Document| {
        let insert = doc
            .model_space_entities()
            .find_map(|e| match e {
                document::EntityType::Insert(ins) if ins.block_name == block => {
                    Some((e.common().handle, ins))
                }
                _ => None,
            })
            .unwrap();
        (
            PidAuthor::load(doc, insert.0).unwrap(),
            placed_ports(doc, insert.1),
            doc.entities_in_block(&block).count(),
        )
    };
    let camera = app.tabs[i].scene.camera.clone();
    camera.borrow_mut().target = glam::DVec3::new(441., -17., 0.);
    camera.borrow_mut().distance = 133.5;
    let original = snapshot(&app.tabs[i].scene.document);
    assert_eq!(original.1.len(), 2);
    let before = (
        app.tabs[i].id,
        app.tabs[i].dirty,
        app.tabs[i].history.undo_stack.len(),
    );
    let names = app.pid_symbols.block_names();
    let _ = app.show_pid_screen(super::PidScreen::AssetSymbols);
    studio(&mut app, Studio::EditCustomSymbol(block.clone()));
    studio(
        &mut app,
        Studio::DraftPresetChanged(ShapePreset::InstrumentBubble),
    );
    studio(&mut app, Studio::ToggleDraftTwoPorts(false));
    studio(&mut app, Studio::DraftNameChanged("另存阀".into()));
    save_revision(&mut app);
    assert_eq!(app.pid_symbols.block_names(), names);
    assert_eq!(snapshot(&app.tabs[i].scene.document), original);
    studio(&mut app, Studio::GoToEditor);
    assert_eq!(app.active_tab, i);
    assert_eq!(
        (
            app.tabs[i].id,
            app.tabs[i].dirty,
            app.tabs[i].history.undo_stack.len()
        ),
        before
    );
    let view = app.tabs[i].scene.camera.borrow();
    assert_eq!(view.target, glam::DVec3::new(441., -17., 0.));
    assert_eq!(view.distance, 133.5);
    drop(view);
    let dwg = root.0.join("revision.dwg");
    crate::io::save(&app.tabs[i].scene.document, &dwg).unwrap();
    let restored = crate::io::load_file(&dwg).unwrap();
    assert_eq!(snapshot(&restored), original);
}

#[test]
fn pending_revision_never_becomes_a_palette_command_or_batch_target() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let block = create(&mut app, "可用旧件");
    let names = app.pid_symbols.block_names();
    studio(&mut app, Studio::EditCustomSymbol(block.clone()));
    studio(&mut app, Studio::DraftNameChanged("未核件".into()));
    save_revision(&mut app);
    let mut app = launch(&root.0);
    let _ = app.update(AppMessage::TabNew);
    let _ = app.show_pid_screen(super::PidScreen::AssetSymbols);
    assert_eq!(app.pid_symbols.block_names(), names);
    let pending = format!("pending:{block}:1");
    for id in [pending.as_str(), "未核件"] {
        assert!(app.pid_symbols.symbol(id).is_none());
        studio(&mut app, Studio::InsertIntoEditor(id.into()));
        assert_eq!(
            app.pid_shell.current(),
            Some(super::PidScreen::AssetSymbols)
        );
        let task = app.dispatch_command(&format!("PIDINSERT {id}"));
        app.drive_headless_task(task).unwrap();
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        let batch =
            app.control_pid_insert_batch(&serde_json::json!({"symbol":id,"points":[[2,3],[4,5]]}));
        let err = batch.expect_err("batch must reject the pending symbol");
        assert_eq!(err["code"], "unknown_symbol", "{err}");
        assert_eq!(
            app.pid_symbols
                .symbol_instance_count(&app.tabs[app.active_tab].scene.document),
            0
        );
    }
}

#[test]
fn replaced_draft_and_retired_source_cannot_receive_old_editor_actions() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let block = create(&mut app, "换版前");
    studio(&mut app, Studio::EditCustomSymbol(block.clone()));
    let old = app.pid_shell.assets_studio.generation;
    let tab = app.tabs.get(app.active_tab).map(|t| t.id);
    let screen = app.pid_shell.current();
    let generation = app.pid_shell.input_generation;
    studio(&mut app, Studio::CloseEditor);
    studio(&mut app, Studio::EditCustomSymbol(block.clone()));
    studio(&mut app, Studio::DraftNameChanged("继续编辑".into()));
    for action in [
        Studio::DraftNameChanged("错误草稿".into()),
        Studio::SaveCustomSymbol,
        Studio::SaveRevision,
        Studio::CloseEditor,
    ] {
        studio(
            &mut app,
            Studio::DraftAction {
                draft: old,
                tab,
                screen,
                generation,
                action: Box::new(action),
            },
        );
    }
    assert!(app.pid_shell.assets_studio.editor_open);
    assert_eq!(app.pid_shell.assets_studio.draft_name, "继续编辑");
    assert!(!root.0.join("custom-revisions.json").exists());
    save_revision(&mut app);
    studio(&mut app, Studio::EditCustomSymbol(block.clone()));
    studio(&mut app, Studio::DraftNameChanged("换版后".into()));
    studio(&mut app, Studio::SaveCustomSymbol);
    let mut app = launch(&root.0);
    studio(&mut app, Studio::OpenRevision(block.clone(), 1));
    assert!(!app.pid_shell.assets_studio.editor_open);
    assert!(app
        .pid_shell
        .assets_studio
        .notice
        .as_deref()
        .unwrap()
        .contains("原符号已变更"));
    assert_eq!(app.pid_symbols.symbol(&block).unwrap().label, "换版后");
}

#[test]
fn two_sources_cannot_claim_the_same_pending_label_or_create_an_ambiguous_local_symbol() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let first = create(&mut app, "阀甲");
    let second = create(&mut app, "阀乙");
    studio(&mut app, Studio::EditCustomSymbol(first));
    studio(&mut app, Studio::DraftNameChanged("待审 A".into()));
    save_revision(&mut app);
    let path = root.0.join("custom-revisions.json");
    let before = fs::read(&path).unwrap();
    studio(&mut app, Studio::EditCustomSymbol(second));
    studio(&mut app, Studio::DraftNameChanged(" 待审 a ".into()));
    studio(&mut app, Studio::SaveRevision);
    assert!(app.pid_shell.assets_studio.editor_error.is_some());
    assert_eq!(fs::read(&path).unwrap(), before);
    studio(&mut app, Studio::CloseEditor);
    studio(&mut app, Studio::OpenNewSymbol);
    studio(&mut app, Studio::DraftNameChanged("待审 A".into()));
    studio(&mut app, Studio::SaveCustomSymbol);
    assert!(app.pid_shell.assets_studio.editor_error.is_some());
}

#[test]
fn stale_revision_cannot_be_mistaken_for_a_new_source_at_the_same_block() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let block = create(&mut app, "合成原件");
    studio(&mut app, Studio::EditCustomSymbol(block.clone()));
    studio(&mut app, Studio::DraftNameChanged("待审副本".into()));
    save_revision(&mut app);
    let path = root.0.join("custom-revisions.json");
    let before = fs::read(&path).unwrap();
    let mut doc: serde_json::Value = serde_json::from_slice(&before).unwrap();
    let mut revision = doc["settings"]["revisions"][0].clone();
    revision["source"]["label"] = "不存在的同号原件".into();
    revision["number"] = 2.into();
    revision["parent"] = 1.into();
    doc["settings"]["revisions"]
        .as_array_mut()
        .unwrap()
        .push(revision);
    let tampered = serde_json::to_vec(&doc).unwrap();
    fs::write(&path, &tampered).unwrap();
    let mut app = launch(&root.0);
    studio(&mut app, Studio::EditCustomSymbol(block.clone()));
    studio(&mut app, Studio::DraftNameChanged("第三件".into()));
    studio(&mut app, Studio::SaveRevision);
    assert!(app.pid_shell.assets_studio.editor_error.is_some());
    assert_eq!(fs::read(&path).unwrap(), tampered);
    assert_eq!(app.pid_symbols.symbol(&block).unwrap().label, "合成原件");
}

#[test]
fn different_windows_cannot_reuse_a_label_reserved_after_the_editor_opened() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut first = launch(&root.0);
    let block = create(&mut first, "合成原阀");
    let mut second = launch(&root.0);
    studio(&mut first, Studio::EditCustomSymbol(block));
    studio(&mut first, Studio::DraftNameChanged("已占用新名".into()));
    save_revision(&mut first);
    let path = root.0.join("custom-symbols.json");
    let before = fs::read(&path).unwrap();
    studio(&mut second, Studio::OpenNewSymbol);
    studio(&mut second, Studio::DraftNameChanged("已占用新名".into()));
    studio(&mut second, Studio::SaveCustomSymbol);
    assert!(second.pid_shell.assets_studio.editor_error.is_some());
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn second_window_cannot_save_a_revision_using_a_new_local_symbol_name() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut first = launch(&root.0);
    let block = create(&mut first, "合成原阀");
    let mut second = launch(&root.0);
    studio(&mut second, Studio::EditCustomSymbol(block));
    studio(&mut second, Studio::DraftNameChanged("新增同名阀".into()));
    create(&mut first, "新增同名阀");
    studio(&mut second, Studio::SaveRevision);
    assert!(second.pid_shell.assets_studio.editor_error.is_some());
    assert!(!root.0.join("custom-revisions.json").exists());
}

#[test]
fn competing_workshop_writer_blocks_both_files_until_release() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let block = create(&mut app, "并发原件");
    let path = root.0.join("custom-symbols.json");
    let original = fs::read(&path).unwrap();
    let gate = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.0.join("custom-symbols.lock"))
        .unwrap();
    gate.try_lock().unwrap();
    studio(&mut app, Studio::EditCustomSymbol(block.clone()));
    studio(&mut app, Studio::DraftNameChanged("并发候选".into()));
    studio(&mut app, Studio::SaveRevision);
    assert!(!root.0.join("custom-revisions.json").exists());
    studio(&mut app, Studio::SaveCustomSymbol);
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(app.pid_symbols.symbol(&block).unwrap().label, "并发原件");
    assert!(app.pid_shell.assets_studio.editor_open);
    drop(gate);
    save_revision(&mut app);
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn invalid_revision_history_does_not_publish_a_forged_or_missing_source() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let block = create(&mut app, "合成原件");
    studio(&mut app, Studio::EditCustomSymbol(block.clone()));
    save_revision(&mut app);
    let path = root.0.join("custom-revisions.json");
    let value: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for (field, replacement) in [
        ("parent", serde_json::json!(1)),
        ("number", serde_json::json!(0)),
        ("label", serde_json::json!("  ")),
        ("number", serde_json::json!(2)),
    ] {
        let mut doc = value.clone();
        doc["settings"]["revisions"][0][field] = replacement;
        let bytes = serde_json::to_vec(&doc).unwrap();
        fs::write(&path, &bytes).unwrap();
        let mut app = launch(&root.0);
        studio(&mut app, Studio::OpenRevision(block.clone(), 1));
        assert!(!app.pid_shell.assets_studio.editor_open);
        studio(&mut app, Studio::SaveRevision);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(app.pid_symbols.symbol(&block).unwrap().label, "合成原件");
    }
}

fn click_label(app: &OpenCADStudio, label: &str, rules: bool) -> Vec<AppMessage> {
    let view = if rules {
        crate::app::pid_shell::tag_rules::view(app)
    } else {
        super::view(app)
    };
    let mut ui = iced_test::Simulator::new(view);
    ui.click(label).expect("visible workshop action");
    ui.into_messages().collect()
}

#[test]
fn revision_cancel_and_readonly_rule_controls_in_both_themes() {
    let _guard = crate::headless_ui_lock();
    for theme in [
        crate::ui::style::pid_tokens::PidTheme::Light,
        crate::ui::style::pid_tokens::PidTheme::Dark,
    ] {
        let root = Scratch::new();
        let mut app = launch(&root.0);
        app.pid_shell.theme = theme;
        let block = create(&mut app, "点击合成阀");
        studio(&mut app, Studio::EditCustomSymbol(block.clone()));
        let save = click_label(&app, "另存修订", false);
        assert_eq!(save.len(), 1);
        for msg in click_label(&app, "← 返回元件目录", false) {
            let _ = app.update(msg);
        }
        assert!(!app.pid_shell.assets_studio.editor_open);
        studio(&mut app, Studio::EditCustomSymbol(block));
        for msg in save {
            let _ = app.update(msg);
        }
        let path = root.0.join("custom-revisions.json");
        assert!(!path.exists());
        for msg in click_label(&app, "另存修订", false) {
            let _ = app.update(msg);
        }
        assert!(path.exists());
        app.read_only = true;
        assert!(click_label(&app, "恢复默认规则", true).is_empty());
        app.read_only = false;
        assert_eq!(click_label(&app, "恢复默认规则", true).len(), 1);
    }
}

#[test]
fn preview_and_rules_remain_navigable_but_read_only_actions_are_disabled() {
    use crate::app::pid_shell::tag_rules::RuleTab;
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let block = create(&mut app, "只读控件");
    app.read_only = true;
    studio(&mut app, Studio::SelectSymbol(block.clone()));
    assert!(click_label(&app, "插入到画布", false).is_empty());
    assert!(click_label(&app, "新建自定义符号", false).is_empty());
    studio(&mut app, Studio::EditCustomSymbol(block));
    assert!(click_label(&app, "另存修订", false).is_empty());
    assert!(click_label(&app, "保存并同步库", false).is_empty());
    assert_eq!(click_label(&app, "← 返回元件目录", false).len(), 1);
    rule(&mut app, Rule::SwitchTab(RuleTab::DrcSwitches));
    rule(&mut app, Rule::QueryChanged("DR-009".into()));
    assert!(has_text(
        crate::app::pid_shell::tag_rules::view(&app),
        "当前图纸只读，请切换到可编辑图纸后再修改规则。"
    ));
    assert!(!root.0.join("engineering-rules.json").exists());
}

#[test]
fn archived_revision_cannot_be_saved_as_a_placeable_copy_even_after_another_edit() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let block = create(&mut app, "第一版");
    studio(&mut app, Studio::EditCustomSymbol(block.clone()));
    studio(&mut app, Studio::DraftNameChanged("仅供审核".into()));
    save_revision(&mut app);
    open_revision(&mut app, &block, 1);
    assert!(!has_text(super::view(&app), "保存并同步库"));
    studio(&mut app, Studio::DraftNameChanged("再改".into()));
    studio(
        &mut app,
        Studio::DraftPresetChanged(ShapePreset::InstrumentBubble),
    );
    save_revision(&mut app);
    open_revision(&mut app, &block, 1);
    studio(&mut app, Studio::SaveCustomSymbol);
    assert_eq!(app.pid_symbols.symbol(&block).unwrap().label, "第一版");
    studio(&mut app, Studio::CloseEditor);
    studio(&mut app, Studio::EditCustomSymbol(block.clone()));
    studio(&mut app, Studio::DraftNameChanged("仅供审核".into()));
    studio(&mut app, Studio::SaveCustomSymbol);
    assert!(app.pid_shell.assets_studio.editor_error.is_some());
    assert_eq!(app.pid_symbols.symbol(&block).unwrap().label, "第一版");
}

#[test]
fn a_changed_source_cannot_attach_an_old_revision_to_a_new_local_block() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut first = launch(&root.0);
    let block = create(&mut first, "换版前阀");
    studio(&mut first, Studio::EditCustomSymbol(block.clone()));
    studio(
        &mut first,
        Studio::DraftNameChanged("换版前的待审件".into()),
    );
    save_revision(&mut first);
    let path = root.0.join("custom-revisions.json");
    let original = fs::read(&path).unwrap();
    let mut other = launch(&root.0);
    studio(&mut other, Studio::EditCustomSymbol(block.clone()));
    studio(
        &mut other,
        Studio::DraftPresetChanged(ShapePreset::InstrumentBubble),
    );
    studio(&mut other, Studio::SaveCustomSymbol);
    open_revision(&mut first, &block, 1);
    studio(&mut first, Studio::SaveRevision);
    assert!(first.pid_shell.assets_studio.editor_error.is_some());
    assert_eq!(fs::read(&path).unwrap(), original);
    let mut app = launch(&root.0);
    studio(&mut app, Studio::OpenRevision(block, 1));
    assert!(!app.pid_shell.assets_studio.editor_open);
}

#[test]
fn a_stale_editor_cannot_apply_a_revision_after_leaving_the_workshop() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let _ = app.update(AppMessage::TabNew);
    let _ = app.show_pid_screen(super::PidScreen::AssetSymbols);
    let block = create(&mut app, "跨页原件");
    studio(&mut app, Studio::EditCustomSymbol(block));
    let late = click_label(&app, "另存修订", false);
    assert_eq!(late.len(), 1);
    studio(&mut app, Studio::GoToEditor);
    for message in late {
        let _ = app.update(message);
    }
    assert!(!root.0.join("custom-revisions.json").exists());
}

#[test]
fn pending_revision_label_does_not_become_a_new_symbol_when_the_project_changes() {
    let _guard = crate::headless_ui_lock();
    let root = Scratch::new();
    let mut app = launch(&root.0);
    let _ = app.update(AppMessage::TabNew);
    let _ = app.show_pid_screen(super::PidScreen::AssetSymbols);
    let block = create(&mut app, "跨图原件");
    studio(&mut app, Studio::EditCustomSymbol(block));
    let late = click_label(&app, "另存修订", false);
    assert_eq!(late.len(), 1);
    let _ = app.update(AppMessage::TabNew);
    for message in late {
        let _ = app.update(message);
    }
    assert!(!root.0.join("custom-revisions.json").exists());
}
