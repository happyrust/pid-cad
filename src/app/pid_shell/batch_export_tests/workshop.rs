//! #290 uses the existing headless DXF builder, synthetic catalogue, real
//! project picker and in-process review API. No environment catalogue or media.
use super::*;
use crate::app::pid_shell::mapping::Message as Map;
use crate::io::pid_convert::mapping::{
    self as model,
    workshop::{Action, Workshop},
    Choice, Scope, Store,
};
use crate::pid::{engineering, master_data};

fn command(app: &mut OpenCADStudio, name: &str) {
    use command_palette::Message as Palette;
    for msg in [
        Palette::Open,
        Palette::QueryChanged(format!("> {name}")),
        Palette::Submit,
    ] {
        let task = app.update(AppMessage::PidShell(Message::CommandPalette(msg)));
        app.drive_headless_task(task).unwrap();
    }
}

fn act(app: &mut OpenCADStudio, seq: impl IntoIterator<Item = Map>) {
    for action in seq {
        issue_278_action(app, action);
    }
}

fn select_project(app: &mut OpenCADStudio, dir: &Path, file: &Path) {
    use assets_studio::project::Action as Pick;
    let old = engineering::pin(dir).unwrap();
    for action in [
        Pick::Chosen(Some(dir.to_owned()), Some(file.to_owned())),
        Pick::Confirm,
    ] {
        if matches!(action, Pick::Confirm) {
            assert_eq!(engineering::pin(dir).unwrap(), old);
        }
        let task = app.update(AppMessage::PidShell(Message::AssetsStudio(
            assets_studio::Message::Library(action),
        )));
        app.drive_headless_task(task).unwrap();
    }
    let pin = engineering::pin(dir).unwrap().unwrap();
    assert_eq!(app.pid_symbols.catalogue().unwrap().revision, pin.revision);
    engineering::verify(dir, &app.pid_symbols).unwrap();
    act(app, [Map::Refresh]);
}

fn project(dir: &Path) {
    master_data::write_project_file(
        dir,
        &master_data::defaults(&crate::pid::valve::profile().standard),
        None,
    )
    .unwrap();
}

#[test]
fn issue_290_request_from_saved_missing_does_not_write_the_drawing() {
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let path = dir.drawing("request");
    let original = fs::read(&path).unwrap();
    project(&dir.0);
    let mut app = launched_default();
    review_first(&mut app, &path);
    let rows = &app.pid_shell.batch_convert.mapping_sources;
    let pos = rows.iter().position(|s| s.is_review_valve()).unwrap();
    let row = rows[pos].clone();
    assert!(row.valve_hold.is_none(), "{row:?}");
    assert!(model::project_root(rows).is_some());
    act(
        &mut app,
        [
            Map::FromReview,
            Map::Select(pos),
            Map::Range(Scope::Sheet),
            Map::Intent("same title".into()),
            Map::Reason("仅在合成工程核验申请".into()),
            Map::Missing,
            Map::Commit,
        ],
    );
    let file = path.with_file_name("request.dxf.mapping.json");
    let saved = || Store::open(file.clone()).unwrap().data;
    command(&mut app, "PIDPARTREQUEST");
    assert!(!file.exists());
    act(&mut app, [Map::Save]);
    assert!(matches!(
        saved().book.get(&row).map(|d| &d.choice),
        Some(Choice::Missing { .. })
    ));
    assert!(saved().workshop.is_empty());
    let before = fs::read(&file).unwrap();
    app.read_only = true;
    command(&mut app, "PIDPARTREQUEST");
    assert_eq!(before, fs::read(&file).unwrap());
    app.read_only = false;
    command(&mut app, "PIDPARTREQUEST");
    assert_eq!(
        saved().workshop.requests().len(),
        1,
        "{:?} {row:?}",
        collect_all_texts(&app)
    );
    let once = fs::read(&file).unwrap();
    command(&mut app, "PIDPARTREQUEST");
    assert_eq!(once, fs::read(&file).unwrap());
    assert!(says(&app, "待受理"));
    command(&mut app, "PIDPARTDRAFT");
    assert_eq!(app.pid_shell.current(), Some(PidScreen::AssetSymbols));
    assert!(app.pid_shell.assets_studio.editor_open);
    assert_eq!(app.pid_shell.assets_studio.draft_name, "same title");
    app.pid_shell.assets_studio.draft_name = "尚未保存".into();
    assert!(app.show_pid_screen(PidScreen::LegendMapping));
    command(&mut app, "PIDPARTDRAFT");
    assert_eq!(app.pid_shell.assets_studio.draft_name, "尚未保存");
    assert_eq!(original, fs::read(&path).unwrap());
    assert_eq!(once, fs::read(&file).unwrap());
    assert!(engineering::pin(&dir.0).unwrap().is_none());
}

