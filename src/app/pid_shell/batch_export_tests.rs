//! Exercise the actual iced tasks, including deliberately reordered completions.
use super::*;
use batch_convert::Message as Batch;
use export_modal::Message as Export;
use std::fs;
use std::path::Path;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let mut bytes = [0; 8];
        getrandom::fill(&mut bytes).unwrap();
        let dir =
            std::env::temp_dir().join(format!("ocs-phase1-{:016x}", u64::from_le_bytes(bytes)));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn drawing(&self, stem: &str) -> PathBuf {
        use document::{
            entities::{Block, BlockEnd, Insert, Line, Text},
            tables::BlockRecord,
            types::Vector3,
            EntityType,
        };
        let mut doc = document::Document::new();
        let name = "BALL VALVE TYPE 2";
        let mut record = BlockRecord::new(name);
        let owner = doc.allocate_handle();
        record.handle = owner;
        let mut block = Block::new(name, Vector3::ZERO);
        block.common.owner_handle = owner;
        block.common.handle = doc.allocate_handle();
        record.block_entity_handle = block.common.handle;
        let mut end = BlockEnd::new();
        end.common.owner_handle = owner;
        end.common.handle = doc.allocate_handle();
        record.block_end_handle = end.common.handle;
        doc.block_records.add(record).unwrap();
        doc.add_entity(EntityType::Block(block)).unwrap();
        doc.add_entity(EntityType::BlockEnd(end)).unwrap();
        let mut line =
            Line::from_points(Vector3::new(-3.0, -2.0, 0.0), Vector3::new(3.0, 2.0, 0.0));
        line.common.owner_handle = owner;
        doc.add_entity(EntityType::Line(line)).unwrap();
        let mut valve = Insert::new(name, Vector3::new(50.0, 100.0, 0.0));
        valve.common.layer = "11".to_owned();
        doc.add_entity(EntityType::Insert(valve)).unwrap();
        let mut tag =
            Text::with_value("BV0201501A", Vector3::new(47.0, 106.0, 0.0)).with_height(2.5);
        tag.common.layer = "11".to_owned();
        doc.add_entity(EntityType::Text(tag)).unwrap();
        let path = self.0.join(format!("{stem}.dxf"));
        save_dxf(&doc, &path);
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if self.0.parent() == Some(std::env::temp_dir().as_path())
            && self
                .0
                .file_name()
                .is_some_and(|s| s.to_string_lossy().starts_with("ocs-phase1-"))
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

fn save_dxf(doc: &document::Document, path: &Path) {
    let bytes = crate::io::save_to_bytes(doc, "dxf", document::DxfVersion::AC1032).unwrap();
    fs::write(path, bytes).unwrap();
}

fn recognize(app: &mut OpenCADStudio, paths: &[PathBuf]) {
    app.pid_shell.batch_convert.inputs = paths.to_vec();
    let task = batch_convert::update(app, Batch::StartBatch);
    app.drive_headless_task(task).unwrap();
    assert!(!app.pid_shell.batch_convert.running);
    assert_eq!(app.pid_shell.batch_convert.results.len(), paths.len());
}

fn review_first(app: &mut OpenCADStudio, path: &Path) -> usize {
    recognize(app, &[path.to_owned()]);
    let task = batch_convert::update(app, Batch::OpenForReview(0));
    app.drive_headless_task(task).unwrap();
    assert_eq!(app.pid_shell.current(), Some(PidScreen::Review));
    let tab = &app.tabs[app.active_tab];
    assert!(!tab.is_start && tab.current_path.as_deref() == Some(path));
    app.active_tab
}

fn open_xml(app: &mut OpenCADStudio, scope: ExportScope, dir: &Path) {
    let _ = export_modal::open_for(app, scope);
    let modal = &mut app.pid_shell.export_modal;
    modal.out_dir = dir.to_string_lossy().into_owned();
    modal.write_pid = false;
    modal.write_xml = true;
    modal.write_pdf = false;
    modal.seed_path.clear();
}

fn export(app: &mut OpenCADStudio, msg: Export) {
    let task = export_modal::update(app, msg);
    app.drive_headless_task(task).unwrap();
    assert!(!app.pid_shell.export_modal.running);
    assert!(app.pid_shell.export_modal.open);
}

#[test]
fn s01_cancel_restart_never_accepts_late_result_in_either_order() {
    let _one = crate::headless_ui_lock();
    for old_first in [true, false] {
        let dir = Scratch::new();
        let mut app = launched_default();
        let a = dir.drawing("a");
        let b = dir.drawing("b");
        let out = dir.0.join("out");
        app.pid_shell.batch_convert.preview_only = false;
        app.pid_shell.batch_convert.output_dir = out.to_string_lossy().into_owned();
        app.pid_shell.batch_convert.inputs = vec![a.clone(), b.clone()];
        let old = batch_convert::update(&mut app, Batch::StartBatch);
        let _ = batch_convert::update(&mut app, Batch::CancelBatch);
        assert_eq!(app.pid_shell.batch_convert.inputs, [a, b.clone()]);
        app.pid_shell.batch_convert.inputs = vec![b.clone()];
        let new = batch_convert::update(&mut app, Batch::StartBatch);
        if old_first {
            app.drive_headless_task(old).unwrap();
            assert!(app.pid_shell.batch_convert.running);
            assert!(app.pid_shell.batch_convert.results.is_empty());
            assert!(app.pid_shell.batch_convert.recent_batches.is_empty());
            app.drive_headless_task(new).unwrap();
        } else {
            app.drive_headless_task(new).unwrap();
            app.drive_headless_task(old).unwrap();
        }
        let bc = &app.pid_shell.batch_convert;
        assert!(!bc.running);
        assert_eq!(bc.results.len(), 1);
        assert_eq!(bc.results[0].path, b);
        assert!(bc.results[0].is_exportable(), "{:?}", bc.results);
        assert_eq!(bc.recent_batches.len(), 1);
        assert_eq!(bc.recent_batches[0].files, [b]);
        assert!(!out.join("a_Data.xml").exists());
        assert!(out.join("b_Data.xml").is_file());
        assert_eq!(fs::read_dir(&out).unwrap().count(), 3);
    }
}

#[test]
fn s01_cancel_after_publish_preserves_the_first_bundle_and_stops_next_sheet() {
    use iced::futures::StreamExt;
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let mut app = launched_default();
    let inputs = vec![
        dir.drawing("done"),
        dir.drawing("cancelled"),
        dir.drawing("pending"),
    ];
    let out = dir.0.join("out");
    app.pid_shell.batch_convert.inputs = inputs.clone();
    app.pid_shell.batch_convert.preview_only = false;
    app.pid_shell.batch_convert.output_dir = out.to_string_lossy().into_owned();
    let task = batch_convert::update(&mut app, Batch::StartBatch);
    let mut stream = iced_runtime::task::into_stream(task).unwrap();
    let Some(iced_runtime::Action::Output(first)) =
        iced::futures::executor::block_on(stream.next())
    else {
        panic!("expected a completed sheet")
    };
    let next = app.update(first);
    assert_eq!(app.pid_shell.batch_convert.results.len(), 1);
    let _ = batch_convert::update(&mut app, Batch::CancelBatch);
    app.drive_headless_task(next).unwrap();
    let bc = &app.pid_shell.batch_convert;
    assert!(!bc.running);
    assert_eq!(bc.inputs, inputs);
    assert!(out.join("done_Data.xml").is_file());
    assert_eq!(fs::read_dir(&out).unwrap().count(), 3);
    assert_eq!(bc.results.len(), 1);
}

#[test]
fn cancellation_while_reading_or_staging_releases_only_its_own_files() {
    use iced::futures::StreamExt;
    use std::sync::{mpsc, Mutex, OnceLock};
    use std::time::Duration;
    type Pause = (&'static str, mpsc::Sender<()>, mpsc::Receiver<()>);
    static PAUSE: OnceLock<Mutex<Option<Pause>>> = OnceLock::new();
    fn stop(phase: &str) {
        let lock = PAUSE.get().unwrap().lock().unwrap();
        if let Some((expected, reached, resume)) = lock.as_ref() {
            if phase == *expected {
                reached.send(()).unwrap();
                resume.recv_timeout(Duration::from_secs(30)).unwrap();
            }
        }
    }
    let _one = crate::headless_ui_lock();
    for phase in ["reading", "staging", "before_publish", "published"] {
        let dir = Scratch::new();
        let mut app = launched_default();
        let source = dir.drawing("valve");
        let pending = dir.drawing("pending");
        let out = dir.0.join("out");
        fs::create_dir(&out).unwrap();
        fs::write(out.join("keep.txt"), b"unchanged").unwrap();
        let (reached, event) = mpsc::channel();
        let (resume, wait) = mpsc::channel();
        *PAUSE.get_or_init(Default::default).lock().unwrap() = Some((phase, reached, wait));
        let bc = &mut app.pid_shell.batch_convert;
        bc.checkpoint = Some(stop);
        bc.inputs = vec![source.clone(), pending.clone()];
        bc.output_dir = out.to_string_lossy().into_owned();
        bc.preview_only = false;
        let task = batch_convert::update(&mut app, Batch::StartBatch);
        let worker = std::thread::spawn(move || {
            let mut stream = iced_runtime::task::into_stream(task).unwrap();
            let Some(iced_runtime::Action::Output(message)) =
                iced::futures::executor::block_on(stream.next())
            else {
                panic!("no result")
            };
            message
        });
        event.recv_timeout(Duration::from_secs(30)).expect(phase);
        let _ = batch_convert::update(&mut app, Batch::CancelBatch);
        resume.send(()).unwrap();
        let old = worker.join().unwrap();
        let bc = &mut app.pid_shell.batch_convert;
        assert!(!bc.running);
        assert_eq!(bc.inputs, [source.clone(), pending.clone()]);
        assert_eq!(
            bc.outcomes[0].status,
            if phase == "published" {
                "已发布"
            } else {
                "已取消"
            }
        );
        assert_eq!(bc.outcomes[1].status, "未执行");
        assert_eq!(
            fs::read_dir(&out).unwrap().count(),
            if phase == "published" { 4 } else { 1 }
        );
        assert!(!out.join("pending_Data.xml").exists());
        bc.checkpoint = None;
        let next = if phase == "published" {
            pending
        } else {
            source
        };
        bc.inputs = vec![next.clone()];
        let task = batch_convert::update(&mut app, Batch::StartBatch);
        let _ = app.update(old);
        assert!(app.pid_shell.batch_convert.running);
        app.drive_headless_task(task).unwrap();
        let bc = &app.pid_shell.batch_convert;
        assert_eq!(bc.results.len(), 1);
        assert_eq!(bc.recent_batches[0].files, [next]);
        assert_eq!(bc.outcomes[0].files.len(), 3);
        for (file, sha) in &bc.outcomes[0].files {
            assert_eq!(crate::io::recovery::sha256_file(file).unwrap(), *sha);
        }
        assert_eq!(fs::read(out.join("keep.txt")).unwrap(), b"unchanged");
    }
}

#[test]
fn s05b_selection_and_receipt_match_mixed_failed_and_empty_queues() {
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let mut app = launched_default();
    let out = dir.0.join("out");
    open_xml(&mut app, ExportScope::Batch, &out);
    for n in 0..=1 {
        if n == 1 {
            recognize(&mut app, &[dir.0.join("missing.dxf")]);
            open_xml(&mut app, ExportScope::Batch, &out);
        }
        let pf = export_modal::compute_preflight(&app);
        assert_eq!(pf.valid_batch_count, 0);
        assert!(!pf.can_export && !pf.can_export_valid_only);
        export(&mut app, Export::StartExport);
        export(&mut app, Export::StartExportValidOnly);
        assert!(!out.exists());
    }
    let good = dir.drawing("good");
    recognize(&mut app, &[good.clone(), dir.0.join("missing.dxf")]);
    open_xml(&mut app, ExportScope::Batch, &out);
    let pf = export_modal::compute_preflight(&app);
    assert!(!pf.can_export && pf.can_export_valid_only, "{pf:?}");
    assert_eq!(pf.valid_batch_count, 1);
    assert_eq!(pf.exclusions.len(), 1);
    assert!(pf.exclusions[0].contains("missing.dxf"));
    let bc = &mut app.pid_shell.batch_convert;
    let mut duplicate = bc.results[0].clone();
    duplicate.file_name = "duplicate.dxf".to_owned();
    duplicate.duplicate_count = 1;
    bc.results.push(duplicate);
    let pf = export_modal::compute_preflight(&app);
    assert_eq!(pf.exclusions.len(), 2);
    assert!(pf.exclusions[1].contains("重号"));
    assert!(pf.can_export_valid_only && !pf.can_export);
    export(&mut app, Export::StartExport);
    assert!(!out.exists());
    fs::create_dir(&out).unwrap();
    for name in ["good.pid", "good.pidplot.pdf"] {
        fs::write(out.join(name), b"old").unwrap();
    }
    export(&mut app, Export::StartExportValidOnly);
    let result = app.pid_shell.export_modal.result.as_ref().unwrap();
    assert_eq!(result.files_written, 3, "{result:?}");
    assert_eq!(result.artifacts.len(), 3);
    for (p, digest) in &result.artifacts {
        assert_eq!(&crate::io::recovery::sha256_file(p).unwrap(), digest);
    }
    assert_eq!(
        (
            result.pid_files,
            result.pdf_files,
            result.plot_checks,
            result.strict_checks
        ),
        (0, 0, 0, 1)
    );
    assert!(result.strict_vendor_ok && !result.a_b_verified);
    assert_eq!(result.notes.len(), 2);
    assert_eq!(app.pid_shell.batch_convert.recent_batches[0].files, [good]);
    assert_eq!(fs::read(out.join("good.pid")).unwrap(), b"old");
    assert_eq!(fs::read(out.join("good.pidplot.pdf")).unwrap(), b"old");
    export(&mut app, Export::StartExportValidOnly);
    assert!(app.pid_shell.export_modal.error.is_some());
    assert_eq!(
        app.pid_shell
            .export_modal
            .result
            .as_ref()
            .unwrap()
            .files_written,
        0
    );
}

#[test]
fn s05_invalid_output_combinations_block_before_writing_single_and_batch() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    let dir = Scratch::new();
    let source = dir.drawing("source");
    let i = review_first(&mut app, &source);
    let out = dir.0.join("out");
    for scope in [ExportScope::SingleTab(i), ExportScope::Batch] {
        open_xml(&mut app, scope, &out);
        let pf = export_modal::compute_preflight(&app);
        assert!(pf.can_export, "{pf:?}");
        for (pid, xml, pdf) in [
            (false, false, true),
            (false, false, false),
            (true, true, false),
            (true, false, false),
            (false, true, true),
        ] {
            let m = &mut app.pid_shell.export_modal;
            m.write_pid = pid;
            m.write_xml = xml;
            m.write_pdf = pdf;
            assert!(!export_modal::compute_preflight(&app).can_export);
            export(&mut app, Export::StartExport);
            assert!(app.pid_shell.export_modal.error.is_some());
            assert!(!out.exists());
        }
    }
}

#[test]
fn full_export_counts_receipts_and_ignores_old_completions() {
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let mut app = launched_default();
    let files = [dir.drawing("one"), dir.drawing("two")];
    recognize(&mut app, &files);
    let out = dir.0.join("full");
    open_xml(&mut app, ExportScope::Batch, &out);
    let pf = export_modal::compute_preflight(&app);
    assert!(pf.can_export && !pf.can_export_valid_only);
    export(&mut app, Export::StartExportValidOnly);
    assert!(!out.exists());
    let task = export_modal::update(&mut app, Export::StartExport);
    assert!(app.pid_shell.export_modal.running);
    let _ = export_modal::update(&mut app, Export::Finished(0, Err("late".into())));
    let _ = export_modal::update(&mut app, Export::StartExport);
    assert!(app.pid_shell.export_modal.running);
    assert!(app.pid_shell.export_modal.error.is_none());
    app.drive_headless_task(task).unwrap();
    let m = &app.pid_shell.export_modal;
    let receipt = m.result.as_ref().unwrap();
    assert!(!m.running && m.error.is_none());
    assert_eq!(receipt.files_written, 6);
    assert_eq!(receipt.inputs.len(), 2);
    assert_eq!(receipt.artifacts.len(), 6);
    assert_eq!(fs::read_dir(&out).unwrap().count(), 6);
    assert_eq!(app.pid_shell.batch_convert.recent_batches[0].files, files);
    let _ = export_modal::update(&mut app, Export::Finished(1, Err("late".into())));
    assert!(app.pid_shell.export_modal.error.is_none());
    for _ in 0..2 {
        render_once(&app);
        let _ = app.update(AppMessage::PidShell(Message::ToggleTheme));
    }
}

#[test]
fn mid_batch_failure_reports_published_failed_and_remaining_sheets() {
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let mut app = launched_default();
    let files = [dir.drawing("done"), dir.drawing("bad"), dir.drawing("next")];
    recognize(&mut app, &files);
    let out = dir.0.join("mixed");
    open_xml(&mut app, ExportScope::Batch, &out);
    let task = export_modal::update(&mut app, Export::StartExport);
    fs::write(&files[1], b"replacement").unwrap();
    app.drive_headless_task(task).unwrap();
    let m = &app.pid_shell.export_modal;
    assert!(m.open && !m.running && m.error.is_some());
    let receipt = m.result.as_ref().unwrap();
    assert!(receipt.failure.as_ref().unwrap().contains("bad.dxf"));
    assert_eq!(receipt.notes.len(), 1);
    assert!(receipt.notes[0].contains("next.dxf"));
    assert_eq!(receipt.files_written, 3);
    assert_eq!(fs::read_dir(&out).unwrap().count(), 3);
    assert_eq!(
        app.pid_shell.batch_convert.recent_batches[0].files,
        files[..1]
    );
}

#[test]
fn s03_unedited_promotion_rejection_and_batch_input_version_are_distinct() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    let dir = Scratch::new();
    let path = dir.drawing("source");
    let i = review_first(&mut app, &path);
    assert!(matches!(
        batch_convert::review_source(&app, i),
        Some(Some(_))
    ));
    assert!(!batch_convert::has_unsaved_edits(&app, &path));
    let out = dir.0.join("single");
    fs::create_dir(&out).unwrap();
    fs::write(out.join("source.pid"), b"old").unwrap();
    fs::write(out.join("source.pidplot.pdf"), b"old").unwrap();
    open_xml(&mut app, ExportScope::SingleTab(i), &out);
    export(&mut app, Export::StartExport);
    let result = app.pid_shell.export_modal.result.as_ref().unwrap();
    assert_eq!(
        (
            result.files_written,
            result.strict_checks,
            result.plot_checks
        ),
        (3, 1, 0)
    );
    assert!(!result.a_b_verified);
    assert_eq!(result.inputs[0].0, path);
    let _ = export_modal::update(&mut app, Export::Close);
    let doc = &app.tabs[i].scene.document;
    let handle = doc
        .model_space_entities()
        .find_map(|e| PidAuthor::load(doc, e.common().handle).map(|_| e.common().handle))
        .expect("one promoted valve");
    let _ = review::update(&mut app, review::Message::SelectQueueItem(handle));
    let _ = review::update(&mut app, review::Message::RejectSelected);
    assert_eq!(batch_convert::review_source(&app, i), Some(None));
    assert!(batch_convert::has_unsaved_edits(&app, &path));
    let batch = dir.0.join("batch");
    app.finish_pending_history(i);
    open_xml(&mut app, ExportScope::Batch, &batch);
    let pf = export_modal::compute_preflight(&app);
    assert!(pf.can_export, "{pf:?}");
    let original = fs::read(&path).unwrap();
    export(&mut app, Export::StartExport);
    let modal = &app.pid_shell.export_modal;
    assert!(modal.error.is_none(), "{:?}", modal.error);
    let result = modal.result.as_ref().unwrap();
    assert!(result.notes.iter().any(|s| s.contains("未保存")));
    assert_eq!(result.items_written, 0);
    assert_eq!(fs::read(&path).unwrap(), original);
    let _ = export_modal::update(&mut app, Export::Close);
    app.save_tab_synchronously_protected_as(
        i,
        path.clone(),
        document::DxfVersion::AC1032,
        true,
        false,
    )
    .unwrap();
    assert!(!app.tabs[i].dirty);
    let id = app.tabs[i].id;
    let task = app.update(AppMessage::TabClose(id));
    app.drive_headless_task(task).unwrap();
    assert!(!app.tabs.iter().any(|tab| tab.id == id));
    let i = review_first(&mut app, &path);
    assert!(crate::io::pid_convert::promote::is_reviewed(
        &app.tabs[i].scene.document
    ));
    assert!(review::collect_queue(&app.tabs[i].scene.document).is_empty());
    open_xml(&mut app, ExportScope::Batch, &dir.0.join("reopened"));
    export(&mut app, Export::StartExport);
    let m = &app.pid_shell.export_modal;
    assert!(m.error.is_none(), "{:?}", m.error);
    assert_eq!(m.result.as_ref().unwrap().items_written, 0);
}

