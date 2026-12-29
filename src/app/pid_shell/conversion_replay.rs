//! Exercise real iced controls and the background export, without a window server.
use super::*;
use batch_convert::Message as Batch;
use export_modal::Message as Export;
use iced_test::core::{renderer::Headless as _, shell, window};
use iced_test::runtime::user_interface;
use std::path::Path;
use std::time::Duration;

fn click(app: &mut OpenCADStudio, label: &str) -> iced::Task<AppMessage> {
    let mut ui = iced_test::Simulator::with_size(Default::default(), WINDOW, app.view_main());
    ui.click(label)
        .unwrap_or_else(|e| panic!("cannot click {label}: {e:?}"));
    let messages: Vec<_> = ui.into_messages().collect();
    assert!(!messages.is_empty(), "{label} did not send a message");
    iced::Task::batch(messages.into_iter().map(|m| app.update(m)))
}

fn send(app: &mut OpenCADStudio, msg: Message) {
    let task = app.update(AppMessage::PidShell(msg));
    app.drive_headless_task(task).unwrap();
}

fn capture(app: &OpenCADStudio, dir: &Path, file: &str) {
    let mut renderer = iced::futures::executor::block_on(Renderer::new(
        renderer::Settings::default(),
        Some("tiny-skia"),
    ))
    .unwrap();
    let mut ui = UserInterface::build(app.view_main(), WINDOW, Cache::default(), &mut renderer);
    ui.draw(
        &mut renderer,
        &app.active_theme,
        &renderer::Style::default(),
        mouse::Cursor::Unavailable,
    );
    let size = iced::Size::new(WINDOW.width as u32, WINDOW.height as u32);
    let pixels = renderer.screenshot(size, 1.0, iced::Color::BLACK);
    image::RgbaImage::from_raw(size.width, size.height, pixels)
        .unwrap()
        .save(dir.join(file))
        .unwrap();
}

#[test]
fn pid_tooltip_schedules_400_ms_then_draws_and_dismisses_in_both_themes() {
    let _one = crate::headless_ui_lock();
    for (theme, palette) in [
        (PidTheme::Light, iced::Theme::Light),
        (PidTheme::Dark, iced::Theme::Dark),
    ] {
        let mut renderer = iced::futures::executor::block_on(Renderer::new(
            renderer::Settings::default(),
            Some("tiny-skia"),
        ))
        .unwrap();
        let el = style::pid_tooltip(
            theme,
            iced::widget::Space::new().width(80).height(32),
            "导出进行中，请等待写出完成后再关闭",
            iced::widget::tooltip::Position::Bottom,
        );
        let mut ui =
            UserInterface::build(el, Size::new(360., 110.), Cache::default(), &mut renderer);
        let point = iced::Point::new(30., 10.);
        let cursor = mouse::Cursor::Available(point);
        let start = iced::time::Instant::now();
        let (state, _) = ui.update(
            &window::Headless,
            &shell::Waker::noop(),
            &[iced::Event::Mouse(mouse::Event::CursorMoved {
                position: point,
            })],
            cursor,
            &mut renderer,
            &mut Vec::new(),
        );
        let user_interface::State::Updated {
            redraw_request: window::RedrawRequest::At(deadline),
            ..
        } = state
        else {
            panic!("tooltip must schedule a timed redraw")
        };
        let delay = Duration::from_millis(400);
        assert!(deadline >= start + delay && deadline <= iced::time::Instant::now() + delay);
        let mut draw = |cursor| {
            for _ in 0..2 {
                let _ = ui.update(
                    &window::Headless,
                    &shell::Waker::noop(),
                    &[iced::Event::Window(window::Event::RedrawRequested(
                        iced::time::Instant::now(),
                    ))],
                    cursor,
                    &mut renderer,
                    &mut Vec::new(),
                );
            }
            ui.draw(&mut renderer, &palette, &renderer::Style::default(), cursor);
            renderer.screenshot(Size::new(360, 110), 1.0, iced::Color::BLACK)
        };
        let before = draw(cursor);
        std::thread::sleep(
            deadline.saturating_duration_since(iced::time::Instant::now())
                + Duration::from_millis(5),
        );
        let open = draw(cursor);
        let dismissed = draw(mouse::Cursor::Unavailable);
        assert!(before != open, "no bubble after 400 ms");
        assert!(before == dismissed, "bubble remained after leaving");
    }
}