struct Case {
    app: OpenCADStudio,
    paths: Vec<PathBuf>,
    originals: Vec<Vec<u8>>,
    rows: Vec<model::Source>,
    file: PathBuf,
    candidate: PathBuf,
    id: String,
    submitted: Workshop,
    tab: usize,
    dir: Scratch,
}

impl Case {
    fn new() -> Self {
        let dir = Scratch::new();
        project(&dir.0);
        let paths: Vec<_> = (1..=5).map(|i| dir.drawing(&format!("part-{i}"))).collect();
        let originals = paths.iter().map(|p| fs::read(p).unwrap()).collect();
        let mut app = launched_default();
        recognize(&mut app, &paths);
        let task = batch_convert::update(&mut app, Batch::OpenForReview(0));
        app.drive_headless_task(task).unwrap();
        let tab = app.active_tab;
        assert_eq!(app.tabs[tab].current_path.as_ref(), Some(&paths[0]));
        let rows = app.pid_shell.batch_convert.mapping_sources.clone();
        assert_eq!(rows.len(), 5, "{rows:?}");
        assert!(rows.iter().all(|r| r.is_review_valve()
            && r.group() == rows[0].group()
            && r.valve_hold.is_none()));
        let file = dir.0.join(".autopid-batch-mapping.json");
        act(
            &mut app,
            [
                Map::FromBatch,
                Map::Select(4),
                Map::Range(Scope::One),
                Map::Intent("same title".into()),
                Map::Reason("保留单件选择".into()),
                Map::Missing,
                Map::Commit,
                Map::Select(3),
                Map::Range(Scope::One),
                Map::Reason("保留忽略".into()),
                Map::Ignore,
                Map::Commit,
                Map::Select(0),
                Map::Range(Scope::Batch),
                Map::Intent("same title".into()),
                Map::Reason("合成申请".into()),
                Map::Missing,
                Map::Commit,
                Map::Save,
            ],
        );
        command(&mut app, "PIDPARTREQUEST");
        let (id, mut submitted) = app.pid_shell.mapping.workshop_request(&app).unwrap();
        assert_eq!(submitted, Store::open(file.clone()).unwrap().data.workshop);
        assert_eq!(
            submitted.requests().len(),
            1,
            "{:?} {:?}",
            collect_all_texts(&app),
            rows[0]
        );
        let req = &submitted.requests()[&id];
        assert_eq!(req.instances().len(), 3);
        assert_eq!(req.kind(), "VALVE_BALL");
        let candidate = dir.0.join("reviewed-synthetic.json");
        engineering::valve_tests::with_valve_project(|_, root| {
            engineering::export_to(root, &candidate).unwrap()
        });
        let lib = engineering::load(&fs::read_to_string(&candidate).unwrap()).unwrap();
        let selected = model::targets(&lib)
            .into_iter()
            .find(|t| {
                lib.reference(&t.block)
                    .is_some_and(|e| e.path == rows[0].symbol.replace('\\', "/"))
            })
            .unwrap();
        submitted
            .submit(&id, &lib, &selected, "synthetic-author", "仅测试用合成修订")
            .unwrap();
        Self {
            app,
            paths,
            originals,
            rows,
            file,
            candidate,
            id,
            submitted,
            tab,
            dir,
        }
    }
    fn receive(&mut self, w: &Workshop) {
        act(&mut self.app, [Map::WorkshopResult(Box::new(w.clone()))]);
    }
    fn decision(&self, action: Action) -> Workshop {
        let mut result = self.submitted.clone();
        result
            .review(&self.id, 1, action, "synthetic-reviewer", "仅用于合成夹具")
            .unwrap();
        result
    }
    fn install(&mut self) {
        select_project(&mut self.app, &self.dir.0, &self.candidate);
    }
    fn saved(&self) -> model::File {
        Store::open(self.file.clone()).unwrap().data
    }
    fn original(&self) {
        for (path, bytes) in self.paths.iter().zip(&self.originals) {
            assert_eq!(&fs::read(path).unwrap(), bytes)
        }
    }
    fn check_applied(&self, ids: &[usize]) {
        for (i, row) in self.rows.iter().enumerate() {
            let current = self.app.pid_shell.mapping.snapshot(&row.path);
            let binding = current
                .as_deref()
                .and_then(|doc| model::bound(doc, row.handle));
            assert_eq!(binding.is_some(), ids.contains(&i), "index {i}");
            if let Some(d) = binding {
                assert!(model::binding_matches(current.as_deref().unwrap(), row, &d));
                assert!(d.reason.contains(&self.id));
            }
        }
        let doc = &self.app.tabs[self.tab].scene.document;
        assert_eq!(
            model::bound(doc, self.rows[0].handle).is_some(),
            ids.contains(&0)
        );
        self.original();
    }
    fn preview(&mut self) {
        command(&mut self.app, "PIDPARTPREVIEW");
    }
}