fn edit_tag(app: &mut OpenCADStudio, i: usize, name: &str) {
    let handle = review::collect_queue(&app.tabs[i].scene.document)[0].handle;
    for msg in [
        review::Message::SelectQueueItem(handle),
        review::Message::FieldInput {
            handle,
            field: "pid_tag".into(),
            text: name.into(),
        },
        review::Message::FieldSubmit,
    ] {
        let task = app.update(AppMessage::PidShell(Message::Review(msg)));
        app.drive_headless_task(task).unwrap();
    }
    app.finish_pending_history(i);
    assert_eq!(
        PidAuthor::load(&app.tabs[i].scene.document, handle)
            .unwrap()
            .tag,
        name
    );
}

#[test]
fn reviewed_unsaved_tag_matches_single_batch_and_saved_reopen() {
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let mut app = launched_default();
    let file = dir.drawing("reviewed");
    let original = fs::read(&file).unwrap();
    let i = review_first(&mut app, &file);
    edit_tag(&mut app, i, "BV0201599A");
    let stale = dir.0.join("stale");
    open_xml(&mut app, ExportScope::Batch, &stale);
    edit_tag(&mut app, i, "BV0201598A");
    assert!(!export_modal::compute_preflight(&app).can_export);
    export(&mut app, Export::StartExport);
    assert!(!stale.exists());
    for (scope, folder) in [
        (ExportScope::Batch, "batch"),
        (ExportScope::SingleTab(i), "single"),
    ] {
        let out = dir.0.join(folder);
        open_xml(&mut app, scope, &out);
        let pf = export_modal::compute_preflight(&app);
        assert!(pf.can_export, "{pf:?}");
        export(&mut app, Export::StartExport);
        let m = &app.pid_shell.export_modal;
        assert!(m.error.is_none(), "{:?}", m.error);
        let result = m.result.as_ref().unwrap();
        assert!(result.notes.iter().any(|n| n.contains("未保存")));
        assert_eq!(result.inputs[0].1.len(), 64);
        assert_ne!(
            result.inputs[0].1,
            crate::io::recovery::sha256_file(&file).unwrap()
        );
        let xml = result
            .artifacts
            .iter()
            .find(|(p, _)| p.to_string_lossy().ends_with("_Data.xml"))
            .unwrap();
        let bytes = fs::read(&xml.0).unwrap();
        let xml = String::from_utf8_lossy(&bytes);
        assert!(xml.contains("BV0201598A"), "missing edited tag");
        assert!(!xml.contains("BV0201501A"));
        assert_eq!(fs::read(&file).unwrap(), original);
        assert!(app.tabs[i].dirty);
        let _ = export_modal::update(&mut app, Export::Close);
    }
    app.save_tab_synchronously_protected_as(
        i,
        file.clone(),
        document::DxfVersion::AC1032,
        true,
        false,
    )
    .unwrap();
    let id = app.tabs[i].id;
    let task = app.update(AppMessage::TabClose(id));
    app.drive_headless_task(task).unwrap();
    assert!(!app.tabs.iter().any(|tab| tab.id == id));
    let i = review_first(&mut app, &file);
    assert_ne!(id, app.tabs[i].id);
    let out = dir.0.join("reopened");
    open_xml(&mut app, ExportScope::Batch, &out);
    export(&mut app, Export::StartExport);
    let m = &app.pid_shell.export_modal;
    assert!(m.error.is_none(), "{:?}", m.error);
    assert!(
        String::from_utf8_lossy(&fs::read(out.join("reviewed_Data.xml")).unwrap())
            .contains("BV0201598A")
    );
}

