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
    assert!(pf
        .handover_block
        .as_deref()
        .unwrap()
        .contains("PID_IDENTITY_MissingEvidence"));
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
fn issue283_review_receipt_and_history_distinguish_check_copies() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    let _ = export_modal::open_for(&mut app, ExportScope::Batch);
    app.pid_shell.export_modal.running = true;
    let summary = export_modal::ExportSummary {
        review_only: true,
        inputs: vec![(std::path::PathBuf::from("sheet.dwg"), String::new())],
        files_written: 5,
        strict_checks: 1,
        plot_checks: 1,
        ..Default::default()
    };
    let _ = export_modal::update(&mut app, Export::Finished(0, Ok(Box::new(summary))));
    assert!(says(&app, "核对副本已生成"));
    assert!(!says(&app, "已发布图纸"));
    assert!(says(&app, "核对副本 · 规范校验"));
    let recent = &app.pid_shell.batch_convert.recent_batches[0];
    assert!(recent.label.contains("核对副本"));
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
    assert!(pf.handover_block.is_some());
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
    assert!(app.pid_shell.batch_convert.recent_batches[0]
        .label
        .contains("未获交付确认"));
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
fn issue283_standalone_tab_pins_source_across_export() {
    let _one = crate::headless_ui_lock();
    for case in ["unchanged", "replaced", "deleted"] {
        let dir = Scratch::new();
        let mut app = launched_default();
        let file = dir.drawing("standalone");
        let _ = app.update(AppMessage::TabNew);
        let i = app.active_tab;
        app.tabs[i].scene.document = crate::io::load_file(&file).unwrap();
        app.tabs[i].current_path = Some(file.clone());
        app.tabs[i].dirty = false;
        app.tabs[i].disk_fingerprint = crate::io::edit_lock::FileFingerprint::capture(&file).ok();
        assert!(app.pid_shell.batch_convert.source_versions.is_empty());
        let out = dir.0.join("out");
        fs::create_dir(&out).unwrap();
        fs::write(out.join("prior.pid"), b"prior").unwrap();
        open_xml(&mut app, ExportScope::SingleTab(i), &out);
        assert!(export_modal::compute_preflight(&app).can_export);
        let task = export_modal::update(&mut app, Export::StartExport);
        assert!(app.pid_shell.export_modal.running);
        match case {
            "replaced" => {
                let mut raw = fs::read(&file).unwrap();
                raw[0] ^= 1;
                fs::write(&file, raw).unwrap();
            }
            "deleted" => fs::remove_file(&file).unwrap(),
            _ => {}
        }
        app.drive_headless_task(task).unwrap();
        let modal = &app.pid_shell.export_modal;
        assert!(!modal.running);
        assert_eq!(fs::read(out.join("prior.pid")).unwrap(), b"prior");
        if case == "unchanged" {
            assert!(modal.error.is_none(), "{:?}", modal.error);
            assert_eq!(modal.result.as_ref().unwrap().files_written, 3);
        } else {
            assert!(modal.error.is_some(), "accepted {case}");
            assert!(modal.result.is_none());
            assert_eq!(fs::read_dir(out).unwrap().count(), 1);
        }
    }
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
    let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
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
    let mapped_before_frames = app.pid_shell.mapping.serial;
    app.pid_shell
        .batch_convert
        .mapping_sources
        .push(Default::default());
    app.drive_headless_task(old).unwrap();
    assert!(app.pid_shell.batch_convert.preparing.is_some());
    app.drive_headless_task(next).unwrap();
    let bc = &app.pid_shell.batch_convert;
    assert!(bc.prepared.is_some(), "{:?}", bc.status_error);
    assert!(bc.mapping_sources.is_empty());
    assert_ne!(app.pid_shell.mapping.serial, mapped_before_frames);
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
    app.pid_shell
        .batch_convert
        .mapping_sources
        .push(Default::default());
    let _ = batch_convert::update(&mut app, Batch::RestoreOriginals);
    assert!(app.pid_shell.batch_convert.mapping_sources.is_empty());
    assert_eq!(app.pid_shell.batch_convert.inputs, vec![src]);
}

#[test]
fn mapping_from_batch_home_reaches_model_and_invalidates_stale_export() {
    use super::super::mapping::Message as M;
    use crate::io::pid_convert::mapping as model;
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    let scratch = Scratch::new();
    let path = scratch.drawing("mapping-a");
    let original = std::fs::read(&path).unwrap();
    app.pid_shell.batch_convert.inputs = vec![path.clone()];
    let task = batch_convert::update(&mut app, Batch::StartBatch);
    app.drive_headless_task(task).unwrap();
    assert!(!app.pid_shell.batch_convert.mapping_sources.is_empty());
    let source = app
        .pid_shell
        .batch_convert
        .mapping_sources
        .iter()
        .find(|s| s.name.contains("BALL"))
        .unwrap()
        .clone();
    let idx = app
        .pid_shell
        .batch_convert
        .mapping_sources
        .iter()
        .position(|s| s.handle == source.handle)
        .unwrap();
    let shell = |app: &mut OpenCADStudio, m: M| {
        let task = app.update(AppMessage::PidShell(Message::Mapping(m)));
        app.drive_headless_task(task).unwrap();
    };
    shell(&mut app, M::FromBatch);
    assert_eq!(app.pid_shell.current(), Some(PidScreen::LegendMapping));
    assert!(says(&app, "图例映射"));
    render_once(&app);
    shell(&mut app, M::Select(idx));
    shell(&mut app, M::Intent("专用阀门".into()));
    shell(&mut app, M::Reason("未准入".into()));
    shell(&mut app, M::Missing);
    assert!(says(&app, "确认应用"));
    shell(&mut app, M::Commit);
    shell(&mut app, M::Save);
    shell(&mut app, M::Csv);
    let csv = std::fs::read_dir(&scratch.0)
        .unwrap()
        .flatten()
        .find(|e| e.path().extension().is_some_and(|e| e == "csv"))
        .unwrap();
    assert!(std::fs::read_to_string(csv.path())
        .unwrap()
        .contains("专用阀门"));
    let _ = export_modal::open_for(&mut app, ExportScope::Batch);
    let _ = export_modal::update(&mut app, Export::Close);
    shell(&mut app, M::Undo);
    shell(&mut app, M::Select(idx));
    shell(&mut app, M::Reason("非业务标注".into()));
    shell(&mut app, M::Ignore);
    shell(&mut app, M::Commit);
    assert!(app.pid_shell.mapping.snapshot(&path).is_some());
    assert!(model::bound(&crate::io::load_file(&path).unwrap(), source.handle).is_none());
    shell(&mut app, M::Undo);
    assert!(app.pid_shell.mapping.snapshot(&path).is_none());
    shell(&mut app, M::Ignore);
    app.pid_shell.batch_convert.generation += 1;
    shell(&mut app, M::Commit);
    assert!(app.pid_shell.mapping.snapshot(&path).is_none());
    assert_eq!(original, std::fs::read(&path).unwrap());
}

#[test]
fn mapping_single_batch_real_document_choice_and_preflight() {
    use super::super::mapping::Message as M;
    use crate::io::pid_convert::mapping as domain;
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    let dir = Scratch::new();
    let path = dir.drawing("mapping-guard");
    let doc = crate::io::load_file(&path).unwrap();
    let mut doc = doc;
    let handle = doc
        .model_space_entities()
        .find(|e| matches!(e, document::EntityType::Insert(_)))
        .unwrap()
        .common()
        .handle;
    let index = domain::targets(&app.pid_symbols)
        .iter()
        .position(|t| t.kind == "INSTRUMENT" && t.block.ends_with("transmitter"))
        .unwrap();
    let mut owner = PidAuthor::new("INSTRUMENT", "PT-9901");
    owner.props = "{}".into();
    owner.store(&mut doc, handle);
    save_dxf(&doc, &path);
    let orig = fs::read(&path).unwrap();
    let i = review_first(&mut app, &path);
    let send = |app: &mut OpenCADStudio, m: M| {
        let task = app.update(AppMessage::PidShell(Message::Mapping(m)));
        app.drive_headless_task(task).unwrap();
    };
    send(&mut app, M::FromReview);
    render_once(&app);
    send(&mut app, M::Range(domain::Scope::One));
    send(&mut app, M::Reason("用途修正".into()));
    send(&mut app, M::Pick(index));
    send(&mut app, M::Preview);
    send(&mut app, M::Commit);
    let source = app
        .pid_shell
        .batch_convert
        .mapping_sources
        .iter()
        .find(|s| s.name.contains("BALL"))
        .unwrap();
    let h = source.handle;
    let binding = domain::bound(&app.tabs[i].scene.document, h);
    assert!(
        binding.is_some(),
        "expected explicit binding to reach the open document"
    );
    {
        assert_eq!(
            PidAuthor::load(&app.tabs[i].scene.document, document::Handle::new(h))
                .unwrap()
                .tag,
            "PT-9901"
        );
        send(&mut app, M::Undo);
        assert!(domain::bound(&app.tabs[i].scene.document, h).is_none());
    }
    app.read_only = true;
    send(&mut app, M::Preview);
    assert!(says(&app, "只读"));
    app.read_only = false;
    send(&mut app, M::Reason("缺件复核".into()));
    send(&mut app, M::Intent("球阀".into()));
    send(&mut app, M::Missing);
    assert!(says(&app, "确认应用"));
    // The active tab holds a Windows edit lock. An unloaded second input
    // can be replaced independently between the preview and the commit.
    assert_eq!(fs::read(&path).unwrap(), orig);
    send(&mut app, M::Cancel);
    let other = dir.drawing("mapping-replaced");
    recognize(&mut app, std::slice::from_ref(&other));
    send(&mut app, M::FromBatch);
    send(&mut app, M::Reason("缺件复核".into()));
    send(&mut app, M::Intent("球阀".into()));
    send(&mut app, M::Missing);
    assert!(says(&app, "确认应用"));
    fs::write(&other, b"changed").unwrap();
    send(&mut app, M::Commit);
    assert!(says(&app, "换版"));
    assert_eq!(fs::read(other).unwrap(), b"changed");
    assert!(app.pid_shell.mapping.snapshot(&path).is_none());
}

