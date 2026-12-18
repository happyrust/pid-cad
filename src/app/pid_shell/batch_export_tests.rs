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
fn s05b_selection_and_receipt_match_mixed_failed_and_empty_queues() {
    let _one = crate::headless_ui_lock();
    let dir = Scratch::new();
    let mut app = launched_default();
    let out = dir.0.join("out");
    open_xml(&mut app, ExportScope::Batch, &out);
    for n in 0..=1 {
        if n == 1 {
            recognize(&mut app, &[dir.0.join("missing.dxf")]);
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
    open_xml(&mut app, ExportScope::Batch, &batch);
    let pf = export_modal::compute_preflight(&app);
    assert!(!pf.can_export && pf.exclusions[0].contains("未保存"));
    export(&mut app, Export::StartExport);
    assert!(!batch.exists());
    app.save_tab_synchronously_protected_as(
        i,
        path.clone(),
        document::DxfVersion::AC1032,
        true,
        false,
    )
    .unwrap();
    assert!(!app.tabs[i].dirty);
    app.tabs[i].scene.document = crate::io::load_file(&path).unwrap();
    export(&mut app, Export::StartExport);
    assert!(app
        .pid_shell
        .export_modal
        .error
        .as_deref()
        .is_some_and(|err| err.contains("换版")));
    assert!(!batch.exists());
    recognize(&mut app, std::slice::from_ref(&path));
    open_xml(&mut app, ExportScope::Batch, &batch);
    export(&mut app, Export::StartExport);
    assert!(
        app.pid_shell.export_modal.error.is_none(),
        "{:?}",
        app.pid_shell.export_modal.error
    );
    let result = app.pid_shell.export_modal.result.as_ref().unwrap();
    assert_eq!(
        result.inputs[0].1,
        crate::io::recovery::sha256_file(&path).unwrap()
    );
}