#[test]
fn replaced_source_same_size_and_reused_modal_must_recheck() {
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let mut app = launched_default();
    let file = dir.drawing("replaced");
    recognize(&mut app, std::slice::from_ref(&file));
    let out = dir.0.join("out");
    open_xml(&mut app, ExportScope::Batch, &out);
    let mut bytes = fs::read(&file).unwrap();
    let n = bytes.len() / 2;
    bytes[n] ^= 1;
    fs::write(&file, &bytes).unwrap();
    export(&mut app, Export::StartExport);
    assert!(app
        .pid_shell
        .export_modal
        .error
        .as_deref()
        .is_some_and(|e| e.contains("换版")));
    assert!(!out.exists());
    assert_eq!(fs::read(&file).unwrap(), bytes);
}

#[test]
fn public_drawing_exercises_batch_on_real_dxf_and_dwg() {
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let mut app = launched_default();
    let files = ["dxf", "dwg"].map(|ext| {
        let path = dir.0.join(format!("fixture-{ext}.{ext}"));
        fs::copy(
            format!("tests/fixtures/plot/page-setups-metric.{ext}"),
            &path,
        )
        .unwrap();
        path
    });
    recognize(&mut app, &files);
    let out = dir.0.join("fixtures");
    open_xml(&mut app, ExportScope::Batch, &out);
    let pf = export_modal::compute_preflight(&app);
    assert!(pf.can_export, "{pf:?}");
    export(&mut app, Export::StartExport);
    let m = &app.pid_shell.export_modal;
    assert!(m.error.is_none(), "{:?}", m.error);
    let result = m.result.as_ref().unwrap();
    assert_eq!(result.files_written, 6);
    assert_eq!(result.strict_checks, 2);
    for (path, hash) in result.artifacts.iter().chain(&result.inputs) {
        assert_eq!(&crate::io::recovery::sha256_file(path).unwrap(), hash);
        println!("{} {hash}", path.file_name().unwrap().to_string_lossy());
    }
}