/// Run via scripts/sppid/verify_entry_parity.py with a disposable copy of the drawing.
#[test]
#[ignore = "requires a locally approved drawing, seed and a new evidence directory"]
fn s05_replay_real_dxf() {
    let _one = crate::headless_ui_lock();
    let path = |key| PathBuf::from(std::env::var_os(key).expect("missing replay input"));
    let drawing = path("OCS_REPLAY_DXF");
    let seed = path("OCS_REPLAY_SEED");
    let dir = path("OCS_REPLAY_DIR");
    std::fs::create_dir(&dir).unwrap();
    let out = dir.join("out");
    let mut app = launched_default();
    if std::env::var_os("OCS_REPLAY_DARK").is_some() {
        send(&mut app, Message::ToggleTheme);
    }
    send(
        &mut app,
        Message::BatchConvert(Batch::PickedFiles(vec![drawing.clone()])),
    );
    send(
        &mut app,
        Message::BatchConvert(Batch::PickedSeedPid(Some(seed.clone()))),
    );
    send(
        &mut app,
        Message::BatchConvert(Batch::TogglePreviewOnly(true)),
    );
    let task = click(&mut app, "开始识别与转换 (1)");
    assert!(app.pid_shell.batch_convert.running);
    app.drive_headless_task(task).unwrap();
    let rows = &app.pid_shell.batch_convert.results;
    assert_eq!(rows.len(), 1);
    assert!(rows[0].is_exportable(), "{:?}", rows[0]);
    capture(&app, &dir, "S02.png");
    let task = click(&mut app, "去核对");
    app.drive_headless_task(task).unwrap();
    if app.missing_fonts.is_some() {
        let task = app.update(AppMessage::MissingFontsDismiss);
        app.drive_headless_task(task).unwrap();
    }
    assert_eq!(app.pid_shell.current(), Some(PidScreen::Review));
    let ti = app.active_tab;
    assert_eq!(app.tabs[ti].current_path.as_ref(), Some(&drawing));
    let queue = review::collect_queue(&app.tabs[ti].scene.document);
    let item = queue.first().expect("empty review queue");
    send(
        &mut app,
        Message::Review(review::Message::SelectQueueItem(item.handle)),
    );
    assert_eq!(
        app.pid_shell.review.selected_queue_handle,
        Some(item.handle)
    );
    assert!(!app.tabs[ti].scene.selected_handles_in_order().is_empty());
    capture(&app, &dir, "S03.png");
    assert!(says(&app, "P&ID 属性") && says(&app, "识别来源与依据（只读）"));
    let task = click(&mut app, "导出 .pid + XML");
    app.drive_headless_task(task).unwrap();
    assert!(app.pid_shell.export_modal.open);
    for msg in [
        Export::PickedOutDir(Some(out.clone())),
        Export::PickedSeedFile(Some(seed)),
        Export::ToggleWriteXml(true),
        Export::ToggleWritePid(true),
        Export::ToggleWritePdf(true),
        Export::ToggleVerifyAb(true),
    ] {
        send(&mut app, Message::ExportModal(msg));
    }
    let pf = export_modal::compute_preflight(&app);
    assert!(pf.can_export, "{pf:?}");
    capture(&app, &dir, "S05.png");
    assert!(says(&app, "SPPID 未验证"));
    let task = click(&mut app, "开始导出");
    assert!(app.pid_shell.export_modal.running);
    render_once(&app);
    app.drive_headless_task(task).unwrap();
    let modal = &app.pid_shell.export_modal;
    if std::env::var_os("OCS_REPLAY_EXPECT_REJECTION").is_some() {
        assert!(modal.open && !modal.running && modal.result.is_none());
        let error = modal.error.as_deref().expect("expected a refused export");
        assert!(says(&app, "导出失败"));
        std::fs::write(dir.join("rejection.txt"), error).unwrap();
        capture(&app, &dir, "S05-refused.png");
        return;
    }
    assert!(
        modal.open && !modal.running && modal.error.is_none(),
        "{:?}",
        modal.error
    );
    let summary = modal.result.as_ref().unwrap();
    assert_eq!(
        (summary.files_written, summary.pid_files, summary.pdf_files),
        (5, 1, 1)
    );
    assert!(summary.strict_vendor_ok && summary.a_b_verified);
    assert_eq!(summary.inputs.len(), 1);
    let files = summary.artifacts.clone();
    capture(&app, &dir, "S05-result.png");
    // Repeating into an occupied directory must fail in place without changing any file.
    let task = click(&mut app, "开始导出");
    app.drive_headless_task(task).unwrap();
    let modal = &app.pid_shell.export_modal;
    assert!(modal.open && !modal.running && modal.result.is_none());
    assert!(modal.error.as_deref().is_some_and(|e| e.contains("已存在")));
    assert!(says(&app, "导出失败"));
    for (file, hash) in files {
        assert_eq!(
            crate::io::recovery::sha256_file(&file)
                .unwrap()
                .to_lowercase(),
            hash.to_lowercase()
        );
    }
}