#[test]
fn issue_290_reviewed_revision_preview_selected_commit_undo_and_reopen() {
    let _one = crate::headless_ui_lock();
    let mut case = Case::new();
    let before = case.saved().book;
    let approved = case.decision(Action::Approve);
    case.receive(&approved);
    case.preview();
    assert!(!says(&case.app, "确认应用"));
    assert!(engineering::pin(&case.dir.0).unwrap().is_none());
    case.install();
    let locked = engineering::pin(&case.dir.0).unwrap().unwrap();
    act(&mut case.app, [Map::Select(0), Map::Range(Scope::Batch)]);
    case.preview();
    assert!(
        says(&case.app, "本次选中 3 处"),
        "{:?}",
        collect_all_texts(&case.app)
    );
    assert!(says(&case.app, &locked.revision[..12]));
    case.check_applied(&[]);
    issue_278_click(&mut case.app, "取消");
    act(&mut case.app, [Map::Commit]);
    case.check_applied(&[]);
    case.preview();
    let live = PidAuthor::load(
        &case.app.tabs[case.tab].scene.document,
        document::Handle::new(case.rows[0].handle),
    );
    let dirty = case.app.tabs[case.tab].dirty;
    let serial = case.app.pid_shell.mapping.serial;
    issue_278_click(&mut case.app, "确认应用");
    assert_ne!(serial, case.app.pid_shell.mapping.serial);
    case.check_applied(&[0, 1, 2]);
    assert_eq!(before, case.saved().book);
    issue_278_click(&mut case.app, "暂存草稿");
    let saved = case.saved().book;
    for (i, row) in case.rows.iter().enumerate() {
        if i < 3 {
            assert!(
                matches!(saved.get(row).map(|d|&d.choice),Some(Choice::Bound(t)) if t.kind=="VALVE_BALL")
            );
        } else {
            assert_eq!(saved.get(row), before.get(row));
        }
    }
    issue_278_click(&mut case.app, "撤销");
    case.check_applied(&[]);
    assert_eq!(dirty, case.app.tabs[case.tab].dirty);
    assert_eq!(
        live,
        PidAuthor::load(
            &case.app.tabs[case.tab].scene.document,
            document::Handle::new(case.rows[0].handle)
        )
    );
    act(&mut case.app, [Map::Save]);
    assert_eq!(case.saved().book, before);
    assert_eq!(case.saved().workshop, approved);
    act(&mut case.app, [Map::Select(0), Map::Range(Scope::Batch)]);
    command(&mut case.app, "PIDPARTMARK");
    command(&mut case.app, "PIDPARTMARK");
    case.preview();
    assert!(says(&case.app, "已取消全部选择"));
    command(&mut case.app, "PIDPARTMARK");
    command(&mut case.app, "PIDPARTCLEAR");
    case.preview();
    assert!(says(&case.app, "已取消全部选择"));
    assert!(!says(&case.app, "确认应用"));
    for i in [0, 2] {
        act(&mut case.app, [Map::Select(i)]);
        command(&mut case.app, "PIDPARTMARK");
    }
    case.preview();
    assert!(
        says(&case.app, "本次选中 2 处"),
        "{:?}",
        collect_all_texts(&case.app)
    );
    act(&mut case.app, [Map::Commit, Map::Save]);
    case.check_applied(&[0, 2]);
    let partial = case.saved().book;
    assert_eq!(partial.get(&case.rows[1]), before.get(&case.rows[1]));
    act(&mut case.app, [Map::Reload]);
    assert_eq!(case.saved().book, partial);
    case.check_applied(&[0, 2]);
    act(&mut case.app, [Map::Select(1)]);
    case.preview();
    assert!(!says(&case.app, "确认应用"));
    assert!(says(&case.app, "工坊"));
    let (remaining, packet) = case
        .app
        .pid_shell
        .mapping
        .workshop_request(&case.app)
        .unwrap();
    assert_eq!(remaining, case.id);
    assert_eq!(packet, approved);
    case.receive(&approved);
    act(&mut case.app, [Map::Range(Scope::Batch)]);
    case.preview();
    assert!(says(&case.app, "可补绑 1 处，本次选中 1 处"));
    act(&mut case.app, [Map::Commit]);
    case.check_applied(&[0, 1, 2]);
    act(&mut case.app, [Map::Undo]);
    case.check_applied(&[0, 2]);
    assert_eq!(partial, case.saved().book);
    case.original();
}