#[test]
fn source_guard_rechecks_after_staging_and_preserves_occupied_files() {
    use crate::io::pid_convert::{
        export_checked_document, ConvertOptions, SheetChecks, SourceGuard,
    };
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let path = dir.drawing("changed");
    let hash = crate::io::recovery::sha256_file(&path).unwrap();
    let doc = crate::io::load_file(&path).unwrap();
    let out = dir.0.join("staged");
    fs::create_dir(&out).unwrap();
    fs::write(out.join("keep.txt"), b"untouched").unwrap();
    fs::write(&path, b"other revision").unwrap();
    let mut checks = SheetChecks::default();
    let err = export_checked_document(
        &doc,
        "changed",
        &out,
        &ConvertOptions::default(),
        false,
        true,
        false,
        &mut checks,
        Some(SourceGuard {
            path: &path,
            sha256: &hash,
        }),
    )
    .unwrap_err();
    assert!(err.contains("换版"), "{err}");
    assert_eq!(
        checks.strict_vendor,
        crate::io::pid_convert::CheckOutcome::Passed
    );
    assert_eq!(fs::read_dir(&out).unwrap().count(), 1);
    assert_eq!(fs::read(out.join("keep.txt")).unwrap(), b"untouched");
    assert_eq!(fs::read(&path).unwrap(), b"other revision");
}