#[test]
fn bind_roundtrip_library_revision_and_source_guard() {
    let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
    use super::super::mapping::Message as M;
    use crate::io::pid_convert::mapping as domain;
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    let dir = Scratch::new();
    let path = dir.drawing("mapping-version");
    let original = fs::read(&path).unwrap();
    recognize(&mut app, std::slice::from_ref(&path));
    let send = |app: &mut OpenCADStudio, m: M| {
        let task = app.update(AppMessage::PidShell(Message::Mapping(m)));
        app.drive_headless_task(task).unwrap();
    };
    send(&mut app, M::FromBatch);
    send(&mut app, M::Reason("暂缺球阀".into()));
    send(&mut app, M::Intent("球阀".into()));
    send(&mut app, M::Missing);
    send(&mut app, M::Commit);
    send(&mut app, M::Save);
    let mut again = launched_default();
    recognize(&mut again, std::slice::from_ref(&path));
    send(&mut again, M::FromBatch);
    let rows = &again.pid_shell.batch_convert.mapping_sources;
    let path2 = path.with_file_name(".autopid-batch-mapping.json");
    let file = domain::Store::open(path2).unwrap();
    assert!(
        matches!(file.data.book.get(&rows[0]).map(|d|&d.choice),Some(domain::Choice::Missing{intent,..}) if intent=="球阀")
    );
    send(&mut again, M::Range(domain::Scope::One));
    send(&mut again, M::Reason("非业务图例".into()));
    send(&mut again, M::Ignore);
    send(&mut again, M::Commit);
    assert!(again.pid_shell.mapping.snapshot(&path).is_some());
    send(&mut again, M::Save);
    let mut reopened = launched_default();
    recognize(&mut reopened, std::slice::from_ref(&path));
    send(&mut reopened, M::FromBatch);
    assert!(reopened.pid_shell.mapping.snapshot(&path).is_some());
    // Both output selections must be valid before the mapping changes.
    // Otherwise a missing seed could mask a stale preflight.
    let out = dir.0.join("restored");
    let seed = dir.0.join("template.pid");
    fs::write(
        &seed,
        crate::io::pid_convert::export::tests::build_synthetic_seed_pid_bytes(),
    )
    .unwrap();
    let _ = export_modal::open_for(&mut reopened, ExportScope::Batch);
    let options = &mut reopened.pid_shell.export_modal;
    options.out_dir = out.to_string_lossy().into_owned();
    if !Path::new(&options.seed_path).is_file() {
        options.seed_path = seed.to_string_lossy().into_owned();
    }
    let before = export_modal::compute_preflight(&reopened);
    assert!(before.can_export, "{before:?}");
    let revision = reopened.pid_shell.mapping.serial;
    send(&mut reopened, M::Restore);
    send(&mut reopened, M::Commit);

    let stale = export_modal::compute_preflight(&reopened);
    assert_ne!(reopened.pid_shell.mapping.serial, revision);
    assert!(!stale.can_export && !stale.can_export_valid_only);
    assert_eq!(stale.valid_batch_count, 0);
    assert!(stale.exclusions.iter().any(|s| s.contains("映射已变更")));
    for write_pid in [true, false] {
        reopened.pid_shell.export_modal.write_pid = write_pid;
        for action in [Export::StartExport, Export::StartExportValidOnly] {
            export(&mut reopened, action);
            let modal = &reopened.pid_shell.export_modal;
            assert!(modal.result.is_none());
            assert!(modal
                .error
                .as_deref()
                .is_some_and(|s| s.contains("映射已变更")));
            assert!(!out.exists(), "stale export wrote files: {stale:?}");
        }
    }

    for write_pid in [false, true] {
        let _ = export_modal::update(&mut reopened, Export::Close);
        let _ = export_modal::open_for(&mut reopened, ExportScope::Batch);
        let target = out.join(if write_pid { "dual" } else { "xml" });
        let options = &mut reopened.pid_shell.export_modal;
        options.write_pid = write_pid;
        options.out_dir = target.to_string_lossy().into_owned();
        let fresh = export_modal::compute_preflight(&reopened);
        assert!(fresh.can_export, "{fresh:?}");
        export(&mut reopened, Export::StartExport);
        let modal = &reopened.pid_shell.export_modal;
        assert!(modal.error.is_none(), "{:?}", modal.error);
        let result = modal.result.as_ref().unwrap();
        assert_eq!(result.files_written, 3 + usize::from(write_pid));
        assert_eq!(result.pid_files, usize::from(write_pid));
        assert_eq!(result.a_b_verified, write_pid);
        assert!(result.strict_vendor_ok && result.items_written > 0);
        assert_eq!(fs::read_dir(&target).unwrap().count(), result.files_written);
        for (file, digest) in &result.artifacts {
            assert_eq!(&crate::io::recovery::sha256_file(file).unwrap(), digest);
        }
        assert!(fs::read_to_string(target.join("mapping-version_Data.xml"))
            .unwrap()
            .contains("BV0201501A"));
    }
    assert_eq!(fs::read(path).unwrap(), original);
}

// The candidate list scrolls inside the right pane. Both tracks must leave
// room for the content when the two viewports overflow at the same time.
fn check_mapping_scrollbars(app: &mut OpenCADStudio) {
    use iced_test::core::widget::{self, operation::Scrollable};
    use iced_test::core::{Rectangle, Vector};

    #[derive(Default)]
    struct Tracks(Vec<(Rectangle, Rectangle)>);

    impl widget::Operation for Tracks {
        fn traverse(&mut self, visit: &mut dyn FnMut(&mut dyn widget::Operation)) {
            visit(self);
        }

        fn scrollable(
            &mut self,
            _id: Option<&widget::Id>,
            bounds: Rectangle,
            content: Rectangle,
            _offset: Vector,
            _state: &mut dyn Scrollable,
        ) {
            if content.height > bounds.height + 1. {
                self.0.push((bounds, content));
            }
        }
    }

    for (width, height) in [(854., 480.), (1024., 576.)] {
        let _ = app.update(AppMessage::WindowResized(width, height));
        let mut renderer = iced::futures::executor::block_on(
            <Renderer as iced_test::core::renderer::Headless>::new(
                renderer::Settings::default(),
                Some("tiny-skia"),
            ),
        )
        .unwrap();
        let mut ui = UserInterface::build(
            app.view_main(),
            iced::Size::new(width, height),
            Cache::default(),
            &mut renderer,
        );
        let mut tracks = Tracks::default();
        ui.operate(&renderer, &mut widget::operation::black_box(&mut tracks));
        tracks.0.retain(|(viewport, _)| viewport.x > width * 0.65);
        assert!(
            tracks.0.len() >= 2,
            "expected nested scrolling at {width}: {:?}",
            tracks.0
        );
        for (outer, inner) in tracks.0 {
            let gap = outer.x + outer.width - inner.x - inner.width;
            assert!(
                gap >= 12.,
                "scrollbar covers mapping content at {width}: {gap}"
            );
        }
    }
    let _ = app.update(AppMessage::WindowResized(1600., 1000.));
}