#[test]
fn issue_290_review_rejection_and_withdrawal_cannot_be_overridden() {
    let _one = crate::headless_ui_lock();
    for action in [Action::Reject, Action::Return, Action::Withdraw] {
        let mut case = Case::new();
        let before = case.saved().book;
        let approved = case.decision(Action::Approve);
        let submitted = case.submitted.clone();
        case.receive(&submitted);
        case.install();
        case.preview();
        assert!(says(&case.app, "待审核"));
        if action == Action::Withdraw {
            case.receive(&approved);
            case.preview();
            assert!(says(&case.app, "确认应用"));
            let mut revoked = approved.clone();
            revoked
                .review(
                    &case.id,
                    2,
                    Action::Withdraw,
                    "synthetic-reviewer",
                    "测试撤回",
                )
                .unwrap();
            case.receive(&revoked);
        } else {
            let refused = case.decision(action);
            case.receive(&refused);
        }
        act(&mut case.app, [Map::Commit]);
        case.preview();
        assert!(!says(&case.app, "确认应用"));
        let bytes = fs::read(&case.file).unwrap();
        case.receive(&approved);
        assert!(says(&case.app, "审核历史冲突"));
        case.preview();
        act(&mut case.app, [Map::Commit]);
        assert_eq!(bytes, fs::read(&case.file).unwrap());
        assert_eq!(case.saved().book, before);
        case.check_applied(&[]);
    }
}

#[test]
fn issue_290_stale_review_or_source_never_partially_changes_the_batch() {
    let _one = crate::headless_ui_lock();
    let mut case = Case::new();
    let approved = case.decision(Action::Approve);
    case.receive(&approved);
    case.install();
    let bytes = fs::read(&case.file).unwrap();
    act(&mut case.app, [Map::Select(0), Map::Range(Scope::Batch)]);
    case.preview();
    assert!(says(&case.app, "确认应用"));
    case.app.read_only = true;
    act(&mut case.app, [Map::Commit]);
    case.check_applied(&[]);
    case.app.read_only = false;
    case.preview();
    let candidate = fs::read_to_string(&case.candidate).unwrap();
    fs::write(&case.candidate, format!("{candidate}\n")).unwrap();
    let pins = engineering::preview(&case.dir.0, &case.candidate, false).unwrap();
    let other = engineering::install(&case.dir.0, &case.candidate, false, &pins).unwrap();
    assert_eq!(
        model::targets(&other),
        model::targets(&case.app.pid_symbols)
    );
    act(&mut case.app, [Map::Commit, Map::Refresh]);
    case.preview();
    assert!(!says(&case.app, "确认应用"));
    case.check_applied(&[]);
    fs::write(&case.candidate, candidate).unwrap();
    case.install();
    // Refresh restores the conservative per-valve scope. A change to
    // another drawing must block the whole operation only when selected.
    case.preview();
    assert!(
        says(&case.app, "本次选中 1 处"),
        "{:?}",
        collect_all_texts(&case.app)
    );
    act(&mut case.app, [Map::Cancel, Map::Range(Scope::Batch)]);
    case.preview();
    assert!(
        says(&case.app, "本次选中 3 处"),
        "{:?}",
        collect_all_texts(&case.app)
    );
    assert!(says(&case.app, "确认应用"));
    fs::write(&case.paths[2], b"new version").unwrap();
    act(&mut case.app, [Map::Commit]);
    assert!(
        says(&case.app, "换版"),
        "{:?}",
        collect_all_texts(&case.app)
    );
    fs::write(&case.paths[2], &case.originals[2]).unwrap();
    case.check_applied(&[]);
    case.preview();
    fs::write(&case.file, b"{").unwrap();
    act(&mut case.app, [Map::Commit]);
    assert_eq!(fs::read(&case.file).unwrap(), b"{");
    fs::write(&case.file, &bytes).unwrap();
    case.check_applied(&[]);
    assert_eq!(fs::read(&case.file).unwrap(), bytes);
}