#[test]
fn accepted_review_is_frozen_and_closing_the_tab_invalidates_preflight() {
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let mut app = launched_default();
    let file = dir.drawing("accepted");
    let i = review_first(&mut app, &file);
    let h = review::collect_queue(&app.tabs[i].scene.document)[0].handle;
    for msg in [
        review::Message::SelectQueueItem(h),
        review::Message::AcceptSelected,
    ] {
        let t = app.update(AppMessage::PidShell(Message::Review(msg)));
        app.drive_headless_task(t).unwrap();
    }
    app.finish_pending_history(i);
    assert_eq!(
        PidAuthor::load(&app.tabs[i].scene.document, h)
            .unwrap()
            .tag_source,
        "manual"
    );
    let out = dir.0.join("accepted-out");
    open_xml(&mut app, ExportScope::Batch, &out);
    export(&mut app, Export::StartExport);
    let m = &app.pid_shell.export_modal;
    assert!(m.error.is_none(), "{:?}", m.error);
    assert!(m
        .result
        .as_ref()
        .unwrap()
        .notes
        .iter()
        .any(|n| n.contains("未保存")));
    assert!(
        String::from_utf8_lossy(&fs::read(out.join("accepted_Data.xml")).unwrap())
            .contains("BV0201501A")
    );
    let _ = export_modal::update(&mut app, Export::Close);
    app.save_tab_synchronously_protected_as(
        i,
        file.clone(),
        document::DxfVersion::AC1032,
        true,
        false,
    )
    .unwrap();
    recognize(&mut app, std::slice::from_ref(&file));
    let dest = dir.0.join("must-not-write");
    open_xml(&mut app, ExportScope::Batch, &dest);
    let id = app.tabs[i].id;
    let task = app.update(AppMessage::TabClose(id));
    app.drive_headless_task(task).unwrap();
    assert!(!app.tabs.iter().any(|t| t.id == id));
    export(&mut app, Export::StartExport);
    let m = &app.pid_shell.export_modal;
    assert!(m.error.as_ref().is_some_and(|err| err.contains("重新预检")));
    assert!(!dest.exists());
}