/// Exercise the actual queue and export task with a private drawing root.
#[test]
#[ignore = "requires local drawings, seed, symbols and a new evidence directory"]
fn s01_replay_frame_batch() {
    let _one = crate::headless_ui_lock();
    let path = |key| PathBuf::from(std::env::var_os(key).expect("missing replay input"));
    let dir = path("OCS_REPLAY_DIR");
    std::fs::create_dir(&dir).unwrap();
    let first = path("OCS_FRAME_SOURCE");
    let seed = path("OCS_REPLAY_SEED");
    let mut app = launched_default();
    if std::env::var_os("OCS_REPLAY_DARK").is_some() {
        send(&mut app, Message::ToggleTheme);
    }
    let mut paths = std::fs::read_dir(&first)
        .unwrap()
        .map(|item| item.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dwg")))
        .collect::<Vec<_>>();
    paths.sort();
    assert!(!paths.is_empty());
    for msg in [
        Batch::PickedFiles(paths),
        Batch::PickedSeedPid(Some(seed.clone())),
        Batch::PickedOutputDir(Some(dir.clone())),
        Batch::FilterProcess(true),
    ] {
        send(&mut app, Message::BatchConvert(msg));
    }
    let task = click(&mut app, "自动分幅预览");
    app.drive_headless_task(task).unwrap();
    let bc = &app.pid_shell.batch_convert;
    let prepared = bc
        .prepared
        .as_ref()
        .expect("split preview did not complete");
    prepared.verify_sources().unwrap();
    let count = prepared.paths.len();
    assert!(count > 0);
    assert_eq!(bc.inputs, prepared.paths);
    capture(&app, &dir, "frames.png");
    let task = click(&mut app, &format!("开始识别与转换 ({count})"));
    app.drive_headless_task(task).unwrap();
    assert_eq!(app.pid_shell.batch_convert.results.len(), count);
    let statuses: Vec<_> = app
        .pid_shell
        .batch_convert
        .results
        .iter()
        .map(|row| {
            serde_json::json!({"name":row.file_name, "duplicates":row.duplicate_count,
            "strict":row.strict_ok,"error":row.error,"number":row.drawing_number})
        })
        .collect();
    std::fs::write(
        dir.join("recognized.json"),
        serde_json::to_vec_pretty(&statuses).unwrap(),
    )
    .unwrap();
    capture(&app, &dir, "recognized.png");
    send(&mut app, Message::BatchConvert(Batch::OpenBatchExport));
    for msg in [
        Export::PickedOutDir(Some(dir.join("out"))),
        Export::PickedSeedFile(Some(seed)),
        Export::ToggleWriteXml(true),
        Export::ToggleWritePid(true),
        Export::ToggleWritePdf(true),
        Export::ToggleVerifyAb(true),
    ] {
        send(&mut app, Message::ExportModal(msg));
    }
    let pf = export_modal::compute_preflight(&app);
    std::fs::write(
        dir.join("exclusions.json"),
        serde_json::to_vec_pretty(&pf.exclusions).unwrap(),
    )
    .unwrap();
    capture(&app, &dir, "preflight.png");
    let review = std::env::var_os("OCS_REPLAY_REVIEW_COPIES").is_some();
    if pf.can_export {
        send(&mut app, Message::ExportModal(Export::StartExport));
    } else if pf.can_export_valid_only && !review {
        send(&mut app, Message::ExportModal(Export::StartExportValidOnly));
    } else if pf.can_export_valid_only {
        assert!(pf.exclusions.iter().all(|why| why.contains("重号")));
        assert!(!pf.can_export);
        let task = click(&mut app, "生成核对副本");
        app.drive_headless_task(task).unwrap();
    } else {
        panic!("no eligible sheets {pf:?}");
    }
    let modal = &app.pid_shell.export_modal;
    assert!(!modal.running);
    let sum = modal
        .result
        .as_ref()
        .unwrap_or_else(|| panic!("export error {:?}", modal.error));
    let evidence = serde_json::json!({"selected":count,"eligible":pf.valid_batch_count,
        "review_only":sum.review_only,"excluded":pf.exclusions,"items":sum.items_written,
        "files":sum.files_written,"pdf":sum.pdf_files,"pid":sum.pid_files,
        "artifacts":sum.artifacts,"failure":sum.failure,"strict":sum.strict_vendor_ok,
        "readback":sum.a_b_verified,"skipped":sum.skipped_items,
        "relations":sum.relations_written,"strict_checks":sum.strict_checks,
        "plot_checks":sum.plot_checks,"checks":sum.checks,"inputs":sum.inputs,"notes":sum.notes});
    std::fs::write(
        dir.join("actual.json"),
        serde_json::to_vec_pretty(&evidence).unwrap(),
    )
    .unwrap();
    capture(&app, &dir, "receipt.png");
    assert!(sum.strict_vendor_ok && sum.a_b_verified);
    assert!(sum.failure.is_none(), "{:?}", sum.failure);
    if review && !pf.exclusions.is_empty() {
        assert!(sum.review_only);
        assert!(sum
            .artifacts
            .iter()
            .all(|(p, _)| p.starts_with(dir.join("out/待核对副本-禁止交付"))));
        assert!(dir.join("out/待核对副本-禁止交付/仅供核对.txt").is_file());
        assert!(!pf.can_export);
        assert_eq!(sum.files_written, 5 * count);
        assert_eq!(sum.pid_files, count);
        assert_eq!(sum.pdf_files, count);
        return;
    }
    assert!(!sum.review_only);
    // A valid-only export must cover every eligible drawing and no blocked one.
    let eligible = pf.valid_batch_count;
    assert!(eligible > 0);
    assert_eq!(eligible + pf.exclusions.len(), count);
    assert_eq!(sum.files_written, 5 * eligible);
    assert_eq!(sum.pid_files, eligible);
    assert_eq!(sum.pdf_files, eligible);
    let files: std::collections::BTreeSet<_> = std::fs::read_dir(dir.join("out"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files.len(), eligible * 5);
    for row in &app.pid_shell.batch_convert.results {
        let stem = row.path.file_stem().unwrap().to_str().unwrap();
        let ready = row.error.is_none() && row.strict_ok && row.duplicate_count == 0;
        for suffix in [
            ".pid",
            ".pidplot.pdf",
            "_Data.xml",
            "_Meta.xml",
            "_Coverage.json",
        ] {
            assert_eq!(
                files.contains(&format!("{stem}{suffix}")),
                ready,
                "{stem}{suffix}"
            );
        }
    }
}

/// Replay a pinned queue of already split drawings through the desktop controls.
/// The caller supplies disposable inputs, a new directory, and a one-based
/// failure position (zero for an entirely successful control).
#[test]
#[ignore = "requires an approved ordered drawing set, locked resources and a fresh directory"]
fn issue283_replay_delivery_queue() {
    use crate::io::recovery::sha256_file;
    use std::fs;

    let _one = crate::headless_ui_lock();
    let var = |key| std::env::var_os(key).expect("missing queue replay setting");
    let paths: Vec<_> = std::env::split_paths(&var("OCS_REPLAY_QUEUE")).collect();
    let fail: usize = var("OCS_REPLAY_FAIL_AT").to_str().unwrap().parse().unwrap();
    let dir = PathBuf::from(var("OCS_REPLAY_DIR"));
    let seed = PathBuf::from(var("OCS_REPLAY_SEED"));
    assert!(!paths.is_empty() && fail <= paths.len());
    fs::create_dir(&dir).unwrap();
    let out = dir.join("out");
    fs::create_dir(&out).unwrap();
    let old = out.join("previous.pid");
    fs::write(&old, b"keep previous").unwrap();
    let mut app = launched_default();
    for msg in [
        Batch::PickedFiles(paths.clone()),
        Batch::PickedSeedPid(Some(seed.clone())),
        Batch::TogglePreviewOnly(true),
    ] {
        send(&mut app, Message::BatchConvert(msg));
    }
    let task = click(&mut app, &format!("开始识别与转换 ({})", paths.len()));
    app.drive_headless_task(task).unwrap();
    let bc = &app.pid_shell.batch_convert;
    assert_eq!(bc.inputs, paths);
    assert!(bc.results.iter().map(|r| &r.path).eq(&paths));
    let recognized: Vec<_> = bc
        .results
        .iter()
        .map(|r| {
            serde_json::json!({"name":r.file_name,"duplicates":r.duplicate_count,
                "strict":r.strict_ok,"error":r.error,"source":bc.source_versions.get(&r.path)})
        })
        .collect();
    let save = |name: &str, value: serde_json::Value| {
        fs::write(dir.join(name), serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    };
    save("recognized.json", serde_json::json!(recognized));
    let history_before = bc.recent_batches.len();
    send(&mut app, Message::BatchConvert(Batch::OpenBatchExport));
    for msg in [
        Export::PickedOutDir(Some(out.clone())),
        Export::PickedSeedFile(Some(seed)),
        Export::ToggleWriteXml(true),
        Export::ToggleWritePid(true),
        Export::ToggleWritePdf(true),
        Export::ToggleVerifyAb(true),
    ] {
        send(&mut app, Message::ExportModal(msg));
    }
    let pf = export_modal::compute_preflight(&app);
    assert!(pf.can_export && pf.exclusions.is_empty());
    assert_eq!(pf.valid_batch_count, paths.len());
    let snapshot = |app: &OpenCADStudio| {
        let modal = &app.pid_shell.export_modal;
        assert!(modal.open && !modal.running);
        let s = modal.result.as_ref().expect("missing batch receipt");
        serde_json::json!({
            "selected":paths.len(),"eligible":pf.valid_batch_count,"excluded":pf.exclusions,
            "review_only":s.review_only,"items":s.items_written,"relations":s.relations_written,
            "files":s.files_written,"pid":s.pid_files,"pdf":s.pdf_files,"artifacts":s.artifacts,
            "failure":s.failure,"strict":s.strict_vendor_ok,"readback":s.a_b_verified,
            "strict_checks":s.strict_checks,"plot_checks":s.plot_checks,"checks":s.checks,
            "skipped":s.skipped_items,"inputs":s.inputs,"notes":s.notes,"queue":paths,
            "error":modal.error,"history":app.pid_shell.batch_convert.recent_batches.first().map(|b| &b.files)
        })
    };
    let task = click(&mut app, "开始导出");
    app.drive_headless_task(task).unwrap();
    save("actual.json", snapshot(&app));
    let modal = &app.pid_shell.export_modal;
    let s = modal.result.as_ref().unwrap();
    let n = if fail == 0 { paths.len() } else { fail - 1 };
    assert!(!s.review_only);
    assert_eq!(s.failure, modal.error);
    assert_eq!(s.strict_vendor_ok, fail == 0);
    assert_eq!(s.a_b_verified, fail == 0);
    assert_eq!((s.strict_checks, s.plot_checks), (n, n));
    assert_eq!((s.files_written, s.pid_files, s.pdf_files), (5 * n, n, n));
    assert_eq!(s.artifacts.len(), 5 * n);
    assert!(s.inputs.iter().map(|(p, _)| p).eq(&paths[..n]));
    let attempted = if fail == 0 { n } else { fail };
    assert!(s
        .checks
        .iter()
        .map(|(p, _)| Path::new(p))
        .eq(&paths[..attempted]));
    if fail == 0 {
        assert!(s.failure.is_none());
    } else {
        assert!(s
            .failure
            .as_ref()
            .unwrap()
            .starts_with(&paths[n].display().to_string()));
    }
    let pending: Vec<_> = paths[attempted..]
        .iter()
        .map(|p| format!("未执行 {}", p.display()))
        .collect();
    assert_eq!(s.notes, pending);
    let recent = &app.pid_shell.batch_convert.recent_batches;
    if n == 0 {
        assert_eq!(recent.len(), history_before);
    } else {
        assert_eq!(recent[0].files, paths[..n]);
    }
    let artifacts = s.artifacts.clone();
    let verify_disk = || {
        assert_eq!(fs::read_dir(&out).unwrap().count(), 5 * n + 1);
        assert_eq!(fs::read(&old).unwrap(), b"keep previous");
        for (p, h) in &artifacts {
            assert_eq!(&sha256_file(p).unwrap(), h);
        }
    };
    verify_disk();
    if n > 0 {
        let task = click(&mut app, "开始导出");
        app.drive_headless_task(task).unwrap();
        save("occupied.json", snapshot(&app));
        let refused = app.pid_shell.export_modal.result.as_ref().unwrap();
        assert!(refused.failure.as_ref().unwrap().contains("已存在"));
        assert!(refused.inputs.is_empty() && refused.artifacts.is_empty());
        assert!(refused.checks.is_empty() && refused.notes.len() == paths.len());
        assert!(!refused.strict_vendor_ok && !refused.a_b_verified);
        verify_disk();
    }
}