#[test]
fn issue_290_receipt_is_session_local_and_readonly_cannot_accept_results() {
    let _one = crate::headless_ui_lock();
    let mut case = Case::new();
    let approved = case.decision(Action::Approve);
    let before = fs::read(&case.file).unwrap();
    case.app.collab.readonly = true;
    case.receive(&approved);
    assert!(says(&case.app, "只读"));
    case.app.collab.readonly = false;
    assert_eq!(fs::read(&case.file).unwrap(), before);
    case.receive(&approved);
    let reviewed = fs::read(&case.file).unwrap();
    case.receive(&approved);
    assert_eq!(fs::read(&case.file).unwrap(), reviewed);
    command(&mut case.app, "PIDPARTSTATUS");
    assert!(says(&case.app, "已获准"));
    case.install();
    act(&mut case.app, [Map::Select(0), Map::Range(Scope::Batch)]);
    case.preview();
    assert!(says(&case.app, "本次选中 3 处"));
    // A rejected external update cancels any old preview, including one
    // based on a still-valid persisted approval in this same project.
    case.receive(&Workshop::default());
    act(&mut case.app, [Map::Commit]);
    case.check_applied(&[]);
    case.preview();
    assert!(says(&case.app, "工坊"));
    assert!(!says(&case.app, "确认应用"));
    case.receive(&approved);
    act(&mut case.app, [Map::Reload]);
    case.preview();
    assert!(!says(&case.app, "确认应用"));
    command(&mut case.app, "PIDPARTSTATUS");
    assert!(says(&case.app, "须由工坊重新核对"));
    assert_eq!(reviewed, fs::read(&case.file).unwrap());
    case.check_applied(&[]);
}

#[test]
fn issue_290_palette_click_and_unselected_source_are_independent() {
    let _one = crate::headless_ui_lock();
    let mut case = Case::new();
    let approved = case.decision(Action::Approve);
    case.receive(&approved);
    case.install();
    act(&mut case.app, [Map::Select(0), Map::Range(Scope::One)]);
    let _ = case
        .app
        .update(AppMessage::ShortcutPressed("CTRL+K".into()));
    assert!(case.app.pid_shell.command_palette.open);
    let _ = case
        .app
        .update(AppMessage::PidShell(Message::CommandPalette(
            command_palette::Message::QueryChanged("> 预览获准补绑".into()),
        )));
    assert!(says(&case.app, "PIDPARTPREVIEW"));
    issue_278_click(&mut case.app, "> PIDPARTPREVIEW");
    assert!(!case.app.pid_shell.command_palette.open);
    assert!(says(&case.app, "本次选中 1 处"));
    fs::write(&case.paths[2], b"untouched other drawing").unwrap();
    issue_278_click(&mut case.app, "确认应用");
    assert_eq!(
        fs::read(&case.paths[2]).unwrap(),
        b"untouched other drawing"
    );
    fs::write(&case.paths[2], &case.originals[2]).unwrap();
    case.check_applied(&[0]);
    act(&mut case.app, [Map::Undo]);
    case.check_applied(&[]);
}