#[test]
fn ui287_mapping_reference_actions_stay_visible_in_the_middle_pane() {
    use super::super::mapping::Message as Map;
    use crate::ui::wrap_bar::{forget_bounds, recorded_bounds};
    use iced_test::core::renderer::Headless as _;

    let _guard = crate::headless_ui_lock();
    let dir = Scratch::new();
    let mut app = launched_default();
    let path = dir.drawing("M-287");
    let original = fs::read(&path).unwrap();
    recognize(&mut app, std::slice::from_ref(&path));
    let task = app.update(AppMessage::PidShell(Message::Mapping(Map::FromBatch)));
    app.drive_headless_task(task).unwrap();
    assert_eq!(app.pid_shell.current(), Some(PidScreen::LegendMapping));
    assert!(says(&app, "展开图纸"));
    let mut renderer =
        iced::futures::executor::block_on(<Renderer as iced_test::core::renderer::Headless>::new(
            renderer::Settings::default(),
            Some("tiny-skia"),
        ))
        .unwrap();
    for read_only in [false, true] {
        app.read_only = read_only;
        for _ in 0..2 {
            for (width, height) in [(1280, 720), (1920, 1080), (1067, 600), (1600, 1000)] {
                // Use physical client sizes at 125%, deliberately shrinking the same window.
                let size = iced::Size::new(width as f32 / 1.25, height as f32 / 1.25);
                let _ = app.update(AppMessage::WindowResized(size.width, size.height));
                let mut closed = None;
                for open in [false, true] {
                    // Last-drawn rectangles survive a resize, even for clipped children.
                    forget_bounds("PID_MAPPING:");
                    let mut ui = UserInterface::build(
                        app.view_main(),
                        size,
                        Cache::default(),
                        &mut renderer,
                    );
                    ui.draw(
                        &mut renderer,
                        &app.active_theme,
                        &renderer::Style::default(),
                        mouse::Cursor::Unavailable,
                    );
                    drop(ui);
                    if let Some(dir) = std::env::var_os("UI287_PICTURES") {
                        let pixels =
                            renderer.screenshot(Size::new(width, height), 1.25, iced::Color::BLACK);
                        let name = format!(
                            "{width}x{height}-{:?}-readonly{read_only}-open{open}.png",
                            app.pid_shell.theme
                        );
                        image::RgbaImage::from_raw(width, height, pixels)
                            .unwrap()
                            .save(PathBuf::from(dir).join(name))
                            .unwrap();
                    }
                    let at: std::collections::BTreeMap<_, _> =
                        recorded_bounds().into_iter().collect();
                    let context = format!(
                        "{width}x{height} read_only={read_only} open={open} {:?}",
                        app.pid_shell.theme
                    );
                    let button = |id: &str| {
                        *at.get(id)
                            .unwrap_or_else(|| panic!("missing {id} on first paint: {context}"))
                    };
                    let expand = button("PID_MAPPING:reference");
                    let locate = button("PID_MAPPING:locate");
                    let bottom = button("PID_MAPPING:preview").y;
                    let viewport = button("PID_MAPPING:viewport");
                    let first = if open {
                        "PID_MAPPING:drawing"
                    } else {
                        "PID_MAPPING:pair"
                    };
                    let visible = button(first);
                    assert!(
                        viewport.height >= 100. && viewport.y + viewport.height <= bottom,
                        "{context}"
                    );
                    assert!(
                        visible.y < viewport.y + viewport.height
                            && visible.y + visible.height > viewport.y,
                        "{first} {context}"
                    );
                    assert_eq!(at.contains_key("PID_MAPPING:drawing"), open, "{context}");
                    for b in [expand, locate] {
                        assert!(
                            b.x >= viewport.x - 0.1
                                && b.x + b.width <= viewport.x + viewport.width + 0.1
                                && b.y >= 74.
                                && b.y + b.height < viewport.y
                                && b.width >= 64.
                                && (24.0..=35.0).contains(&b.height),
                            "clipped reference action: {b:?} {context}"
                        );
                    }
                    assert!(expand.x + expand.width <= locate.x, "{context}");
                    assert_eq!(expand.y, locate.y, "{context}");
                    if let Some(before) = closed {
                        assert_eq!(before, [expand, locate], "{context}");
                    } else {
                        closed = Some([expand, locate]);
                    }
                    let mut jump =
                        iced_test::Simulator::with_size(Default::default(), size, app.view_main());
                    jump.click("定位原图")
                        .unwrap_or_else(|e| panic!("{context}: {e:?}"));
                    assert!(
                        matches!(
                            jump.into_messages().collect::<Vec<_>>().as_slice(),
                            [AppMessage::PidShell(Message::DrawingInput {
                                tab,
                                generation,
                                screen: PidScreen::LegendMapping,
                                action,
                            })] if *tab == app.tabs[app.active_tab].id
                                && *generation == app.pid_shell.input_generation
                                && matches!(action.as_ref(), Message::Mapping(Map::Locate))
                        ),
                        "{context}"
                    );
                    let label = if open { "收起图纸" } else { "展开图纸" };
                    let mut sim =
                        iced_test::Simulator::with_size(Default::default(), size, app.view_main());
                    sim.click(label)
                        .unwrap_or_else(|e| panic!("{context}: {e:?}"));
                    let events: Vec<_> = sim.into_messages().collect();
                    assert!(
                        matches!(
                            events.as_slice(),
                            [AppMessage::PidShell(Message::DrawingInput {
                                tab,
                                generation,
                                screen: PidScreen::LegendMapping,
                                action,
                            })] if *tab == app.tabs[app.active_tab].id
                                && *generation == app.pid_shell.input_generation
                                && matches!(action.as_ref(), Message::Mapping(Map::ToggleReference))
                        ),
                        "{context}"
                    );
                    for event in events {
                        let _ = app.update(event);
                    }
                }
            }
            let _ = app.update(AppMessage::PidShell(Message::ToggleTheme));
        }
    }
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn mapping_buttons_apply_save_and_undo_in_both_themes() {
    use crate::io::pid_convert::mapping as model;
    use crate::pid::symbols::SymbolLibrary;
    use iced_test::core::renderer::Headless as _;
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let mut app = launched_default();
    let path = dir.drawing("M-233");
    let raw = fs::read(&path).unwrap();
    let lib = include_str!("../../../assets/pid-symbols.json")
        .replace("gate_valve_alt", "unused_valve")
        .replace("gate_valve", "ball_valve")
        .replace("闸阀", "球阀")
        .replace("VALVE_GATE", "VALVE");
    app.pid_symbols = SymbolLibrary::load(&lib).unwrap();
    recognize(&mut app, std::slice::from_ref(&path));
    let click = |app: &mut OpenCADStudio, label: &str| {
        let mut sim = iced_test::Simulator::with_size(
            Default::default(),
            iced::Size::new(1600., 1000.),
            app.view_main(),
        );
        sim.click(label)
            .unwrap_or_else(|e| panic!("{label}: {e:?}"));
        let events: Vec<_> = sim.into_messages().collect();
        assert!(!events.is_empty(), "{label}");
        for event in events {
            let task = app.update(event);
            app.drive_headless_task(task).unwrap();
        }
    };
    let capture = |app: &OpenCADStudio, name: &str| {
        let Some(out) = std::env::var_os("AUTOPID_233_PICTURES") else {
            return;
        };
        let dir = PathBuf::from(out);
        let window = iced::Size::new(1600., 1000.);
        let mut renderer = iced::futures::executor::block_on(Renderer::new(
            renderer::Settings::default(),
            Some("tiny-skia"),
        ))
        .unwrap();
        let mut ui = UserInterface::build(app.view_main(), window, Cache::default(), &mut renderer);
        ui.draw(
            &mut renderer,
            &app.active_theme,
            &renderer::Style::default(),
            mouse::Cursor::Unavailable,
        );
        let pixels =
            renderer.screenshot(iced::Size::new(1600u32, 1000u32), 1.0, iced::Color::BLACK);
        image::RgbaImage::from_raw(1600, 1000, pixels)
            .unwrap()
            .save(dir.join(name))
            .unwrap();
    };
    let mapping_button = format!(
        "图例映射 · {} 处",
        app.pid_shell.batch_convert.mapping_sources.len()
    );
    click(&mut app, &mapping_button);
    assert_eq!(app.pid_shell.current(), Some(PidScreen::LegendMapping));
    check_mapping_scrollbars(&mut app);
    click(&mut app, "球阀 · 阀门");
    capture(&app, "mapping-light.png");
    assert!(says(&app, "展开图纸"));
    click(&mut app, "逐行对照");
    assert!(says(&app, "图例对照"));
    capture(&app, "mapping-rows-gradient.png");
    click(&mut app, "放大核对");
    click(&mut app, "展开图纸");
    assert!(says(&app, "收起图纸"));
    capture(&app, "mapping-open-gradient.png");
    let _ = app.update(AppMessage::PidShell(Message::ToggleTheme));
    assert_eq!(app.pid_shell.theme, PidTheme::Dark);
    assert!(says(&app, "收起图纸"));
    capture(&app, "mapping-open-dark.png");
    click(&mut app, "收起图纸");
    click(&mut app, "逐行对照");
    capture(&app, "mapping-rows-dark.png");
    click(&mut app, "放大核对");
    assert!(says(&app, "展开图纸"));
    capture(&app, "mapping-dark.png");
    click(&mut app, "预览影响");
    assert!(says(&app, "确认应用"), "{:?}", collect_all_texts(&app));
    capture(&app, "mapping-preview.png");
    let _ = app.update(AppMessage::PidShell(Message::ToggleTheme));
    assert!(says(&app, "确认应用"));
    click(&mut app, "确认应用");
    let h = app.pid_shell.batch_convert.mapping_sources[0].handle;
    let snapshot = app
        .pid_shell
        .mapping
        .snapshot(&path)
        .expect("applied model");
    let binding = model::bound(&snapshot, h).unwrap();
    assert!(matches!(&binding.choice,model::Choice::Bound(t) if t.block.ends_with("_ball_valve")));
    click(&mut app, "暂存草稿");
    let file = model::Store::open(dir.0.join(".autopid-batch-mapping.json")).unwrap();
    assert_eq!(file.data.book.items.len(), 1);
    let _ = app.update(AppMessage::PidShell(Message::ToggleTheme));
    click(&mut app, "撤销");
    assert!(app.pid_shell.mapping.snapshot(&path).is_none());
    click(&mut app, "导出清单");
    assert!(fs::read_dir(&dir.0)
        .unwrap()
        .flatten()
        .any(|v| v.path().extension().is_some_and(|x| x == "csv")));
    assert_eq!(fs::read(path).unwrap(), raw);
}

#[test]
fn mapping_saved_ignores_are_used_before_reopening_the_mapping_page() {
    use super::super::mapping::Message as Map;
    let _guard = crate::headless_ui_lock();
    let directory = Scratch::new();
    let path = directory.drawing("map-persist");
    let original = fs::read(&path).unwrap();
    let mut app = launched_default();
    recognize(&mut app, std::slice::from_ref(&path));
    for msg in [
        Map::FromBatch,
        Map::Reason("图例表中的示意图".into()),
        Map::Ignore,
        Map::Commit,
        Map::Save,
    ] {
        let task = app.update(AppMessage::PidShell(Message::Mapping(msg)));
        app.drive_headless_task(task).unwrap();
    }
    drop(app);
    let mut app = launched_default();
    recognize(&mut app, std::slice::from_ref(&path));
    let out = directory.0.join("fresh-export");
    open_xml(&mut app, ExportScope::Batch, &out);
    assert!(
        app.pid_shell.mapping.snapshot(&path).is_some(),
        "a direct export must not re-recognize ignored objects"
    );
    assert!(export_modal::compute_preflight(&app).can_export);
    export(&mut app, Export::StartExport);
    assert_eq!(
        app.pid_shell
            .export_modal
            .result
            .as_ref()
            .unwrap()
            .items_written,
        0
    );
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn mapping_unreadable_saved_file_blocks_only_affected_delivery() {
    let _guard = crate::headless_ui_lock();
    let directory = Scratch::new();
    let path = directory.drawing("map-damaged");
    let cfg = directory.0.join(".autopid-batch-mapping.json");
    fs::write(&cfg, b"invalid-json").unwrap();
    let mut app = launched_default();
    recognize(&mut app, std::slice::from_ref(&path));
    open_xml(
        &mut app,
        ExportScope::Batch,
        &directory.0.join("export-damaged"),
    );
    let pf = export_modal::compute_preflight(&app);
    assert!(!pf.can_export && !pf.can_export_valid_only);
    assert!(pf.exclusions.iter().any(|x| x.contains("映射文件")));
    assert_eq!(fs::read(cfg).unwrap(), b"invalid-json");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "Requires the same frozen drawing pair and independently reviewed choices as mapping_private_pair"]
fn mapping_private_ui_pair_rechecks_model_and_rejects_open_conflicts() {
    use super::super::mapping::Message as Map;
    use crate::io::pid_convert::mapping::{bound, targets, Choice, Scope};
    use std::collections::BTreeMap;
    let _one = crate::headless_ui_lock();
    let root = PathBuf::from(std::env::var_os("AUTOPID_MAPPING_CASE").expect("case"));
    for format in ["dwg", "dxf"] {
        let src = root.join(format).join(format!("sheet.{format}"));
        let original = fs::read(&src).unwrap();
        let expected: BTreeMap<u64, String> =
            serde_json::from_slice(&fs::read(root.join(format!("{format}-choices.json"))).unwrap())
                .unwrap();
        assert!(!expected.is_empty());
        for batch in [true, false] {
            let dir = Scratch::new();
            let path = dir.0.join(format!("drawing.{format}"));
            fs::write(&path, &original).unwrap();
            let mut app = launched_default();
            let send = |app: &mut OpenCADStudio, msg: Map| {
                let job = app.update(AppMessage::PidShell(Message::Mapping(msg)));
                app.drive_headless_task(job).unwrap();
            };
            if batch {
                recognize(&mut app, std::slice::from_ref(&path));
                send(&mut app, Map::FromBatch);
            } else {
                review_first(&mut app, &path);
                send(&mut app, Map::FromReview);
            }
            assert_eq!(app.pid_shell.current(), Some(PidScreen::LegendMapping));
            let catalogue = targets(&app.pid_symbols);
            for (h, block) in &expected {
                let idx = app
                    .pid_shell
                    .batch_convert
                    .mapping_sources
                    .iter()
                    .position(|s| s.handle == *h)
                    .expect("source");
                let pick = catalogue
                    .iter()
                    .position(|t| t.block == *block)
                    .expect("target");
                send(&mut app, Map::Select(idx));
                send(&mut app, Map::Range(Scope::One));
                send(&mut app, Map::Pick(pick));
                send(&mut app, Map::Preview);
                assert!(says(&app, "确认应用"), "missing preview");
                send(&mut app, Map::Commit);
            }
            let snap = app
                .pid_shell
                .mapping
                .snapshot(&path)
                .expect("mapping snapshot");
            for (h, block) in &expected {
                let choice = bound(&snap, *h).expect("binding").choice;
                assert!(matches!(choice,Choice::Bound(t) if t.block==*block));
                if !batch {
                    assert_eq!(
                        bound(&snap, *h),
                        bound(&app.tabs[app.active_tab].scene.document, *h)
                    );
                }
            }
            send(&mut app, Map::Save);
            let mode = if batch {
                ExportScope::Batch
            } else {
                ExportScope::SingleTab(app.active_tab)
            };
            open_xml(&mut app, mode, &dir.0.join("must-not-publish"));
            let pf = export_modal::compute_preflight(&app);
            assert!(!pf.can_export && !pf.can_export_valid_only);
            assert!(
                pf.exclusions.iter().any(|m| m.contains("冲突"))
                    || pf.strict_detail.contains("冲突"),
                "wrong preflight cause: {pf:?}"
            );
            assert!(!dir.0.join("must-not-publish").exists());
            assert_eq!(fs::read(&path).unwrap(), original);
            println!(
                "format={format} batch={batch} reviewed={} unresolved conflicts blocked",
                expected.len()
            );
        }
        assert_eq!(fs::read(src).unwrap(), original);
    }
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

#[test]
fn issue_292_restore_isolates_same_named_drawings_and_configuration() {
    let _lock = crate::headless_ui_lock();
    let (a, b) = (Scratch::new(), Scratch::new());
    let first = a.drawing("same");
    let second = b.drawing("same");
    let mut app = OpenCADStudio::new_for_test();
    recognize(&mut app, std::slice::from_ref(&first));
    recognize(&mut app, std::slice::from_ref(&second));
    let bc = &mut app.pid_shell.batch_convert;
    bc.external_props_path = "B.csv".into();
    bc.class_map_path = "B.json".into();
    bc.seed_pid_path = "B.pid".into();
    bc.preview_only = false;
    bc.search_query = "hidden".into();
    bc.facet = batch_convert::BatchFacet::HasDuplicate;
    let _ = batch_convert::update(&mut app, Batch::RestoreRecent(1));
    let bc = &app.pid_shell.batch_convert;
    assert_eq!(bc.inputs, [first]);
    assert!(
        bc.preview_only
            && bc.external_props_path.is_empty()
            && bc.class_map_path.is_empty()
            && bc.seed_pid_path.is_empty()
    );
    assert!(bc.search_query.is_empty() && bc.facet == batch_convert::BatchFacet::All);
    assert!(bc.results.is_empty() && bc.source_versions.is_empty());
}

#[test]
fn issue_292_missing_recent_input_preserves_current_results() {
    let _lock = crate::headless_ui_lock();
    let (a, b) = (Scratch::new(), Scratch::new());
    let first = a.drawing("same");
    let second = b.drawing("same");
    let mut app = OpenCADStudio::new_for_test();
    recognize(&mut app, std::slice::from_ref(&first));
    recognize(&mut app, std::slice::from_ref(&second));
    fs::remove_file(first).unwrap();
    let _ = batch_convert::update(&mut app, Batch::RestoreRecent(1));
    let bc = &app.pid_shell.batch_convert;
    assert_eq!(bc.inputs, std::slice::from_ref(&second));
    assert_eq!(bc.results[0].path, second);
    assert!(bc.source_versions.contains_key(&second));
    assert!(bc.status_error.is_some());
}

#[test]
fn issue_292_retry_and_restart_only_restore_inputs() {
    let _lock = crate::headless_ui_lock();
    let home = Scratch::new();
    let source = Scratch::new();
    let file = source.drawing("retry");
    let original = fs::read(&file).unwrap();
    fs::write(&file, b"bad drawing").unwrap();
    let mut app = launched_default();
    app.pid_shell.batch_convert.restore_history(Some(&home.0));
    recognize(&mut app, std::slice::from_ref(&file));
    assert!(app.pid_shell.batch_convert.results[0].error.is_some());
    fs::write(&file, original).unwrap();
    let bc = &mut app.pid_shell.batch_convert;
    bc.preview_only = false;
    bc.output_dir = home.0.display().to_string();
    bc.facet = BatchFacet::Failed;
    let task = batch_convert::update(&mut app, Batch::RetryPreview);
    app.drive_headless_task(task).unwrap();
    let bc = &app.pid_shell.batch_convert;
    assert!(bc.preview_only && bc.facet == BatchFacet::All);
    assert!(bc.results[0].error.is_none());
    assert!(bc.outcomes[0].files.is_empty());
    drop(app);
    let mut next = launched_default();
    next.pid_shell.batch_convert.restore_history(Some(&home.0));
    let _ = batch_convert::update(&mut next, Batch::RestoreRecent(0));
    let bc = &next.pid_shell.batch_convert;
    assert_eq!(bc.inputs, [file]);
    assert!(bc.preview_only && bc.source_versions.is_empty() && bc.results.is_empty());
}

#[test]
fn issue_292_review_counts_follow_confirmed_document_and_reversal() {
    let _lock = crate::headless_ui_lock();
    let source = Scratch::new();
    let file = source.drawing("review");
    let mut app = launched_default();
    let i = review_first(&mut app, &file);
    let mut row = app.pid_shell.batch_convert.results[0].clone();
    row.low_count = 7;
    let h = review::collect_queue(&app.tabs[i].scene.document)[0].handle;
    for (tier, n) in [("low", 1), ("confirmed", 0), ("low", 1)] {
        let t = &mut app.tabs[i];
        let mut author = PidAuthor::load(&t.scene.document, h).unwrap();
        let mut props: serde_json::Value = serde_json::from_str(&author.props).unwrap();
        props["_confidence_tier"] = serde_json::json!(tier);
        author.props = props.to_string();
        author.store(&mut t.scene.document, h);
        t.scene.bump_geometry();
        assert_eq!(batch_convert::review_counts(&app, &row).pending(), n);
    }
}

#[test]
fn issue_292_create_project_never_overwrites_and_import_is_explicit() {
    let _lock = crate::headless_ui_lock();
    let dir = Scratch::new();
    let mut app = launched_default();
    let create = Batch::CreateProject(Some(dir.0.clone()));
    let _ = batch_convert::update(&mut app, create.clone());
    let marker = dir.0.join(crate::pid::master_data::PROJECT_FILE);
    let before = fs::read(&marker).unwrap();
    assert!(crate::pid::project_index::list_drawings(&dir.0)
        .unwrap()
        .is_empty());
    let _ = batch_convert::update(&mut app, create);
    assert!(app.pid_shell.batch_convert.status_error.is_some());
    assert_eq!(fs::read(marker).unwrap(), before);
    let input = dir.drawing("new");
    let _ = batch_convert::update(&mut app, Batch::PickedFolder(Some(dir.0.clone())));
    assert_eq!(app.pid_shell.batch_convert.inputs, [input]);
}

#[test]
fn issue_278_review_text_is_reversible_across_both_entries() {
    use super::super::mapping::Message as Map;
    use crate::io::pid_convert::mapping::Store;
    use document::{entities::Text, types::Vector3, EntityType};
    let _one = crate::headless_ui_lock();
    for batch in [true, false] {
        let dir = Scratch::new();
        let path = dir.drawing("text-review");
        let mut doc = crate::io::load_file(&path).unwrap();
        let mut note = Text::with_value("XF00", Vector3::new(50., 104., 0.)).with_height(2.);
        note.common.layer = "11".into();
        doc.add_entity(EntityType::Text(note)).unwrap();
        save_dxf(&doc, &path);
        let original = fs::read(&path).unwrap();
        let enter = |app: &mut OpenCADStudio| {
            if batch {
                recognize(app, std::slice::from_ref(&path));
            } else {
                review_first(app, &path);
            }
            let job = app.update(AppMessage::PidShell(Message::Mapping(if batch {
                Map::FromBatch
            } else {
                Map::FromReview
            })));
            app.drive_headless_task(job).unwrap();
        };
        let send = |app: &mut OpenCADStudio, m: Map| {
            let job = app.update(AppMessage::PidShell(Message::Mapping(m)));
            app.drive_headless_task(job).unwrap();
        };
        let mut app = launched_default();
        enter(&mut app);
        let row = app
            .pid_shell
            .batch_convert
            .mapping_sources
            .iter()
            .find(|r| r.is_text() && r.name == "XF00")
            .unwrap()
            .clone();
        let file = dir.0.join(if batch {
            ".autopid-batch-mapping.json"
        } else {
            "text-review.dxf.mapping.json"
        });
        send(&mut app, Map::FindSource("XF00".into()));
        assert!(says(&app, "排除为非位号"));
        render_once(&app);
        send(&mut app, Map::ExcludeText);
        assert!(!says(&app, "确认应用"));
        send(&mut app, Map::Reason("普通标注".into()));
        send(&mut app, Map::ExcludeText);
        assert!(says(&app, "确认应用"));
        send(&mut app, Map::Cancel);
        assert!(!says(&app, "确认应用"));
        send(&mut app, Map::ExcludeText);
        send(&mut app, Map::Commit);
        assert!(says(&app, "已排除"));
        assert!(app.pid_shell.mapping.snapshot(&path).is_none());
        send(&mut app, Map::Save);
        let stored = Store::open(file.clone()).unwrap().data.book;
        assert_eq!(stored.items.len(), 1);
        assert!(stored.get(&row).is_some());
        send(&mut app, Map::Undo);
        assert!(says(&app, "排除为非位号"));
        drop(app);
        let mut reopened = launched_default();
        enter(&mut reopened);
        send(&mut reopened, Map::Filter("已排除".into()));
        assert!(says(&reopened, "恢复核对"));
        send(&mut reopened, Map::RestoreText);
        send(&mut reopened, Map::Commit);
        assert!(says(&reopened, "排除为非位号"));
        send(&mut reopened, Map::Save);
        let after = Store::open(file).unwrap().data;
        assert!(after.book.items.is_empty());
        assert!(after.history.last().unwrap().get(&row).is_some());
        assert!(reopened.pid_shell.mapping.snapshot(&path).is_none());
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}

#[test]
fn issue_278_changed_member_blocks_reopened_batch_and_keeps_neighbours() {
    use super::super::mapping::Message as Map;
    use crate::io::pid_convert::mapping::{Book, Choice, Scope, Store};
    let _guard = crate::headless_ui_lock();
    let dir = Scratch::new();
    let paths = [dir.drawing("member-a"), dir.drawing("member-b")];
    let original = paths.each_ref().map(|p| fs::read(p).unwrap());
    let mut app = launched_default();
    recognize(&mut app, &paths);
    let current = app.pid_shell.batch_convert.mapping_sources.clone();
    let mut old = current.clone();
    let idx = old
        .iter()
        .position(|s| s.path == paths[0] && s.review.is_some())
        .unwrap();
    let neighbour = old
        .iter()
        .position(|s| s.path == paths[1] && s.review.is_some())
        .unwrap();
    old[idx].members.push(u64::MAX);
    assert!(old[idx].needs_view_review());
    assert!(Book::default()
        .preview(
            &old,
            idx,
            Scope::One,
            Some(Choice::Ignore("示意图".into())),
            String::new()
        )
        .is_err());
    let mut book = Book::default();
    for index in [idx, neighbour] {
        let p = book
            .preview(
                &old,
                index,
                Scope::One,
                Some(if index == idx {
                    Choice::Missing {
                        intent: "待审阀门".into(),
                        reason: "原版选型待核".into(),
                    }
                } else {
                    Choice::Ignore("示意图".into())
                }),
                String::new(),
            )
            .unwrap();
        book.apply(&old, &p).unwrap();
    }
    let mut file = Store::open(dir.0.join(".autopid-batch-mapping.json")).unwrap();
    let mut data = file.data.clone();
    data.book = book;
    file.save(data).unwrap();
    let out = dir.0.join("no-export");
    open_xml(&mut app, ExportScope::Batch, &out);
    assert!(app
        .pid_shell
        .mapping
        .error(&app, &paths[0])
        .is_some_and(|e| e.contains("成员")));
    assert!(app.pid_shell.mapping.snapshot(&paths[0]).is_none());
    assert!(app.pid_shell.mapping.snapshot(&paths[1]).is_some());
    assert!(!export_modal::compute_preflight(&app).can_export);
    assert!(!out.exists());
    let _ = export_modal::update(&mut app, Export::Close);
    for m in [Map::FromBatch, Map::Filter("已失效".into())] {
        let job = app.update(AppMessage::PidShell(Message::Mapping(m)));
        app.drive_headless_task(job).unwrap();
    }
    assert!(says(&app, "图形成员已变化"));
    assert_eq!(paths.each_ref().map(|p| fs::read(p).unwrap()), original);
}

#[test]
#[ignore = "Requires the approved SQ1 pair. No output drawings."]
fn issue_278_read_only_frozen_pilot_review_ui() {
    use super::super::mapping::Message as Map;
    let _guard = crate::headless_ui_lock();
    for (format, key) in [("dwg", "PID_278_SQ1_DWG"), ("dxf", "PID_278_SQ1_DXF")] {
        let input = PathBuf::from(std::env::var_os(key).expect("frozen pilot"));
        let hash = crate::io::recovery::sha256_file(&input).unwrap();
        let doc = crate::io::load_file(&input).unwrap();
        let dir = Scratch::new();
        let path = dir.0.join(format!("pilot.{format}"));
        let rows = crate::io::pid_convert::mapping::review_scan(&doc, &path, &hash);
        let mut app = launched_default();
        let send = |app: &mut OpenCADStudio, m: Map| {
            let job = app.update(AppMessage::PidShell(Message::Mapping(m)));
            app.drive_headless_task(job).unwrap();
        };
        app.pid_shell
            .batch_convert
            .source_versions
            .insert(path.clone(), hash.clone());
        app.pid_shell.batch_convert.mapping_sources = rows.clone();
        send(&mut app, Map::FromBatch);
        send(&mut app, Map::Filter("型式待核".into()));
        assert!(says(&app, "型式待核 4"));
        send(&mut app, Map::FindSource("截止阀".into()));
        assert!(says(&app, "型式待核 3"));
        send(&mut app, Map::FindSource("球阀".into()));
        assert!(says(&app, "型式待核 1"));
        send(&mut app, Map::FindSource(String::new()));
        let mut count = 0;
        for (idx, s) in rows
            .iter()
            .enumerate()
            .filter(|(_, s)| s.needs_view_review())
        {
            send(&mut app, Map::Select(idx));
            assert!(says(&app, &s.tag));
            assert!(says(&app, "1 型焊接") && says(&app, "2 型法兰") && says(&app, "仅此实例"));
            assert!(says(&app, "逐例填写选型依据"));
            render_once(&app);
            count += 1;
        }
        assert_eq!(count, 4);
        assert!(!path.exists());
        assert!(app.pid_shell.mapping.snapshot(&path).is_none());
        assert_eq!(hash, crate::io::recovery::sha256_file(&input).unwrap());
        println!("SQ1 {format} review page: {count} view comparisons, no author edits");
    }
}

fn issue_278_click(app: &mut OpenCADStudio, label: &str) {
    let mut sim = iced_test::Simulator::with_size(
        Default::default(),
        iced::Size::new(1700., 1400.),
        app.view_main(),
    );
    sim.click(label)
        .unwrap_or_else(|e| panic!("{label}: {e:?}"));
    let events: Vec<_> = sim.into_messages().collect();
    assert!(!events.is_empty(), "{label}");
    for event in events {
        let task = app.update(event);
        app.drive_headless_task(task).unwrap();
    }
}

fn issue_278_action(app: &mut OpenCADStudio, action: super::super::mapping::Message) {
    let job = app.update(AppMessage::PidShell(Message::Mapping(action)));
    app.drive_headless_task(job).unwrap();
}

#[test]
fn issue_278_history_restores_live_exception_and_rechecks_before_export() {
    use super::super::mapping::Message as Map;
    use crate::io::pid_convert::mapping::Store;
    use crate::pid::persist::PidAuthor;
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let path = dir.drawing("exception-history");
    let original = fs::read(&path).unwrap();
    let mut app = launched_default();
    let i = review_first(&mut app, &path);
    let rows = app.pid_shell.batch_convert.mapping_sources.clone();
    let idx = rows.iter().position(|s| s.review.is_some()).unwrap();
    let h = document::Handle::new(rows[idx].handle);
    let file = path.with_file_name("exception-history.dxf.mapping.json");
    let author = |app: &OpenCADStudio| PidAuthor::load(&app.tabs[i].scene.document, h);
    let initial = author(&app).expect("promoted valve");
    for m in [
        Map::FromReview,
        Map::Select(idx),
        Map::Reason("仅本例".into()),
        Map::Ignore,
        Map::Commit,
        Map::Save,
    ] {
        issue_278_action(&mut app, m);
    }
    assert!(author(&app).is_none());
    assert!(
        Store::open(file.clone())
            .unwrap()
            .data
            .book
            .get(&rows[idx])
            .unwrap()
            .exception
    );
    let out = dir.0.join("check-only");
    open_xml(&mut app, ExportScope::SingleTab(i), &out);
    assert!(export_modal::compute_preflight(&app).can_export);
    issue_278_action(&mut app, Map::Revert);
    assert!(!export_modal::compute_preflight(&app).can_export);
    let _ = export_modal::update(&mut app, Export::Close);
    open_xml(&mut app, ExportScope::SingleTab(i), &out);
    assert!(export_modal::compute_preflight(&app).can_export);
    assert!(!out.exists());
    assert!(Store::open(file).unwrap().data.book.items.is_empty());
    let live = author(&app).expect("reverting an ignore must restore the live valve");
    assert_eq!((live.type_code, live.tag), (initial.type_code, initial.tag));
    assert_eq!(original, fs::read(&path).unwrap());
}

#[test]
fn issue_278_history_restore_cancel_and_undo_preserve_manual_peer() {
    use super::super::mapping::Message as Map;
    use crate::io::pid_convert::mapping::{Choice, Scope, Store};
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let paths = [dir.drawing("except-left"), dir.drawing("except-right")];
    let original = paths.each_ref().map(|p| fs::read(p).unwrap());
    let mut app = launched_default();
    recognize(&mut app, &paths);
    let rows = app.pid_shell.batch_convert.mapping_sources.clone();
    let [i, j] = paths.each_ref().map(|p| {
        rows.iter()
            .position(|s| s.path == *p && s.review.is_some())
            .unwrap()
    });
    assert_eq!(rows[i].group(), rows[j].group());
    let file = dir.0.join(".autopid-batch-mapping.json");
    let saved = || Store::open(file.clone()).unwrap().data.book;
    for m in [
        Map::FromBatch,
        Map::Select(j),
        Map::Reason("保留我的例外".into()),
        Map::Ignore,
        Map::Commit,
        Map::Save,
        Map::Select(i),
        Map::Range(Scope::Batch),
        Map::Reason("组内示意".into()),
        Map::Ignore,
    ] {
        issue_278_action(&mut app, m);
    }
    assert!(says(&app, "已保护 1 处"));
    issue_278_action(&mut app, Map::Cancel);
    assert!(saved().get(&rows[i]).is_none());
    for m in [Map::Ignore, Map::Commit, Map::Save] {
        issue_278_action(&mut app, m);
    }
    let both = saved();
    let peer = both.get(&rows[j]).unwrap();
    assert!(peer.exception);
    assert!(matches!(&peer.choice, Choice::Ignore(s) if s == "保留我的例外"));
    assert!(both.get(&rows[i]).is_some());
    drop(app);
    let mut app = launched_default();
    recognize(&mut app, &paths);
    for m in [
        Map::FromBatch,
        Map::Select(i),
        Map::Restore,
        Map::Commit,
        Map::Save,
    ] {
        issue_278_action(&mut app, m);
    }
    assert!(saved().get(&rows[i]).is_none());
    assert_eq!(saved().get(&rows[j]), Some(peer));
    for m in [Map::Undo, Map::Save] {
        issue_278_action(&mut app, m);
    }
    assert_eq!(saved(), both);
    assert_eq!(original, paths.each_ref().map(|p| fs::read(p).unwrap()));
}

#[test]
fn issue_278_history_stale_locate_and_restore_require_explicit_review() {
    use super::super::mapping::Message as Map;
    use crate::io::pid_convert::mapping::{Choice, Scope, Store};
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let paths = [dir.drawing("prior-a"), dir.drawing("prior-b")];
    let original = paths.each_ref().map(|p| fs::read(p).unwrap());
    let mut app = launched_default();
    recognize(&mut app, &paths);
    let mut past = app.pid_shell.batch_convert.mapping_sources.clone();
    let [i, j] = paths.each_ref().map(|p| {
        past.iter()
            .position(|s| s.path == *p && s.review.is_some())
            .unwrap()
    });
    let now = past[i].clone();
    past[i].members.push(u64::MAX);
    let path = dir.0.join(".autopid-batch-mapping.json");
    let mut store = Store::open(path.clone()).unwrap();
    let mut data = store.data.clone();
    for n in [i, j] {
        let change = data
            .book
            .preview(
                &past,
                n,
                Scope::One,
                Some(Choice::Missing {
                    intent: "原版专用阀".into(),
                    reason: "原版本记录".into(),
                }),
                String::new(),
            )
            .unwrap();
        data.book.apply(&past, &change).unwrap();
    }
    let before = data.book.clone();
    store.save(data).unwrap();
    issue_278_action(&mut app, Map::FromBatch);
    issue_278_click(&mut app, "已失效 1");
    issue_278_click(&mut app, "定位原图");
    assert_eq!(app.pid_shell.current(), Some(PidScreen::Review));
    let tab = &app.tabs[app.active_tab];
    assert_eq!(tab.current_path.as_ref(), Some(&paths[0]));
    let selected = tab.scene.selected_handles_in_order();
    assert!(now
        .focus_handles()
        .iter()
        .all(|&h| selected.contains(&document::Handle::new(h))));
    issue_278_action(&mut app, Map::FromReview);
    assert!(says(&app, "图形成员已变化"));
    issue_278_click(&mut app, "恢复");
    assert!(says(&app, "确认应用"));
    issue_278_click(&mut app, "取消");
    assert!(app.pid_shell.mapping.error(&app, &paths[0]).is_some());
    for label in ["恢复", "确认应用", "暂存草稿"] {
        issue_278_click(&mut app, label);
    }
    let restored = Store::open(path.clone()).unwrap().data;
    assert_eq!(restored.book.get(&past[j]), before.get(&past[j]));
    assert!(restored.book.get(&now).is_none());
    assert!(restored.book.stale_reason(&now).is_none());
    assert!(restored.book.get(&past[i]).is_none());
    assert_eq!(restored.history.last(), Some(&before));
    for m in [Map::Undo, Map::Save] {
        issue_278_action(&mut app, m);
    }
    assert_eq!(Store::open(path).unwrap().data.book, before);
    assert!(app.pid_shell.mapping.error(&app, &paths[0]).is_some());
    assert_eq!(original, paths.each_ref().map(|p| fs::read(p).unwrap()));
}

#[test]
fn issue_278_history_external_change_blocks_commit_and_reloads_the_live_exception() {
    use super::super::mapping::Message as Map;
    use crate::io::pid_convert::mapping::{Book, Store};
    use crate::pid::persist::PidAuthor;
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let path = dir.drawing("external");
    let mut app = launched_default();
    let i = review_first(&mut app, &path);
    let source = app
        .pid_shell
        .batch_convert
        .mapping_sources
        .iter()
        .find(|s| s.review.is_some())
        .unwrap()
        .clone();
    let h = document::Handle::new(source.handle);
    let author = |app: &OpenCADStudio| PidAuthor::load(&app.tabs[i].scene.document, h);
    let initial = author(&app).unwrap();
    for m in [
        Map::FromReview,
        Map::Reason("本图例外".into()),
        Map::Ignore,
        Map::Commit,
        Map::Save,
        Map::Restore,
    ] {
        issue_278_action(&mut app, m);
    }
    assert!(author(&app).is_none());
    let file = path.with_file_name("external.dxf.mapping.json");
    let mut other = Store::open(file.clone()).unwrap();
    let mut next = other.data.clone();
    next.book = Book::default();
    other.save(next).unwrap();
    let bytes = fs::read(&file).unwrap();
    for m in [Map::Commit, Map::Undo, Map::Revert] {
        issue_278_action(&mut app, m);
        assert!(says(&app, "其他窗口"));
        assert!(author(&app).is_none());
        assert!(app.pid_shell.mapping.error(&app, &path).is_some());
        assert_eq!(fs::read(&file).unwrap(), bytes);
    }
    issue_278_action(&mut app, Map::Reload);
    assert_eq!(author(&app).unwrap(), initial);
    issue_278_action(&mut app, Map::Commit);
    assert!(says(&app, "重新预览"));
    assert_eq!(fs::read(file).unwrap(), bytes);
}

#[test]
fn issue_278_history_revert_does_not_overwrite_later_edits() {
    use super::super::mapping::Message as Map;
    use crate::pid::persist::PidAuthor;
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let path = dir.drawing("later");
    let mut app = launched_default();
    let i = review_first(&mut app, &path);
    let handle = app
        .pid_shell
        .batch_convert
        .mapping_sources
        .iter()
        .find(|s| s.review.is_some())
        .unwrap()
        .handle;
    let h = document::Handle::new(handle);
    for m in [
        Map::FromReview,
        Map::Reason("示意图".into()),
        Map::Ignore,
        Map::Commit,
        Map::Save,
    ] {
        issue_278_action(&mut app, m);
    }
    let file = path.with_file_name("later.dxf.mapping.json");
    let bytes = fs::read(&file).unwrap();
    assert!(PidAuthor::load(&app.tabs[i].scene.document, h).is_none());
    let mut manual = PidAuthor::new("VALVE_BALL", "BV990011A");
    manual.tag_source = "manual".into();
    manual.store(&mut app.tabs[i].scene.document, h);
    app.tabs[i].scene.bump_geometry();
    for m in [Map::Undo, Map::Revert, Map::Reload] {
        issue_278_action(&mut app, m);
        assert!(says(&app, "后续编辑"));
        assert_eq!(
            PidAuthor::load(&app.tabs[i].scene.document, h),
            Some(manual.clone())
        );
        assert_eq!(fs::read(&file).unwrap(), bytes);
    }
}

#[test]
fn issue_278_history_revert_rechecks_unloaded_source_before_removing_last_choice() {
    use super::super::mapping::Message as Map;
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let path = dir.drawing("replaced");
    let mut app = launched_default();
    recognize(&mut app, std::slice::from_ref(&path));
    for m in [
        Map::FromBatch,
        Map::Reason("示意图".into()),
        Map::Ignore,
        Map::Commit,
        Map::Save,
    ] {
        issue_278_action(&mut app, m);
    }
    let file = dir.0.join(".autopid-batch-mapping.json");
    let bytes = fs::read(&file).unwrap();
    fs::write(&path, b"changed").unwrap();
    for m in [Map::Undo, Map::Revert] {
        issue_278_action(&mut app, m);
        assert!(says(&app, "换版"));
        assert_eq!(fs::read(&file).unwrap(), bytes);
        assert!(app.pid_shell.mapping.snapshot(&path).is_some());
    }
}

#[test]
#[ignore = "Requires an approved manifest of frozen source versions and changed members"]
fn issue_278_read_only_changed_source_history() {
    use crate::io::pid_convert::mapping::{review_scan, Book, Source};
    use crate::pid::persist::{PidAuthor, PID_AUTHOR_APP};
    use std::collections::BTreeSet;

    #[derive(serde::Deserialize, PartialEq, Eq)]
    struct Change {
        handle: u64,
        old: Vec<u64>,
        current: Vec<u64>,
        labels: Vec<u64>,
    }
    #[derive(serde::Deserialize)]
    struct Input {
        sheet: String,
        fmt: String,
        path: PathBuf,
        hash: String,
        changes: Vec<Change>,
    }

    let manifest = std::env::var_os("PID_278_CHANGED_SOURCES").expect("manifest");
    let inputs: Vec<Input> = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
    assert_eq!(inputs.len(), 46);
    let mut sheets = BTreeSet::new();
    let mut paths = BTreeSet::new();
    let mut total = 0;
    for pair in inputs.as_chunks::<2>().0 {
        assert!(pair[0].sheet == pair[1].sheet && sheets.insert(&pair[0].sheet));
        assert!(pair[0].changes == pair[1].changes && !pair[0].changes.is_empty());
        total += pair[0].changes.len();
    }
    assert_eq!(total, 177);
    for fmt in ["dwg", "dxf"] {
        let (mut sources, mut authors, mut choices, mut proofs) = (0, 0, 0, 0);
        let (mut changed, mut old_hits, mut current_hits, mut conflicts) = (0, 0, 0, 0);
        let mut checked = BTreeSet::new();
        for input in inputs.iter().filter(|i| i.fmt == fmt) {
            assert!(checked.insert(&input.sheet) && paths.insert(&input.path));
            assert!(input
                .path
                .extension()
                .unwrap()
                .to_string_lossy()
                .eq_ignore_ascii_case(fmt));
            let (doc, hash) = batch_convert::load_version(&input.path, Some(&input.hash))
                .expect("frozen source changed or unreadable");
            sources += 1;
            for entity in doc.model_space_entities() {
                let common = entity.common();
                if common.extended_data.get_record(PID_AUTHOR_APP).is_none() {
                    continue;
                }
                let author = PidAuthor::load(&doc, common.handle).expect("invalid author record");
                authors += 1;
                if !author.props.trim().is_empty() {
                    let props: serde_json::Value =
                        serde_json::from_str(&author.props).expect("unreadable props");
                    choices += usize::from(props.get("_legend_mapping").is_some());
                    proofs += usize::from(props.get("_legend_source").is_some());
                }
            }
            let rows = review_scan(&doc, &input.path, &hash);
            let mut seen = BTreeSet::new();
            for c in &input.changes {
                assert!(seen.insert(c.handle));
                let mut matching = rows
                    .iter()
                    .filter(|s| s.is_review_valve() && s.handle == c.handle);
                let s = matching.next().expect("current valve not found");
                assert!(
                    matching.next().is_none() && s.members == c.current && s.labels == c.labels
                );
                assert!(
                    c.old.len() < c.current.len() && c.old.iter().all(|h| c.current.contains(h))
                );
                assert!(c
                    .current
                    .iter()
                    .chain(&c.labels)
                    .all(|&h| doc.get_entity(document::Handle::new(h)).is_some()));
                let prior = Source {
                    members: c.old.clone(),
                    ..s.clone()
                };
                assert!(prior.review_origin() == s.review_origin() && prior.id() != s.id());
                changed += 1;
                let mut book = Book::default();
                book.import_binding(&doc, s);
                old_hits += usize::from(
                    book.proofs
                        .get(&s.review_origin())
                        .is_some_and(|p| p.source == prior.id() && p.members == c.old),
                );
                current_hits += usize::from(book.get(s).is_some());
                conflicts += usize::from(book.stale_reason(s).is_some());
            }
            assert!(crate::io::recovery::sha256_file(&input.path).unwrap() == hash);
        }
        assert!(checked == sheets && changed == total);
        println!("history {fmt} sources={sources} changed={changed} author_records={authors} embedded_choices={choices} proofs={proofs}");
        if choices == 0 && proofs == 0 {
            println!("history {fmt} embedded replay unavailable (no records)");
        } else {
            println!("history {fmt} old_source_matches={old_hits} current_matches={current_hits} conflicts={conflicts}");
        }
    }
}

#[test]
fn issue_278_history_restore_keeps_unsaved_tag_and_resets_old_preflight() {
    use super::super::mapping::Message as Map;
    use crate::pid::persist::PidAuthor;
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let path = dir.drawing("edited");
    let bytes = fs::read(&path).unwrap();
    let mut app = launched_default();
    let i = review_first(&mut app, &path);
    let s = app
        .pid_shell
        .batch_convert
        .mapping_sources
        .iter()
        .find(|s| s.review.is_some())
        .unwrap();
    let h = document::Handle::new(s.handle);
    let author = |app: &OpenCADStudio| PidAuthor::load(&app.tabs[i].scene.document, h);
    let mut manual = author(&app).unwrap();
    manual.tag_source = "manual".into();
    manual.tag = "BV991100A".into();
    let mut props: serde_json::Value = serde_json::from_str(&manual.props).unwrap();
    props["spec"] = serde_json::json!("kept");
    manual.props = props.to_string();
    manual.store(&mut app.tabs[i].scene.document, h);
    app.tabs[i].dirty = true;
    app.tabs[i].scene.bump_geometry();
    for m in [
        Map::FromReview,
        Map::Reason("人工例外".into()),
        Map::Ignore,
        Map::Commit,
        Map::Save,
    ] {
        issue_278_action(&mut app, m);
    }
    assert!(author(&app).is_none());
    let out = dir.0.join("preflight");
    open_xml(&mut app, ExportScope::SingleTab(i), &out);
    let before = app.pid_shell.mapping.serial;
    for m in [Map::Restore, Map::Commit] {
        issue_278_action(&mut app, m);
    }
    assert_eq!(author(&app).as_ref(), Some(&manual));
    assert!(app.tabs[i].dirty);
    assert_ne!(app.pid_shell.mapping.serial, before);
    assert!(!export_modal::compute_preflight(&app).can_export);
    let _ = export_modal::update(&mut app, Export::Close);
    issue_278_action(&mut app, Map::Undo);
    assert!(author(&app).is_none());
    issue_278_action(&mut app, Map::Revert);
    assert_eq!(author(&app), Some(manual));
    assert!(!out.exists());
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

#[test]
fn issue_278_history_click_restore_after_cold_open_and_undo_revert() {
    use super::super::mapping::Message as Map;
    use crate::io::pid_convert::mapping::Store;
    use crate::pid::persist::PidAuthor;
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let path = dir.drawing("cold-case");
    let file = path.with_file_name("cold-case.dxf.mapping.json");
    let original = fs::read(&path).unwrap();
    let mut app = launched_default();
    let i = review_first(&mut app, &path);
    let source = app
        .pid_shell
        .batch_convert
        .mapping_sources
        .iter()
        .find(|s| s.review.is_some())
        .unwrap()
        .clone();
    let h = document::Handle::new(source.handle);
    let author = |app: &OpenCADStudio| PidAuthor::load(&app.tabs[app.active_tab].scene.document, h);
    let initial = PidAuthor::load(&app.tabs[i].scene.document, h).unwrap();
    for m in [
        Map::FromReview,
        Map::Reason("本例示意".into()),
        Map::Ignore,
        Map::Commit,
        Map::Save,
    ] {
        issue_278_action(&mut app, m);
    }
    drop(app);
    let mut app = launched_default();
    review_first(&mut app, &path);
    issue_278_action(&mut app, Map::FromReview);

    assert!(author(&app).is_none());
    let saved = || Store::open(file.clone()).unwrap().data.book;
    let before = saved();
    assert!(before.get(&source).unwrap().exception);
    for label in ["已忽略 1", "恢复", "取消"] {
        issue_278_click(&mut app, label);
    }
    assert_eq!(saved(), before);
    assert!(author(&app).is_none());
    for label in ["恢复", "确认应用", "暂存草稿"] {
        issue_278_click(&mut app, label);
    }
    assert_eq!(author(&app).as_ref(), Some(&initial));
    assert!(saved().get(&source).is_none());
    issue_278_click(&mut app, "恢复旧版");
    assert!(author(&app).is_none());
    assert_eq!(saved(), before);
    issue_278_click(&mut app, "撤销");
    issue_278_click(&mut app, "暂存草稿");
    assert_eq!(author(&app).as_ref(), Some(&initial));
    assert!(saved().get(&source).is_none());
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn issue_278_history_embedded_conflict_survives_reload_until_explicit_restore() {
    use super::super::mapping::Message as Map;
    use crate::io::pid_convert::mapping::{
        bound, Choice, Decision, ReviewStamp, Scope, Store, Target,
    };
    use crate::pid::persist::PidAuthor;
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let path = dir.drawing("embedded");
    let file = path.with_file_name("embedded.dxf.mapping.json");
    let bytes = fs::read(&path).unwrap();
    let mut app = launched_default();
    let i = review_first(&mut app, &path);
    let rows = app.pid_shell.batch_convert.mapping_sources.clone();
    let pos = rows.iter().position(|s| s.review.is_some()).unwrap();
    let s = &rows[pos];
    let h = document::Handle::new(s.handle);
    let mut author = PidAuthor::load(&app.tabs[i].scene.document, h).unwrap();
    let mut props: serde_json::Value = serde_json::from_str(&author.props).unwrap();
    let mut old = s.clone();
    old.members.push(u64::MAX);
    let d = Decision {
        choice: Choice::Bound(Target::default()),
        group: old.group(),
        exception: true,
        reason: "原图旧选型".into(),
    };
    props["_legend_mapping"] = serde_json::json!(d);
    props["_legend_source"] = serde_json::json!(ReviewStamp::new(&old));
    props["spec"] = serde_json::json!("kept");
    author.props = props.to_string();
    author.store(&mut app.tabs[i].scene.document, h);
    let mut st = Store::open(file.clone()).unwrap();
    let mut data = st.data.clone();
    let preview = data
        .book
        .preview(
            &rows,
            pos,
            Scope::One,
            Some(Choice::Ignore("例外".into())),
            String::new(),
        )
        .unwrap();
    data.book.apply(&rows, &preview).unwrap();
    st.save(data).unwrap();
    let saved = fs::read(&file).unwrap();
    for m in [Map::FromReview, Map::Reload] {
        issue_278_action(&mut app, m);
        let error = app.pid_shell.mapping.error(&app, &path);
        assert!(
            error.as_deref().is_some_and(|e| e.contains("成员")),
            "{error:?}"
        );
        assert_eq!(
            bound(&app.tabs[i].scene.document, s.handle),
            Some(d.clone())
        );
        assert_eq!(fs::read(&file).unwrap(), saved);
    }
    for m in [
        Map::Filter("已失效".into()),
        Map::Restore,
        Map::Commit,
        Map::Save,
    ] {
        issue_278_action(&mut app, m);
    }
    assert!(bound(&app.tabs[i].scene.document, s.handle).is_none());
    let a = PidAuthor::load(&app.tabs[i].scene.document, h).unwrap();
    let props: serde_json::Value = serde_json::from_str(&a.props).unwrap();
    assert_eq!(props["spec"], "kept");
    assert!(props.get("_legend_source").is_none());
    let reopened = Store::open(file).unwrap();
    assert!(reopened.data.book.get(s).is_none() && reopened.data.book.stale_reason(s).is_none());
    issue_278_action(&mut app, Map::Undo);
    assert_eq!(bound(&app.tabs[i].scene.document, s.handle), Some(d));
    assert!(app.pid_shell.mapping.error(&app, &path).is_some());
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn issue_278_history_text_only_restore_does_not_replace_live_valves() {
    use super::super::mapping::Message as Map;
    use crate::pid::persist::PidAuthor;
    use document::{entities::Text, types::Vector3, EntityType};
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let path = dir.drawing("mixed");
    let mut doc = crate::io::load_file(&path).unwrap();
    let mut note = Text::with_value("XF00", Vector3::new(50., 104., 0.)).with_height(2.);
    note.common.layer = "11".into();
    doc.add_entity(EntityType::Text(note)).unwrap();
    save_dxf(&doc, &path);
    let original = fs::read(&path).unwrap();
    let mut app = launched_default();
    let i = review_first(&mut app, &path);
    let s = app
        .pid_shell
        .batch_convert
        .mapping_sources
        .iter()
        .find(|s| s.is_review_valve())
        .unwrap()
        .clone();
    for m in [
        Map::FromReview,
        Map::Filter("阀门".into()),
        Map::Reason("仅此实例".into()),
        Map::Ignore,
        Map::Commit,
        Map::Save,
    ] {
        issue_278_action(&mut app, m);
    }
    let h = document::Handle::new(s.handle);
    assert!(PidAuthor::load(&app.tabs[i].scene.document, h).is_none());
    let version = app.tabs[i].scene.geometry_epoch;
    let file = path.with_file_name("mixed.dxf.mapping.json");
    for m in [
        Map::FindSource("XF00".into()),
        Map::Reason("非位号".into()),
        Map::ExcludeText,
        Map::Commit,
        Map::Save,
        Map::RestoreText,
        Map::Commit,
        Map::Save,
        Map::Revert,
        Map::Undo,
    ] {
        let revert = matches!(m, Map::Revert);
        let saved = matches!(m, Map::Save);
        issue_278_action(&mut app, m);
        assert_eq!(version, app.tabs[i].scene.geometry_epoch);
        assert!(PidAuthor::load(&app.tabs[i].scene.document, h).is_none());
        if saved || revert {
            let data = crate::io::pid_convert::mapping::Store::open(file.clone())
                .unwrap()
                .data;
            assert_eq!(
                data.book.items.len(),
                if revert || data.history.len() == 2 {
                    2
                } else {
                    1
                }
            );
        }
    }
    assert!(says(&app, "已撤销整次映射"));
    assert_eq!(original, fs::read(path).unwrap());
}

#[test]
fn issue_278_history_sheet_neighbour_and_failed_revert_are_atomic() {
    use super::super::mapping::Message as Map;
    use crate::io::pid_convert::mapping::{Scope, Store};
    use crate::pid::persist::PidAuthor;
    use document::{
        entities::{Insert, Text},
        types::Vector3,
        EntityType,
    };
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let path = dir.drawing("same-sheet");
    let mut doc = crate::io::load_file(&path).unwrap();
    let mut valve = Insert::new("BALL VALVE TYPE 2", Vector3::new(150., 100., 0.));
    valve.common.layer = "11".into();
    doc.add_entity(EntityType::Insert(valve)).unwrap();
    let mut note = Text::with_value("BV0201502A", Vector3::new(147., 106., 0.)).with_height(2.5);
    note.common.layer = "11".into();
    doc.add_entity(EntityType::Text(note)).unwrap();
    save_dxf(&doc, &path);
    let original = fs::read(&path).unwrap();
    let mut app = launched_default();
    let i = review_first(&mut app, &path);
    let rows = app.pid_shell.batch_convert.mapping_sources.clone();
    let [left, right] = ["BV0201501A", "BV0201502A"].map(|tag| {
        rows.iter()
            .position(|s| s.is_review_valve() && s.tag == tag)
            .unwrap()
    });
    assert_eq!(rows[left].group(), rows[right].group());
    let authors = |app: &OpenCADStudio| {
        [left, right].map(|n| {
            PidAuthor::load(
                &app.tabs[i].scene.document,
                document::Handle::new(rows[n].handle),
            )
        })
    };
    let initial = authors(&app);
    assert!(initial.iter().all(Option::is_some));
    for m in [
        Map::FromReview,
        Map::Select(right),
        Map::Reason("保留右侧".into()),
        Map::Ignore,
        Map::Commit,
        Map::Save,
        Map::Select(left),
        Map::Range(Scope::Sheet),
        Map::Reason("本图同组".into()),
        Map::Ignore,
    ] {
        issue_278_action(&mut app, m);
    }
    assert!(says(&app, "已保护 1 处"));
    for m in [Map::Commit, Map::Save] {
        issue_278_action(&mut app, m);
    }
    let file = path.with_file_name("same-sheet.dxf.mapping.json");
    let saved = fs::read(&file).unwrap();
    let both = Store::open(file.clone()).unwrap().data.book;
    assert_eq!(authors(&app), [None, None]);
    let other = file.with_extension("json.writing");
    fs::write(&other, b"occupied").unwrap();
    let serial = app.pid_shell.mapping.serial;
    issue_278_action(&mut app, Map::Revert);
    assert!(says(&app, "并行保存"));
    assert_eq!(fs::read(&file).unwrap(), saved);
    assert_eq!(fs::read(&other).unwrap(), b"occupied");
    assert_eq!(authors(&app), [None, None]);
    assert_eq!(app.pid_shell.mapping.serial, serial);
    fs::remove_file(other).unwrap();
    issue_278_action(&mut app, Map::Revert);
    assert_eq!(authors(&app), [initial[0].clone(), None]);
    let after = Store::open(file.clone()).unwrap().data.book;
    assert_eq!(after.get(&rows[right]), both.get(&rows[right]));
    assert!(after.get(&rows[left]).is_none());
    for m in [Map::Select(right), Map::Restore, Map::Commit, Map::Save] {
        issue_278_action(&mut app, m);
    }
    assert_eq!(authors(&app), initial);
    assert!(Store::open(file).unwrap().data.book.items.is_empty());
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn issue_278_history_reopening_unloaded_batch_cannot_override_embedded_evidence() {
    use super::super::mapping::Message as Map;
    use crate::io::pid_convert::mapping::{Choice, Decision, ReviewStamp, Scope, Store, Target};
    use crate::pid::persist::PidAuthor;
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let path = dir.drawing("unloaded");
    let mut doc = crate::io::load_file(&path).unwrap();
    let mut row = crate::io::pid_convert::mapping::review_scan(&doc, &path, "prior")
        .into_iter()
        .find(|s| s.is_review_valve())
        .unwrap();
    row.members.push(u64::MAX);
    let d = Decision {
        choice: Choice::Bound(Target::default()),
        group: row.group(),
        exception: true,
        reason: "原图旧决定".into(),
    };
    crate::io::pid_convert::promote_sheet_to_author(&mut doc, &Default::default()).unwrap();
    let h = document::Handle::new(row.handle);
    let mut owner = PidAuthor::load(&doc, h).unwrap();
    let mut props: serde_json::Value = serde_json::from_str(&owner.props).unwrap();
    props["_legend_mapping"] = serde_json::json!(d);
    props["_legend_source"] = serde_json::json!(ReviewStamp::new(&row));
    owner.props = props.to_string();
    owner.store(&mut doc, h);
    save_dxf(&doc, &path);
    let bytes = fs::read(&path).unwrap();
    let mut app = launched_default();
    recognize(&mut app, std::slice::from_ref(&path));
    let rows = app.pid_shell.batch_convert.mapping_sources.clone();
    assert!(
        app.pid_shell.batch_convert.results[0].error.is_none(),
        "{:?}",
        app.pid_shell.batch_convert.results[0].error
    );
    let pos = rows
        .iter()
        .position(|s| s.is_review_valve())
        .expect("reopened valve");
    let reopened = crate::io::load_file(&path).unwrap();
    assert!(
        crate::io::pid_convert::mapping::bound(&reopened, rows[pos].handle).is_some(),
        "embedded decision missing after cold open"
    );
    let file = dir.0.join(".autopid-batch-mapping.json");
    let mut st = Store::open(file.clone()).unwrap();
    let mut data = st.data.clone();
    let p = data
        .book
        .preview(
            &rows,
            pos,
            Scope::One,
            Some(Choice::Ignore("本批示意".into())),
            String::new(),
        )
        .unwrap();
    data.book.apply(&rows, &p).unwrap();
    st.save(data).unwrap();
    let saved = fs::read(&file).unwrap();
    let out = dir.0.join("blocked");
    open_xml(&mut app, ExportScope::Batch, &out);
    assert!(app
        .pid_shell
        .mapping
        .error(&app, &path)
        .is_some_and(|e| e.contains("成员")));
    assert!(app.pid_shell.mapping.snapshot(&path).is_none());
    assert!(!export_modal::compute_preflight(&app).can_export);
    let _ = export_modal::update(&mut app, Export::Close);
    for m in [
        Map::FromBatch,
        Map::Filter("已失效".into()),
        Map::Locate,
        Map::FromReview,
        Map::Reload,
    ] {
        issue_278_action(&mut app, m);
    }
    assert!(says(&app, "图形成员已变化"));
    for m in [Map::Restore, Map::Commit] {
        issue_278_action(&mut app, m);
    }
    assert!(says(&app, "缺少未映射版本"));
    assert!(app.pid_shell.mapping.error(&app, &path).is_some());
    assert_eq!(fs::read(file).unwrap(), saved);
    assert_eq!(fs::read(path).unwrap(), bytes);
    assert!(!out.exists());
}

#[test]
fn issue_278_history_corrupt_store_reloads_only_after_valid_replacement() {
    use super::super::mapping::Message as Map;
    use crate::io::pid_convert::mapping::File;
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let path = dir.drawing("corrupt");
    let file = path.with_file_name("corrupt.dxf.mapping.json");
    fs::write(&file, b"corrupt").unwrap();
    let mut app = launched_default();
    review_first(&mut app, &path);
    for m in [
        Map::FromReview,
        Map::Reason("仅此图".into()),
        Map::Ignore,
        Map::Save,
        Map::Reload,
    ] {
        issue_278_action(&mut app, m);
        assert!(app.pid_shell.mapping.error(&app, &path).is_some());
        assert_eq!(fs::read(&file).unwrap(), b"corrupt");
        assert!(app.pid_shell.mapping.snapshot(&path).is_none());
    }
    fs::write(&file, serde_json::to_vec(&File::default()).unwrap()).unwrap();
    issue_278_action(&mut app, Map::Reload);
    assert!(!says(&app, "映射文件损坏"));
    issue_278_action(&mut app, Map::Reason("明确恢复".into()));
    issue_278_action(&mut app, Map::Ignore);
    assert!(says(&app, "确认应用"));
}

#[test]
fn issue_278_history_incomplete_embedded_evidence_is_locatable_and_never_applied() {
    use super::super::mapping::Message as Map;
    use crate::pid::persist::PidAuthor;
    let _one = crate::headless_ui_lock();
    for damaged in [
        serde_json::json!({"_legend_mapping":{"unknown":"old"}}),
        serde_json::json!({"_legend_source":{"members":[1,2]}}),
    ] {
        let dir = Scratch::new();
        let path = dir.drawing("incomplete");
        let original = fs::read(&path).unwrap();
        let mut app = launched_default();
        let i = review_first(&mut app, &path);
        let row = app
            .pid_shell
            .batch_convert
            .mapping_sources
            .iter()
            .find(|s| s.is_review_valve())
            .unwrap()
            .clone();
        let h = document::Handle::new(row.handle);
        let mut owner = PidAuthor::load(&app.tabs[i].scene.document, h).unwrap();
        let mut props: serde_json::Value = serde_json::from_str(&owner.props).unwrap();
        props
            .as_object_mut()
            .unwrap()
            .extend(damaged.as_object().unwrap().clone());
        owner.props = props.to_string();
        owner.store(&mut app.tabs[i].scene.document, h);
        let out = dir.0.join("blocked");
        open_xml(&mut app, ExportScope::SingleTab(i), &out);
        assert!(app
            .pid_shell
            .mapping
            .error(&app, &path)
            .is_some_and(|e| e.contains("凭据")));
        assert!(!export_modal::compute_preflight(&app).can_export);
        let _ = export_modal::update(&mut app, Export::Close);
        for m in [Map::FromReview, Map::Filter("已失效".into()), Map::Reload] {
            issue_278_action(&mut app, m);
            assert!(says(&app, "旧决定缺少凭据"));
        }
        assert_eq!(PidAuthor::load(&app.tabs[i].scene.document, h), Some(owner));
        assert!(!out.exists());
        assert_eq!(original, fs::read(&path).unwrap());
    }
}

#[path = "batch_export_tests/workshop.rs"]
mod workshop;