#[test]
fn partial_export_delivers_exactly_one_verified_five_file_set() {
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let mut app = launched_default();
    let source = dir.drawing("good");
    let bad = dir.0.join("broken.dwg");
    fs::write(&bad, b"broken drawing").unwrap();
    let seed = dir.0.join("seed.pid");
    fs::write(
        &seed,
        crate::io::pid_convert::export::tests::build_synthetic_seed_pid_bytes(),
    )
    .unwrap();
    recognize(&mut app, &[source.clone(), bad]);
    let out = dir.0.join("deliver");
    open_xml(&mut app, ExportScope::Batch, &out);
    let modal = &mut app.pid_shell.export_modal;
    modal.write_pid = true;
    modal.write_pdf = true;
    modal.verify_ab = true;
    modal.seed_path = seed.to_string_lossy().into_owned();
    let pf = export_modal::compute_preflight(&app);
    assert!(
        !pf.can_export && pf.can_export_valid_only && pf.valid_batch_count == 1,
        "{pf:?}"
    );
    for _ in 0..2 {
        assert!(says(&app, "仅导出已通过的 1 张图纸"));
        render_once(&app);
        let _ = app.update(AppMessage::PidShell(Message::ToggleTheme));
    }
    export(&mut app, Export::StartExportValidOnly);
    let modal = &app.pid_shell.export_modal;
    assert!(modal.error.is_none(), "{:?}", modal.error);
    let summary = modal.result.as_ref().unwrap();
    assert_eq!(summary.files_written, 5);
    assert_eq!(
        (
            summary.pid_files,
            summary.pdf_files,
            summary.strict_checks,
            summary.plot_checks
        ),
        (1, 1, 1, 1)
    );
    assert!(summary.a_b_verified && summary.strict_vendor_ok);
    assert_eq!(summary.inputs.len(), 1);
    assert_eq!(summary.inputs[0].0, source);
    assert_eq!(summary.artifacts.len(), 5);
    assert_eq!(fs::read_dir(&out).unwrap().count(), 5);
    for suffix in [
        "_Data.xml",
        "_Meta.xml",
        "_Coverage.json",
        ".pid",
        ".pidplot.pdf",
    ] {
        let p = out.join(format!("good{suffix}"));
        let hash = crate::io::recovery::sha256_file(&p).unwrap();
        assert!(summary.artifacts.contains(&(p, hash.clone())));
        println!("five-file-set {suffix} {hash}");
    }
    assert_eq!(
        app.pid_shell.batch_convert.recent_batches[0].files,
        [source]
    );
    assert!(summary.notes.iter().any(|s| s.contains("broken.dwg")));
}