#[test]
fn issue_290_repeated_receipt_and_cancel_preserve_the_reviewed_subset() {
    let _one = crate::headless_ui_lock();
    let mut case = Case::new();
    let approved = case.decision(Action::Approve);
    case.receive(&approved);
    case.install();
    act(&mut case.app, [Map::Select(0), Map::Range(Scope::Batch)]);
    command(&mut case.app, "PIDPARTMARK");
    case.preview();
    assert!(says(&case.app, "本次选中 1 处"));
    let bytes = fs::read(&case.file).unwrap();
    case.receive(&approved);
    assert_eq!(bytes, fs::read(&case.file).unwrap());
    assert!(!says(&case.app, "确认应用"));
    case.preview();
    assert!(
        says(&case.app, "本次选中 1 处"),
        "duplicate receipt changed the selection"
    );
    issue_278_click(&mut case.app, "取消");
    case.preview();
    assert!(
        says(&case.app, "本次选中 1 处"),
        "cancel changed the selection"
    );
    command(&mut case.app, "PIDPARTCLEAR");
    case.receive(&approved);
    case.preview();
    assert!(says(&case.app, "已取消全部选择"));
    assert!(!says(&case.app, "确认应用"));
    act(&mut case.app, [Map::Range(Scope::Batch)]);
    case.preview();
    assert!(says(&case.app, "本次选中 3 处"));
    case.check_applied(&[]);
}

#[test]
fn issue_290_saved_editor_follows_the_confirmed_revision() {
    let _one = crate::headless_ui_lock();
    let mut case = Case::new();
    let approved = case.decision(Action::Approve);
    case.receive(&approved);
    case.install();
    act(&mut case.app, [Map::Select(0), Map::Range(Scope::One)]);
    case.preview();
    act(&mut case.app, [Map::Commit, Map::Save, Map::Reload]);
    case.check_applied(&[0]);
    let saved = case.saved();
    let row = &case.rows[0];
    let decision = saved.book.get(row).unwrap();
    let Choice::Bound(t) = &decision.choice else {
        panic!("missing reviewed target")
    };
    let draft = &saved.drafts[&row.review_key()];
    assert_eq!(
        draft.choice.as_ref(),
        Some(t),
        "editor still contains the old request"
    );
    assert_eq!(draft.reason, decision.reason);
    assert!(draft.intent.is_empty());
}

#[test]
fn issue_290_workshop_feedback_does_not_save_unrelated_editor_changes() {
    let _one = crate::headless_ui_lock();
    let mut case = Case::new();
    act(
        &mut case.app,
        [
            Map::Select(4),
            Map::Reason("保留原来的草稿".into()),
            Map::Save,
        ],
    );
    let saved = case.saved();
    let key = case.rows[4].review_key();
    assert_eq!(saved.drafts[&key].reason, "保留原来的草稿");
    act(
        &mut case.app,
        [
            Map::Range(Scope::One),
            Map::Reason("只改工作副本".into()),
            Map::Ignore,
            Map::Commit,
        ],
    );
    assert!(
        says(&case.app, "已处理 1 处"),
        "{:?}",
        collect_all_texts(&case.app)
    );
    let approved = case.decision(Action::Approve);
    case.receive(&approved);
    let after = case.saved();
    assert_eq!(after.workshop, approved);
    assert_eq!(saved.book, after.book);
    assert_eq!(
        after.drafts.get(&key).map(|d| d.reason.as_str()),
        Some("保留原来的草稿")
    );
    act(&mut case.app, [Map::Undo, Map::Save]);
    assert_eq!(case.saved().workshop, approved);
    case.check_applied(&[]);
}