#[test]
fn s03_multi_stroke_queue_selection_shows_only_its_own_inspector() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    let dir = Scratch::new();
    let i = review_first(&mut app, &dir.drawing("composite"));
    let doc = &mut app.tabs[i].scene.document;
    let owner = review::collect_queue(doc)[0].handle;
    let member = doc
        .model_space_entities()
        .map(|e| e.common().handle)
        .find(|&h| h != owner)
        .expect("the label is a separate entity");
    let mut author = PidAuthor::load(doc, owner).unwrap();
    author.props = format!(r#"{{"_member_handles":"{:X}"}}"#, member.value());
    author.store(doc, owner);
    let _ = review::update(&mut app, review::Message::SelectQueueItem(owner));
    assert_eq!(app.tabs[i].scene.selected_handles_in_order().len(), 2);
    assert!(says(&app, "P&ID 属性"));
    assert!(says(&app, "识别来源与依据（只读）"));
    // The old queue handle alone must not override the actual selection.
    app.tabs[i].scene.deselect_all();
    assert!(!says(&app, "P&ID 属性"));
    author.props = "{}".into();
    author.store(&mut app.tabs[i].scene.document, owner);
    app.tabs[i].scene.select_entities(&[owner, member]);
    assert!(!says(&app, "P&ID 属性"));
}

#[test]
fn frame_preview_rejects_stale_completion_and_changed_source() {
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let mut app = launched_default();
    let src = dir.drawing("cad");
    app.pid_shell.batch_convert.inputs = vec![src.clone()];
    app.pid_shell.batch_convert.output_dir = dir.0.to_string_lossy().into_owned();
    let old = batch_convert::update(&mut app, Batch::PrepareFrames);
    let _ = batch_convert::update(&mut app, Batch::CancelBatch);
    let next = batch_convert::update(&mut app, Batch::PrepareFrames);
    app.drive_headless_task(old).unwrap();
    assert!(app.pid_shell.batch_convert.preparing.is_some());
    app.drive_headless_task(next).unwrap();
    let bc = &app.pid_shell.batch_convert;
    assert!(bc.prepared.is_some(), "{:?}", bc.status_error);
    assert_ne!(bc.inputs[0], src);
    fs::write(&src, b"modified after preview").unwrap();
    let _ = batch_convert::update(&mut app, Batch::StartBatch);
    assert!(!app.pid_shell.batch_convert.running);
    assert!(app
        .pid_shell
        .batch_convert
        .status_error
        .as_ref()
        .unwrap()
        .contains("换版"));
    let _ = batch_convert::update(&mut app, Batch::RestoreOriginals);
    assert_eq!(app.pid_shell.batch_convert.inputs, vec![src]);
}

#[test]
fn review_copy_is_not_a_way_to_export_an_unchecked_or_changed_batch() {
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let mut app = launched_default();
    let path = dir.drawing("source");
    recognize(&mut app, std::slice::from_ref(&path));
    app.pid_shell.batch_convert.results[0].duplicate_count = 1;
    let out = dir.0.join("blocked");
    open_xml(&mut app, ExportScope::Batch, &out);
    assert!(!export_modal::compute_preflight(&app).can_export);
    export(&mut app, Export::StartReviewCopies);
    assert!(app.pid_shell.export_modal.error.is_some());
    assert!(!out.exists());
    assert!(!export_modal::compute_preflight(&app).can_export);
}

#[test]
fn cancelled_finished_preview_rolls_back_without_touching_newer_results() {
    use crate::io::pid_convert::sheet_split::prepare_pending;
    use std::sync::{atomic::AtomicBool, Arc};
    let _one = crate::headless_ui_lock();
    let root = Scratch::new();
    let source = root.drawing("original");
    let mut app = launched_default();
    let make = |name: &str| {
        Box::new(
            prepare_pending(
                std::slice::from_ref(&source),
                &root.0.join(name),
                false,
                false,
                || Ok(()),
            )
            .unwrap(),
        )
    };
    let older = Arc::new(AtomicBool::new(false));
    app.pid_shell.batch_convert.preparing = Some(older.clone());
    let late = make("late");
    assert!(late.manifest.exists());
    let _ = batch_convert::update(&mut app, Batch::CancelBatch);
    let newer = Arc::new(AtomicBool::new(false));
    app.pid_shell.batch_convert.preparing = Some(newer.clone());
    let _ = batch_convert::update(&mut app, Batch::FramesReady(older, Ok(late)));
    assert!(!root.0.join("late").exists());
    assert!(app.pid_shell.batch_convert.preparing.is_some());
    let fresh = make("fresh");
    let path = fresh.manifest.clone();
    let msg = Batch::FramesReady(newer, Ok(fresh));
    let _ = batch_convert::update(&mut app, msg.clone());
    let _ = batch_convert::update(&mut app, msg);
    assert!(path.exists());
    let _ = batch_convert::update(&mut app, Batch::RestoreOriginals);
    assert!(path.exists());
    assert_eq!(app.pid_shell.batch_convert.inputs, vec![source.clone()]);
    let orphan = make("abandoned");
    let other = root.0.join("abandoned/notes.txt");
    fs::write(&other, "keep").unwrap();
    drop(orphan);
    assert_eq!(fs::read_to_string(other).unwrap(), "keep");
    assert!(!root.0.join("abandoned/sheets.json").exists());
    assert!(source.exists());
}