#[test]
fn issue_290_returned_revision_requires_resubmission_and_a_new_project_pick() {
    let _one = crate::headless_ui_lock();
    let mut case = Case::new();
    let returned = case.decision(Action::Return);
    case.receive(&returned);
    let (id, mut revised) = case
        .app
        .pid_shell
        .mapping
        .workshop_request(&case.app)
        .unwrap();
    assert_eq!(returned, revised);
    command(&mut case.app, "PIDPARTSTATUS");
    assert!(says(&case.app, "已退回"));
    let original = fs::read_to_string(&case.candidate).unwrap();
    let first = engineering::load(&original).unwrap();
    let Action::Submit(entry) = &returned.requests()[&id].history()[0].action else {
        panic!("no original submission")
    };
    assert!(revised
        .submit(&id, &first, &entry.target, "synthetic-author", "未改")
        .is_err());
    case.install();
    let old = engineering::pin(&case.dir.0).unwrap();
    // Like engineering::valve_tests, keep the identity and change a port
    // position in one synthetic view. A different file digest alone is
    // already covered by the stale-project test.
    let mut data: serde_json::Value = serde_json::from_str(&original).unwrap();
    let target_path = first.reference(&entry.target.block).unwrap().path.as_str();
    let item = data["entries"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|v| v["path"].as_str() == Some(target_path))
        .unwrap();
    item["ports"][1]["at"] = serde_json::json!([2, 0]);
    item["geometry"][0]["to"] = serde_json::json!([2, 0]);
    let updated = data.to_string();
    let new_library = engineering::load(&updated).unwrap();
    let changed = model::targets(&new_library)
        .into_iter()
        .find(|t| t.block == entry.target.block && t.kind == entry.target.kind)
        .unwrap();
    assert_eq!(changed.title, entry.target.title);
    assert_ne!(changed.revision, entry.target.revision);
    assert!(revised
        .submit(
            &id,
            &new_library,
            &entry.target,
            "synthetic-author",
            "旧修订"
        )
        .is_err());
    revised
        .submit(
            &id,
            &new_library,
            &changed,
            "synthetic-author",
            "合成球阀端口位置修订",
        )
        .unwrap();
    case.receive(&revised);
    command(&mut case.app, "PIDPARTSTATUS");
    assert!(says(&case.app, "送审项目版"));
    assert!(says(&case.app, &changed.revision[..12]));
    assert!(says(&case.app, "2 个连接点"));
    assert!(!says(&case.app, "确认应用"));
    case.preview();
    assert!(says(&case.app, "待审核"));
    assert!(revised
        .review(&id, 1, Action::Approve, "synthetic-reviewer", "旧审核序号")
        .is_err());
    revised
        .review(
            &id,
            3,
            Action::Approve,
            "synthetic-reviewer",
            "仅用于合成夹具",
        )
        .unwrap();
    case.receive(&revised);
    assert_eq!(old, engineering::pin(&case.dir.0).unwrap());
    case.preview();
    assert!(!says(&case.app, "确认应用"));
    case.check_applied(&[]);
    fs::write(&case.candidate, updated).unwrap();
    case.install();
    assert_ne!(old, engineering::pin(&case.dir.0).unwrap());
    case.preview();
    assert!(says(&case.app, &changed.revision[..12]));
    assert!(says(&case.app, "本次选中 1 处"));
    act(&mut case.app, [Map::Commit]);
    case.check_applied(&[0]);
    act(&mut case.app, [Map::Undo]);
    case.check_applied(&[]);
}

#[test]
fn issue_290_handoff_is_limited_to_one_project_and_request() {
    let _one = crate::headless_ui_lock();
    let mut case = Case::new();
    let peer = Case::new();
    let bytes = fs::read(&case.file).unwrap();
    case.receive(&peer.decision(Action::Approve));
    assert_eq!(bytes, fs::read(&case.file).unwrap());
    assert!(says(&case.app, "不属于当前申请"));
    case.app.read_only = true;
    assert!(case
        .app
        .pid_shell
        .mapping
        .workshop_request(&case.app)
        .is_err());
    case.app.read_only = false;
    act(
        &mut case.app,
        [
            Map::Select(1),
            Map::Range(Scope::Batch),
            Map::Intent("第二份合成申请".into()),
            Map::Reason("变更用途".into()),
            Map::Missing,
            Map::Commit,
            Map::Save,
        ],
    );
    command(&mut case.app, "PIDPARTREQUEST");
    let both = case.saved().workshop;
    assert_eq!(
        both.requests().len(),
        2,
        "{:?}",
        collect_all_texts(&case.app)
    );
    let (id, one) = case
        .app
        .pid_shell
        .mapping
        .workshop_request(&case.app)
        .unwrap();
    assert_ne!(id, case.id);
    assert_eq!(one.requests().len(), 1);
    assert_eq!(one.requests()[&id].intent(), "第二份合成申请");
    let after = fs::read(&case.file).unwrap();
    case.receive(&both);
    assert!(says(&case.app, "不属于当前申请"));
    assert_eq!(after, fs::read(&case.file).unwrap());
    case.original();
    peer.original();
}
