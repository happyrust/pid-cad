//! Stage 1 (v2) integration & unit tests aligned with `docs/pid-platform/design/pid-studio-v2.pen`.

use std::path::PathBuf;

use iced::{Renderer, Size};
use iced_test::core::{mouse, renderer};
use iced_test::runtime::user_interface::{Cache, UserInterface};

use super::assets_studio;
use super::batch_convert::{self, BatchFacet, BatchSheetRow};
use super::command_palette;
use super::export_modal::{self, ExportScope};
use super::review::{self, ReviewFacet};
use super::sppid_files::{self, SppidMode};
use super::*;
use crate::cli::GuiConfig;
use crate::pid::persist::PidAuthor;
use crate::ui::style::pid_tokens::PidTheme;

#[cfg(not(target_arch = "wasm32"))]
#[path = "batch_export_tests.rs"]
mod batch_export_tests;

#[cfg(not(target_arch = "wasm32"))]
#[path = "conversion_replay.rs"]
mod conversion_replay;

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn issue223_xml_only_never_counts_old_pid_pdf_or_claims_plot_success() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    let root = std::env::temp_dir().join(format!("ocs223-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let source = root.join("SHEET.dxf");
    std::fs::copy("tests/fixtures/plot/page-setups-metric.dxf", &source).unwrap();
    app.pid_shell.batch_convert.inputs = vec![source];
    let task = batch_convert::update(&mut app, batch_convert::Message::StartBatch);
    app.drive_headless_task(task).unwrap();
    let _ = export_modal::open_for(&mut app, ExportScope::Batch);
    let modal = &mut app.pid_shell.export_modal;
    modal.out_dir = root.to_string_lossy().into_owned();
    modal.write_pid = false;
    modal.write_xml = true;
    modal.write_pdf = false;
    modal.verify_ab = true;
    for name in ["SHEET.pid", "SHEET.pidplot.pdf"] {
        std::fs::write(root.join(name), b"old").unwrap();
    }
    let task = export_modal::update(&mut app, export_modal::Message::StartExport);
    app.drive_headless_task(task).unwrap();
    let modal = &app.pid_shell.export_modal;
    let result = modal
        .result
        .as_ref()
        .unwrap_or_else(|| panic!("{:?}", modal.error));
    assert_eq!(
        (result.files_written, result.pid_files, result.pdf_files),
        (3, 0, 0)
    );
    assert!(result.strict_vendor_ok && !result.a_b_verified);
    for name in ["SHEET.pid", "SHEET.pidplot.pdf"] {
        assert_eq!(std::fs::read(root.join(name)).unwrap(), b"old");
    }
    let task = export_modal::update(&mut app, export_modal::Message::StartExport);
    app.drive_headless_task(task).unwrap();
    let modal = &app.pid_shell.export_modal;
    let blocked = modal.result.as_ref().unwrap();
    assert!(modal.error.is_some() && blocked.failure.is_some());
    assert_eq!(blocked.files_written, 0);
    assert!(blocked.artifacts.is_empty() && blocked.checks.is_empty());
    assert_eq!(blocked.notes.len(), 1);
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn issue223_single_and_batch_deliver_only_requested_files_and_real_checks() {
    let _library = crate::io::pid_write::fixtures::SymbolFixtures::mapped();
    use crate::io::pid_convert::export::tests::{
        build_synthetic_seed_pid_bytes, build_synthetic_sheet,
    };
    use crate::io::pid_convert::CheckOutcome::{NotRun, Passed};
    use std::fs;
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    let dir = std::env::temp_dir().join(format!("ocs223-matrix-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let src = dir.join("SOURCE.dxf");
    let doc = build_synthetic_sheet();
    crate::io::save(&doc, &src).unwrap();
    let seed = dir.join("seed.pid");
    fs::write(&seed, build_synthetic_seed_pid_bytes()).unwrap();
    app.pid_shell.batch_convert.inputs = vec![src.clone()];
    let task = batch_convert::update(&mut app, batch_convert::Message::StartBatch);
    app.drive_headless_task(task).unwrap();
    let _ = app.update(AppMessage::TabNew);
    let i = app.active_tab;
    assert!(!app.tabs[i].is_start);
    app.tabs[i].scene.document = doc;
    app.tabs[i].current_path = Some(src.clone());
    app.tabs[i].dirty = false;
    for (mode, scope) in [ExportScope::SingleTab(i), ExportScope::Batch]
        .into_iter()
        .enumerate()
    {
        for (n, (xml, pid, pdf, verify, has_seed, expected)) in [
            (true, false, false, true, false, 3),
            (false, true, false, false, true, 2),
            (false, true, false, true, true, 2),
            (false, true, true, true, true, 3),
            (true, true, true, true, true, 5),
            (false, false, true, false, true, 0),
            (true, true, false, false, false, 0),
            (false, false, false, false, false, 0),
        ]
        .into_iter()
        .enumerate()
        {
            let out = dir.join(format!("{mode}-{n}"));
            fs::create_dir(&out).unwrap();
            let mut old = Vec::new();
            for (enabled, name) in [
                (xml, "SOURCE_Data.xml"),
                (xml, "SOURCE_Meta.xml"),
                (pid, "SOURCE.pid"),
                (pdf, "SOURCE.pidplot.pdf"),
            ] {
                if !enabled {
                    old.push(out.join(name));
                    fs::write(out.join(name), b"prior").unwrap();
                }
            }
            let _ = export_modal::open_for(&mut app, scope.clone());
            let m = &mut app.pid_shell.export_modal;
            m.out_dir = out.to_string_lossy().into_owned();
            m.seed_path = if has_seed {
                seed.to_string_lossy().into_owned()
            } else {
                String::new()
            };
            m.write_pid = pid;
            m.write_xml = xml;
            m.write_pdf = pdf;
            m.verify_ab = verify;
            let task = export_modal::update(&mut app, export_modal::Message::StartExport);
            app.drive_headless_task(task).unwrap();
            let m = &app.pid_shell.export_modal;
            assert!(!m.running);
            assert_eq!(
                fs::read_dir(&out).unwrap().count(),
                expected + old.len(),
                "{mode}-{n} {m:?}"
            );
            for path in old {
                assert_eq!(fs::read(path).unwrap(), b"prior");
            }
            if expected == 0 {
                assert!(m.error.is_some() && m.result.is_none());
                continue;
            }
            let result = m
                .result
                .as_ref()
                .unwrap_or_else(|| panic!("{mode}-{n} {m:?}"));
            assert!(m.error.is_none());
            assert_eq!(result.files_written, expected);
            assert_eq!(result.checks.len(), 1);
            let checks = &result.checks[0].1;
            assert_eq!(checks.strict_vendor, Passed);
            assert_eq!(
                checks.plot,
                if pid && (verify || pdf) {
                    Passed
                } else {
                    NotRun
                }
            );
            assert_eq!(result.artifacts.len(), expected);
            for (path, digest) in &result.artifacts {
                assert_eq!(
                    crate::io::recovery::sha256_file(path)
                        .unwrap()
                        .to_lowercase(),
                    *digest
                );
                assert!(path.starts_with(&out));
                assert!(xml || path.extension().unwrap() != "xml");
            }
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn issue220_queue_and_recognition_reject_collisions_and_report_write_errors() {
    use batch_convert::Message as Batch;
    use std::fs;
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    let root = std::env::temp_dir().join(format!("ocs220-queue-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let out = root.join("out");
    let first = root.join("SHEET.dxf");
    fs::copy("tests/fixtures/plot/page-setups-metric.dxf", &first).unwrap();
    let other = root.join("nested");
    fs::create_dir(&other).unwrap();
    for name in ["SHEET.dxf", "SHEET.dwg", "sheet.dxf"] {
        let second = other.join(name);
        fs::copy(&first, &second).unwrap();
        let _ = batch_convert::update(&mut app, Batch::ClearInputs);
        let _ = batch_convert::update(
            &mut app,
            Batch::PickedFiles(vec![first.clone(), second.clone()]),
        );
        let bc = &mut app.pid_shell.batch_convert;
        assert!(bc
            .status_error
            .as_deref()
            .is_some_and(|s| s.contains("同名")));
        bc.preview_only = false;
        bc.output_dir = out.to_string_lossy().into_owned();
        let task = batch_convert::update(&mut app, Batch::StartBatch);
        app.drive_headless_task(task).unwrap();
        assert!(!out.exists());
        assert_eq!(fs::read(&first).unwrap(), fs::read(&second).unwrap());
        fs::remove_file(second).unwrap();
    }
    let _ = batch_convert::update(&mut app, Batch::RemoveInput(1));
    assert!(app.pid_shell.batch_convert.status_error.is_none());
    // A competing writer claims Meta after the initial preflight.
    let task = batch_convert::update(&mut app, Batch::StartBatch);
    fs::create_dir(&out).unwrap();
    fs::write(out.join("SHEET_Meta.xml"), b"unrelated").unwrap();
    app.drive_headless_task(task).unwrap();
    let results = &app.pid_shell.batch_convert.results;
    assert_eq!(results.len(), 1);
    assert!(results[0].error.is_some() && !results[0].strict_ok);
    assert_eq!(fs::read_dir(&out).unwrap().count(), 1);
    assert_eq!(fs::read(out.join("SHEET_Meta.xml")).unwrap(), b"unrelated");
    fs::remove_dir_all(root).unwrap();
}

const WINDOW: Size = Size::new(1600.0, 1000.0);

fn launched_default() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.default_assoc_prompted = true;
    app.donation_prompt_version = env!("OCS_APP_VERSION").to_owned();
    let first = app.open_first_screen(&GuiConfig::default());
    app.drive_headless_task(first)
        .expect("default screen opens headlessly");
    let _ = app.update(AppMessage::WindowResized(WINDOW.width, WINDOW.height));
    app
}

fn render_once(app: &OpenCADStudio) {
    let mut headless = iced_test::futures::futures::executor::block_on(
        <Renderer as renderer::Headless>::new(
            renderer::Settings::default(),
            std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
        ),
    )
    .expect("headless renderer");
    let mut ui = UserInterface::build(app.view_main(), WINDOW, Cache::default(), &mut headless);
    ui.draw(
        &mut headless,
        &app.active_theme,
        &renderer::Style {
            text_color: iced::Color::BLACK,
        },
        mouse::Cursor::Unavailable,
    );
}

fn collect_all_texts(app: &OpenCADStudio) -> Vec<String> {
    use iced_test::core::widget::{self, Id, Operation};
    use iced_test::core::Rectangle;

    struct TextCollector(Vec<String>);
    impl Operation<()> for TextCollector {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
            operate(self);
        }

        fn text(&mut self, _id: Option<&Id>, _bounds: Rectangle, text: &str) {
            self.0.push(text.to_owned());
        }
    }

    let mut headless = iced_test::futures::futures::executor::block_on(
        <Renderer as renderer::Headless>::new(
            renderer::Settings::default(),
            std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
        ),
    )
    .expect("headless renderer");
    let mut ui = UserInterface::build(app.view_main(), WINDOW, Cache::default(), &mut headless);
    let mut collector = TextCollector(Vec::new());
    ui.operate(&headless, &mut widget::operation::black_box(&mut collector));
    collector.0
}

fn says(app: &OpenCADStudio, needle: &str) -> bool {
    collect_all_texts(app).iter().any(|s| s.contains(needle))
}

#[test]
fn s00_default_landing_workspace_switch_and_theme_sync() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    assert_eq!(app.pid_shell.current(), Some(PidScreen::BatchConvert));
    assert_eq!(
        app.pid_shell.current().map(|s| s.workspace()),
        Some(PidWorkspace::Convert)
    );
    assert_eq!(app.pid_shell.theme, PidTheme::Light);
    assert_eq!(app.active_theme, iced::Theme::Light);
    render_once(&app);

    let _ = app.update(AppMessage::PidShell(Message::SwitchWorkspace(
        PidWorkspace::Edit,
    )));
    assert_eq!(app.pid_shell.current(), Some(PidScreen::Editor));
    render_once(&app);

    let _ = app.update(AppMessage::PidShell(Message::ToggleTheme));
    assert_eq!(app.pid_shell.theme, PidTheme::Dark);
    assert_eq!(app.active_theme, iced::Theme::Dark);
    render_once(&app);

    let _ = app.update(AppMessage::PidShell(Message::SwitchWorkspace(
        PidWorkspace::Convert,
    )));
    assert_eq!(app.pid_shell.current(), Some(PidScreen::BatchConvert));
}

#[test]
fn s01_s02_batch_facets_and_s02b_external_props_preview_modal() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    app.pid_shell.batch_convert.results = vec![
        BatchSheetRow {
            path: PathBuf::from("D:/demo/A-101.dxf"),
            file_name: "A-101.dxf".to_owned(),
            format_tag: "DXF".to_owned(),
            drawing_number: "DWG-101".to_owned(),
            drawing_title: "脱硫塔工艺图".to_owned(),
            symbol_count: 12,
            high_count: 10,
            medium_count: 2,
            low_count: 0,
            fallback_count: 0,
            pipe_runs: 6,
            nozzle_count: 2,
            duplicate_count: 0,
            recognized_tags: vec!["V-101".to_owned(), "P-101A".to_owned()],
            recognized_lines: vec!["100-PL-1001".to_owned()],
            strict_ok: true,
            error: None,
        },
        BatchSheetRow {
            path: PathBuf::from("D:/demo/B-202.pid"),
            file_name: "B-202.pid".to_owned(),
            format_tag: "裸 .pid".to_owned(),
            drawing_number: "DWG-202".to_owned(),
            drawing_title: "泵区流程图".to_owned(),
            symbol_count: 8,
            high_count: 5,
            medium_count: 0,
            low_count: 1,
            fallback_count: 2,
            pipe_runs: 4,
            nozzle_count: 0,
            duplicate_count: 1,
            recognized_tags: vec!["P-201".to_owned()],
            recognized_lines: vec!["50-PL-2001".to_owned()],
            strict_ok: false,
            error: None,
        },
    ];
    app.pid_shell.batch_convert.batch_label = "测试批次".to_owned();
    render_once(&app);

    let _ = app.update(AppMessage::PidShell(Message::BatchConvert(
        batch_convert::Message::SetFacet(BatchFacet::HasDuplicate),
    )));
    assert_eq!(
        app.pid_shell.batch_convert.facet,
        BatchFacet::HasDuplicate
    );
    render_once(&app);

    // S02b: write a tiny JSON external property file and run dry-run preview.
    let dir = std::env::temp_dir().join(format!("ocs-s02b-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let props_file = dir.join("props.json");
    std::fs::write(
        &props_file,
        r#"[{"tag":"V-101","DesignPressure":"1.6MPa","DesignTemperature":"80C"}]"#,
    )
    .unwrap();
    let _ = app.update(AppMessage::PidShell(Message::BatchConvert(
        batch_convert::Message::PickedExternalPropsAndPreview(props_file),
    )));
    assert!(app.pid_shell.batch_convert.props_preview.open);
    assert!(app.pid_shell.batch_convert.props_preview.error.is_none());
    assert_eq!(app.pid_shell.batch_convert.props_preview.matched_entities, 1);
    render_once(&app);

    let _ = app.update(AppMessage::PidShell(Message::BatchConvert(
        batch_convert::Message::ClosePropsPreview,
    )));
    assert!(!app.pid_shell.batch_convert.props_preview.open);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn s03_s04_review_queue_manual_override_and_title_block_xrecord() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    let _ = app.dispatch_command("NEW");
    let _ = app.show_pid_screen(PidScreen::Editor);

    // Place two vessels via PIDINSERT so we have real PidAuthor records.
    for x in [80.0_f64, 240.0_f64] {
        let _ = app.dispatch_command("PIDINSERT vessel");
        let t = app.feed_command(crate::command::StepInput::Point(glam::DVec3::new(
            x, 150.0, 0.0,
        )));
        app.drive_headless_task(t).unwrap();
        let t = app.feed_command(crate::command::StepInput::Enter);
        app.drive_headless_task(t).unwrap();
    }

    let _ = app.show_pid_screen(PidScreen::Review);
    assert_eq!(app.pid_shell.current(), Some(PidScreen::Review));

    // Collect handles cleanly.
    let doc = &app.tabs[app.active_tab].scene.document;
    let handles: Vec<document::Handle> = doc
        .entities()
        .filter_map(|e| PidAuthor::load(doc, e.common().handle).map(|_| e.common().handle))
        .collect();
    assert_eq!(handles.len(), 2);

    // S04: with nothing selected, TitleBlockInput + Submit persists PID_TITLEBLOCK XRecord.
    let _ = app.automation_op(r#"{"op":"select","clear":true}"#);
    render_once(&app);
    let _ = app.update(AppMessage::PidShell(Message::Review(
        review::Message::TitleBlockInput {
            field: "drawing_number".to_owned(),
            text: "PID-A001".to_owned(),
        },
    )));
    let _ = app.update(AppMessage::PidShell(Message::Review(
        review::Message::TitleBlockSubmit,
    )));
    let ov = review::read_title_block_override(&app.tabs[app.active_tab].scene.document);
    assert_eq!(ov.drawing_number, "PID-A001");

    // S03: select first object -> edit property -> saved as manual override.
    let h0 = handles[0];
    let _ = app.update(AppMessage::PidShell(Message::Review(
        review::Message::SelectQueueItem(h0),
    )));
    let _ = app.update(AppMessage::PidShell(Message::Review(
        review::Message::FieldInput {
            handle: h0,
            field: "pid_tag".to_owned(),
            text: "V-9999".to_owned(),
        },
    )));
    let _ = app.update(AppMessage::PidShell(Message::Review(
        review::Message::FieldSubmit,
    )));
    let a0 = PidAuthor::load(&app.tabs[app.active_tab].scene.document, h0).unwrap();
    assert_eq!(a0.tag, "V-9999");
    assert_eq!(a0.tag_source, "manual");
    render_once(&app);

    // Accept and Reject queue actions + Facet filter.
    let _ = app.update(AppMessage::PidShell(Message::Review(
        review::Message::AcceptSelected,
    )));
    let _ = app.update(AppMessage::PidShell(Message::Review(
        review::Message::SetFacet(ReviewFacet::Duplicates),
    )));
    let _ = app.update(AppMessage::PidShell(Message::Review(
        review::Message::SetFacet(ReviewFacet::All),
    )));
    render_once(&app);
}

#[test]
fn s05_export_modal_blocks_duplicate_tags_and_locates_review() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    let _ = app.dispatch_command("NEW");
    let _ = app.show_pid_screen(PidScreen::Editor);

    for _ in 0..2 {
        let _ = app.dispatch_command("PIDINSERT vessel");
        let t = app.feed_command(crate::command::StepInput::Point(glam::DVec3::new(
            100.0, 120.0, 0.0,
        )));
        app.drive_headless_task(t).unwrap();
        let t = app.feed_command(crate::command::StepInput::Enter);
        app.drive_headless_task(t).unwrap();
    }

    // Force duplicate tag on both entities.
    let ti = app.active_tab;
    let handles: Vec<document::Handle> = app.tabs[ti]
        .scene
        .document
        .entities()
        .filter_map(|e| {
            PidAuthor::load(&app.tabs[ti].scene.document, e.common().handle)
                .map(|_| e.common().handle)
        })
        .collect();
    assert_eq!(handles.len(), 2);
    for h in &handles {
        let mut a = PidAuthor::load(&app.tabs[ti].scene.document, *h).unwrap();
        a.tag = "V-DUP-1".to_owned();
        a.tag_status = "duplicated".to_owned();
        a.store(&mut app.tabs[ti].scene.document, *h);
    }

    let _ = app.update(AppMessage::PidShell(Message::OpenExport(
        ExportScope::SingleTab(ti),
    )));
    assert!(app.pid_shell.export_modal.open);
    let pf = export_modal::compute_preflight(&app);
    assert!(!pf.duplicate_tags.is_empty(), "{pf:?}");
    assert!(!pf.can_export, "duplicate tag must block export");
    render_once(&app);

    let _ = app.update(AppMessage::PidShell(Message::ExportModal(
        export_modal::Message::LocateDuplicate,
    )));
    assert!(!app.pid_shell.export_modal.open);
    assert_eq!(app.pid_shell.current(), Some(PidScreen::Review));
}

#[test]
fn s06_s07_sppid_files_mode_transitions_and_s09_command_palette() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    assert!(app.show_pid_screen(PidScreen::SppidFiles));
    assert_eq!(app.pid_shell.sppid_files.mode, SppidMode::Empty);
    render_once(&app);

    app.pid_shell.sppid_files.mode = SppidMode::SingleOrPair;
    render_once(&app);

    let _ = app.update(AppMessage::PidShell(Message::SppidFiles(
        sppid_files::Message::BackToEmpty,
    )));
    assert_eq!(app.pid_shell.sppid_files.mode, SppidMode::Empty);

    // S09: Command palette opens, switches to > command mode, and runs PIDSCREEN editor.
    let _ = app.update(AppMessage::PidShell(Message::CommandPalette(
        command_palette::Message::Open,
    )));
    assert!(app.pid_shell.command_palette.open);
    let _ = app.update(AppMessage::PidShell(Message::CommandPalette(
        command_palette::Message::QueryChanged("> editor".to_owned()),
    )));
    render_once(&app);
    let _ = app.update(AppMessage::PidShell(Message::CommandPalette(
        command_palette::Message::RunCommand("PIDSCREEN editor".to_owned()),
    )));
    assert!(!app.pid_shell.command_palette.open);
    assert_eq!(app.pid_shell.current(), Some(PidScreen::Editor));
}

#[test]
fn a01_assets_studio_review_collapse_and_nav_rail_toggle() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();

    // Review inspector defaults evidence_expanded to false (progressive disclosure).
    assert!(!app.pid_shell.review.evidence_expanded);
    assert_eq!(review::QUEUE_WIDTH, 240.0);
    assert_eq!(review::INSPECTOR_WIDTH, 292.0);

    // Editor and Review stay expanded (labelled navigation) by default, collapse manually on ToggleNavRail,
    // and preserve manual state across screen switches until toggled back.
    assert!(app.show_pid_screen(PidScreen::Editor));
    assert!(!app.pid_shell.use_rail(PidScreen::Editor));
    assert!(app.show_pid_screen(PidScreen::Review));
    assert!(!app.pid_shell.use_rail(PidScreen::Review));
    let _ = app.update(AppMessage::PidShell(Message::ToggleNavRail));
    assert!(app.pid_shell.use_rail(PidScreen::Review));

    // Switch to third workspace Assets Studio (A01), verify collapsed state persists, then expand back.
    assert!(app.show_pid_screen(PidScreen::AssetSymbols));
    assert_eq!(app.pid_shell.current(), Some(PidScreen::AssetSymbols));
    assert!(app.pid_shell.use_rail(PidScreen::AssetSymbols));
    let _ = app.update(AppMessage::PidShell(Message::ToggleNavRail));
    assert!(!app.pid_shell.use_rail(PidScreen::AssetSymbols));
    render_once(&app);

    let first_cat = app
        .pid_symbols
        .categories()
        .first()
        .map(|c| c.id.clone());
    let _ = app.update(AppMessage::PidShell(Message::AssetsStudio(
        assets_studio::Message::SelectCategory(first_cat),
    )));
    let _ = app.update(AppMessage::PidShell(Message::AssetsStudio(
        assets_studio::Message::QueryChanged("pump".to_owned()),
    )));
    render_once(&app);

    assert!(app.show_pid_screen(PidScreen::BatchConvert));
    assert_eq!(app.pid_shell.current(), Some(PidScreen::BatchConvert));
    assert_eq!(
        chrome::workspace_scope_label(&app, PidScreen::BatchConvert),
        "未加载批次"
    );
    assert!(!app.pid_shell.batch_convert.show_optional);
    let _ = app.update(AppMessage::PidShell(Message::BatchConvert(
        batch_convert::Message::ToggleOptional,
    )));
    assert!(app.pid_shell.batch_convert.show_optional);
    render_once(&app);
}

#[test]
fn e01_v22_editor_drawer_inspector_tabs_and_overlays() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    assert!(app.command_line_hidden);
    assert!(app.show_pid_screen(PidScreen::Editor));
    assert_eq!(app.win_size, (950.0, 862.0));

    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::SetDockTab(editor::DockTab::Layers),
    )));
    render_once(&app);
    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::SetDockTab(editor::DockTab::Outline),
    )));
    render_once(&app);
    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::SetDockTab(editor::DockTab::Symbols),
    )));

    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::SetInspectorTab(editor::InspectorTab::Recent),
    )));
    render_once(&app);

    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::ToggleOverlay(editor::CanvasOverlay::Flow),
    )));
    assert_eq!(
        app.pid_shell.editor.active_overlay,
        Some(editor::CanvasOverlay::Flow)
    );
    render_once(&app);

    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::ToggleDock,
    )));
    assert!(app.pid_shell.editor.dock_collapsed);
    assert_eq!(app.win_size, (1194.0, 862.0));
    render_once(&app);
}

#[test]
fn wave0_ui_copy_has_no_banned_internal_jargon() {
    let _one = crate::headless_ui_lock();
    let banned = [
        "PIDPROMOTE",
        "PIDSAVEPID",
        "PIDCONVERT",
        "PIDPLOT",
        "ZOOM E",
        "TitleBlockInfo",
        "StrictVendor",
        "GraphicOID",
        "gate_save",
        "_Data.xml",
        "_Meta.xml",
        "gate_valve_alt",
        "PID_AUTHOR",
        "PID_SEMANTICS",
        "UNDO",
    ];
    let assert_clean = |app: &OpenCADStudio, tag: &str| {
        let texts = collect_all_texts(app);
        for term in banned {
            if let Some(hit) = texts.iter().find(|s| s.contains(term)) {
                panic!("screen {tag} leaked internal developer term {term:?} in {hit:?}");
            }
        }
    };

    let mut app = launched_default();
    assert_clean(&app, "S01");

    app.pid_shell.batch_convert.inputs = vec![PathBuf::from("PID-1001.dwg")];
    assert_clean(&app, "S01a");

    app.pid_shell.batch_convert.running = true;
    assert_clean(&app, "S01b");
    app.pid_shell.batch_convert.running = false;
    app.pid_shell.batch_convert.inputs.clear();

    app.pid_shell.batch_convert.results = vec![
        BatchSheetRow {
            path: PathBuf::from("PID-1001.dwg"),
            file_name: "PID-1001.dwg".to_owned(),
            format_tag: "DWG".to_owned(),
            drawing_number: "PID-1001".to_owned(),
            drawing_title: "急冷油系统".to_owned(),
            symbol_count: 12,
            high_count: 12,
            medium_count: 0,
            low_count: 0,
            fallback_count: 0,
            pipe_runs: 4,
            nozzle_count: 2,
            duplicate_count: 0,
            recognized_tags: vec!["V-101".to_owned()],
            recognized_lines: vec!["QO-101".to_owned()],
            strict_ok: true,
            error: None,
        },
        BatchSheetRow {
            path: PathBuf::from("PID-1002.dxf"),
            file_name: "PID-1002.dxf".to_owned(),
            format_tag: "DXF".to_owned(),
            drawing_number: "PID-1002".to_owned(),
            drawing_title: "分离塔".to_owned(),
            symbol_count: 8,
            high_count: 6,
            medium_count: 2,
            low_count: 0,
            fallback_count: 0,
            pipe_runs: 2,
            nozzle_count: 1,
            duplicate_count: 1,
            recognized_tags: vec!["T-102".to_owned()],
            recognized_lines: vec!["QO-102".to_owned()],
            strict_ok: false,
            error: None,
        },
    ];
    assert_clean(&app, "S02");
    assert!(
        !says(&app, "裸 .pid 0"),
        "S02 subtitle must omit zero raw pid count"
    );

    let _ = app.update(AppMessage::PidShell(Message::OpenExport(ExportScope::Batch)));
    assert_clean(&app, "S05b");
    let _ = app.update(AppMessage::PidShell(Message::ExportModal(
        export_modal::Message::Close,
    )));

    let _ = app.show_pid_screen(PidScreen::SppidFiles);
    assert_clean(&app, "S06");

    let _ = app.show_pid_screen(PidScreen::Review);
    app.pid_shell.review.evidence_expanded = true;
    assert_clean(&app, "S03");
    app.pid_shell.review.evidence_expanded = false;

    let _ = app.show_pid_screen(PidScreen::Editor);
    assert_clean(&app, "E01");

    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::OpenTemplateModal,
    )));
    assert_clean(&app, "E01b");
    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::CloseTemplateModal,
    )));

    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::ToggleOverlay(editor::CanvasOverlay::Flow),
    )));
    assert_clean(&app, "E01c");
    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::ToggleOverlay(editor::CanvasOverlay::Flow),
    )));

    let _ = app.show_pid_screen(PidScreen::AssetSymbols);
    assert_clean(&app, "A01");

    let _ = app.update(AppMessage::PidShell(Message::AssetsStudio(
        assets_studio::Message::OpenNewSymbol,
    )));
    assert_clean(&app, "A02");
    let _ = app.update(AppMessage::PidShell(Message::AssetsStudio(
        assets_studio::Message::CloseEditor,
    )));

    let _ = app.show_pid_screen(PidScreen::AssetFrames);
    assert_clean(&app, "A03");

    let _ = app.show_pid_screen(PidScreen::AssetRules);
    for tab in [
        tag_rules::RuleTab::TagRules,
        tag_rules::RuleTab::PipeColors,
        tag_rules::RuleTab::DrcSwitches,
        tag_rules::RuleTab::MasterData,
    ] {
        let _ = app.update(AppMessage::PidShell(Message::TagRules(
            tag_rules::Message::SwitchTab(tab),
        )));
        assert_clean(&app, &format!("A04:{:?}", tab));
    }

    let _ = app.show_pid_screen(PidScreen::Properties);
    assert_clean(&app, "E03");

    let _ = app.show_pid_screen(PidScreen::Validation);
    assert_clean(&app, "E04");

    let _ = app.show_pid_screen(PidScreen::Deliverables);
    for code in ["10", "07", "08", "09", "S1", "S2", "S3", "S4"] {
        let _ = app.update(AppMessage::PidShell(Message::Bom(
            bom::Message::SelectCatalog(code),
        )));
        assert_clean(&app, &format!("E05:{code}"));
    }
}

#[test]
fn s05b_batch_partial_export_skips_blocked_sheets() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    app.pid_shell.batch_convert.results = vec![
        BatchSheetRow {
            path: PathBuf::from("PID-OK.dwg"),
            file_name: "PID-OK.dwg".to_owned(),
            format_tag: "DWG".to_owned(),
            drawing_number: "PID-OK".to_owned(),
            drawing_title: "正常图纸".to_owned(),
            symbol_count: 10,
            high_count: 10,
            medium_count: 0,
            low_count: 0,
            fallback_count: 0,
            pipe_runs: 3,
            nozzle_count: 1,
            duplicate_count: 0,
            recognized_tags: vec!["V-1001".to_owned()],
            recognized_lines: vec![],
            strict_ok: true,
            error: None,
        },
        BatchSheetRow {
            path: PathBuf::from("PID-DUP.dxf"),
            file_name: "PID-DUP.dxf".to_owned(),
            format_tag: "DXF".to_owned(),
            drawing_number: "PID-DUP".to_owned(),
            drawing_title: "重号图纸".to_owned(),
            symbol_count: 6,
            high_count: 4,
            medium_count: 2,
            low_count: 0,
            fallback_count: 0,
            pipe_runs: 2,
            nozzle_count: 0,
            duplicate_count: 1,
            recognized_tags: vec!["XV-1012".to_owned()],
            recognized_lines: vec![],
            strict_ok: false,
            error: None,
        },
    ];

    app.pid_shell.export_modal.write_pid = false;
    app.pid_shell
        .batch_convert
        .source_versions
        .insert(PathBuf::from("PID-OK.dwg"), "mock".to_owned());
    let _ = app.update(AppMessage::PidShell(Message::OpenExport(
        ExportScope::Batch,
    )));
    assert!(app.pid_shell.export_modal.open);
    let pf = export_modal::compute_preflight(&app);
    assert_eq!(pf.valid_batch_count, 1);
    assert!(!pf.can_export);
    assert!(pf.can_export_valid_only);
    assert!(says(&app, "仅导出已通过的 1 张图纸"));
    assert!(says(&app, "返回核对剩余异常图"));
    render_once(&app);
}

#[test]
fn s01a_s01b_queue_ready_and_cancel_progress() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    assert_eq!(app.pid_shell.current(), Some(PidScreen::BatchConvert));

    app.pid_shell.batch_convert.inputs = vec![
        PathBuf::from("PID-1001-01.dwg"),
        PathBuf::from("PID-1001-02.dxf"),
    ];
    assert!(says(&app, "开始识别与转换 (2)"));
    assert!(says(&app, "批量转换 · 确认队列与配置"));
    render_once(&app);

    let task = batch_convert::update(&mut app, batch_convert::Message::StartBatch);
    assert!(app.pid_shell.batch_convert.running);
    assert!(says(&app, "取消转换"));
    assert!(says(&app, "正在识别与映射"));
    render_once(&app);

    let _ = app.update(AppMessage::PidShell(Message::BatchConvert(
        batch_convert::Message::CancelBatch,
    )));
    assert!(!app.pid_shell.batch_convert.running);
    assert!(app.pid_shell.batch_convert.cancelled);
    assert!(says(&app, "开始识别与转换 (2)"));

    app.drive_headless_task(task).unwrap();
    assert!(app.pid_shell.batch_convert.cancelled);
    assert!(!app.pid_shell.batch_convert.running);
    assert!(app.pid_shell.batch_convert.results.is_empty());
}

#[test]
fn s03_reclass_and_apply_to_same_block() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    let _ = app.dispatch_command("NEW");
    let _ = app.show_pid_screen(PidScreen::Editor);

    for x in [100.0_f64, 260.0_f64] {
        let _ = app.dispatch_command("PIDINSERT vessel");
        let t = app.feed_command(crate::command::StepInput::Point(glam::DVec3::new(
            x, 140.0, 0.0,
        )));
        app.drive_headless_task(t).unwrap();
        let t = app.feed_command(crate::command::StepInput::Enter);
        app.drive_headless_task(t).unwrap();
    }

    let _ = app.show_pid_screen(PidScreen::Review);
    let ti = app.active_tab;
    let handles: Vec<document::Handle> = app.tabs[ti]
        .scene
        .document
        .entities()
        .filter_map(|e| {
            PidAuthor::load(&app.tabs[ti].scene.document, e.common().handle)
                .map(|_| e.common().handle)
        })
        .collect();
    assert_eq!(handles.len(), 2);

    let _ = app.update(AppMessage::PidShell(Message::Review(
        review::Message::SelectQueueItem(handles[0]),
    )));
    let _ = app.update(AppMessage::PidShell(Message::Review(
        review::Message::ChangeSelectedClass("VALVE".to_owned()),
    )));
    assert!(says(&app, "应用到同类块"));
    render_once(&app);

    let _ = app.update(AppMessage::PidShell(Message::Review(
        review::Message::ApplyClassToSameBlock,
    )));
    for h in handles {
        let a = PidAuthor::load(&app.tabs[ti].scene.document, h).unwrap();
        assert_eq!(a.type_code, "VALVE");
    }
    render_once(&app);
}

#[test]
fn wave2_e01b_template_modal_and_e01c_flow_trace_drawer() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    let _ = app.show_pid_screen(PidScreen::Editor);
    let initial_tabs = app.tabs.len();

    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::OpenTemplateModal,
    )));
    assert!(app.pid_shell.editor.template_modal_open);
    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::SetTemplateSize("A2"),
    )));
    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::TemplateDwgNoChanged("PID-2026-01".to_owned()),
    )));
    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::TemplateDwgTitleChanged("新建急冷油流程".to_owned()),
    )));
    assert!(says(&app, "新建标准图纸与参考底图"));
    assert!(says(&app, "创建图纸并进入画布"));
    render_once(&app);

    let t = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::ConfirmCreateFromTemplate,
    )));
    app.drive_headless_task(t).unwrap();
    assert!(!app.pid_shell.editor.template_modal_open);
    assert!(app.tabs.len() > initial_tabs);
    let ov = review::read_title_block_override(&app.tabs[app.active_tab].scene.document);
    assert_eq!(ov.drawing_number, "PID-2026-01");
    assert_eq!(ov.drawing_title, "新建急冷油流程");
    assert_eq!(ov.seed_template, "A2");

    // E01c: place two objects and open Flow trace drawer.
    for x in [120.0_f64, 240.0_f64] {
        let _ = app.dispatch_command("PIDINSERT vessel");
        let t = app.feed_command(crate::command::StepInput::Point(glam::DVec3::new(
            x, 150.0, 0.0,
        )));
        app.drive_headless_task(t).unwrap();
        let t = app.feed_command(crate::command::StepInput::Enter);
        app.drive_headless_task(t).unwrap();
    }
    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::ToggleOverlay(editor::CanvasOverlay::Flow),
    )));
    assert!(says(&app, "工艺流路追踪"));
    render_once(&app);

    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::ToggleOverlay(editor::CanvasOverlay::Flow),
    )));
    assert!(!says(&app, "工艺流路追踪"));
}

#[test]
fn wave2_a02_custom_symbol_editor_hot_reloads_into_e01() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();
    let before_count = app
        .pid_symbols
        .categories()
        .iter()
        .map(|c| c.symbols.len())
        .sum::<usize>();

    let _ = app.show_pid_screen(PidScreen::Editor);
    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::OpenAssetSymbols,
    )));
    assert_eq!(app.pid_shell.current(), Some(PidScreen::AssetSymbols));
    assert!(app.pid_shell.assets_studio.editor_open);
    assert!(says(&app, "符号编辑器 · 自定义建库"));
    render_once(&app);

    let _ = app.update(AppMessage::PidShell(Message::AssetsStudio(
        assets_studio::Message::DraftNameChanged("高压夹套球阀".to_owned()),
    )));
    let _ = app.update(AppMessage::PidShell(Message::AssetsStudio(
        assets_studio::Message::DraftCategoryChanged("valve".to_owned()),
    )));
    let _ = app.update(AppMessage::PidShell(Message::AssetsStudio(
        assets_studio::Message::DraftPresetChanged(assets_studio::ShapePreset::JacketedBallValve),
    )));
    let _ = app.update(AppMessage::PidShell(Message::AssetsStudio(
        assets_studio::Message::SaveCustomSymbol,
    )));

    let after_count = app
        .pid_symbols
        .categories()
        .iter()
        .map(|c| c.symbols.len())
        .sum::<usize>();
    assert_eq!(after_count, before_count + 1);
    assert!(!app.pid_shell.assets_studio.editor_open);
    assert!(says(&app, "已保存并同步自定义符号"));

    // Return to E01 editor -> hot-reloaded symbol immediately appears in left drawer!
    let _ = app.show_pid_screen(PidScreen::Editor);
    assert!(says(&app, "高压夹套球阀"));
    render_once(&app);
}

#[test]
fn wave3_a03_frame_template_syncs_to_e01b_and_a04_rule_switch_drives_e04() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();

    // A03: configure frame template and sync to E01b.
    assert!(app.show_pid_screen(PidScreen::AssetFrames));
    let _ = app.update(AppMessage::PidShell(Message::AssetFrames(
        asset_frames::Message::SelectSize("A0"),
    )));
    let _ = app.update(AppMessage::PidShell(Message::AssetFrames(
        asset_frames::Message::DwgNoChanged("PID-9001".to_owned()),
    )));
    let _ = app.update(AppMessage::PidShell(Message::AssetFrames(
        asset_frames::Message::DwgTitleChanged("全厂核心工艺区".to_owned()),
    )));
    let _ = app.update(AppMessage::PidShell(Message::AssetFrames(
        asset_frames::Message::SaveAndSync,
    )));
    assert!(says(&app, "已保存 A0 图框与标题栏模板"));
    assert_eq!(app.pid_shell.editor.template_size, "A0");
    assert_eq!(app.pid_shell.editor.template_dwg_no, "PID-9001");
    assert_eq!(app.pid_shell.editor.template_dwg_title, "全厂核心工艺区");
    render_once(&app);

    // A04: toggle a rule off and verify E04 ruleset reflects it.
    assert!(app.show_pid_screen(PidScreen::AssetRules));
    assert!(says(&app, "工程规则中心"));
    let _ = app.update(AppMessage::PidShell(Message::TagRules(
        tag_rules::Message::SwitchTab(tag_rules::RuleTab::DrcSwitches),
    )));
    let first_rule_id = crate::pid::drc::builtin_rules::builtin()
        .rules
        .first()
        .map(|r| r.id.clone())
        .unwrap();
    let _ = app.update(AppMessage::PidShell(Message::TagRules(
        tag_rules::Message::ToggleRule {
            id: first_rule_id.clone(),
            enabled: false,
        },
    )));
    let eff = app.pid_shell.tag_rules.effective_ruleset();
    assert!(!eff.rule(&first_rule_id).unwrap().enabled);
    render_once(&app);

    // Bump EQUIPMENT tag rules and verify A04 -> E03 renumber defaults stay synced.
    let _ = app.update(AppMessage::PidShell(Message::TagRules(
        tag_rules::Message::SwitchTab(tag_rules::RuleTab::TagRules),
    )));
    let _ = app.update(AppMessage::PidShell(Message::TagRules(
        tag_rules::Message::BumpTagStart {
            type_code: "EQUIPMENT".to_owned(),
            delta: 20,
        },
    )));
    let _ = app.update(AppMessage::PidShell(Message::TagRules(
        tag_rules::Message::BumpTagStep {
            type_code: "EQUIPMENT".to_owned(),
            delta: 2,
        },
    )));
    let (expected_start, expected_step) = app
        .pid_shell
        .tag_rules
        .renum_defaults(properties::CategoryFilter::Equipment);
    assert!(app.show_pid_screen(PidScreen::Properties));
    let _ = app.update(AppMessage::PidShell(Message::Properties(
        properties::Message::SetMode(properties::BatchMode::Renumber),
    )));
    assert_eq!(app.pid_shell.properties.renum_start, expected_start);
    assert_eq!(app.pid_shell.properties.renum_step, expected_step);

    // Direct navigation to E04 Validation on an open drawing automatically recomputes report.
    assert!(app.show_pid_screen(PidScreen::Editor));
    assert!(app.show_pid_screen(PidScreen::Validation));
    assert_eq!(app.pid_shell.current(), Some(PidScreen::Validation));
    assert!(says(&app, "工程校审"));
    let report = app
        .pid_shell
        .validation
        .last_report
        .as_ref()
        .expect("E04 validation report auto-refreshed on entry");
    let total_builtin = crate::pid::drc::builtin_rules::builtin()
        .rules
        .iter()
        .filter(|r| r.enabled)
        .count();
    assert!(report.summary.rules_run < total_builtin);
    render_once(&app);
}

#[test]
fn wave3_e03_batch_property_edit_preview_apply_and_undo() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();

    let _ = app.show_pid_screen(PidScreen::Editor);
    let tab_a_idx = app.active_tab;
    let _ = app.dispatch_command("PIDINSERT vessel");
    let t = app.feed_command(crate::command::StepInput::Point(glam::DVec3::new(
        100.0, 120.0, 0.0,
    )));
    app.drive_headless_task(t).unwrap();
    let t = app.feed_command(crate::command::StepInput::Enter);
    app.drive_headless_task(t).unwrap();

    assert!(app.show_pid_screen(PidScreen::Properties));
    assert!(says(&app, "批量属性"));
    let _ = app.update(AppMessage::PidShell(Message::Properties(
        properties::Message::ToggleSelectAll,
    )));
    assert!(!app.pid_shell.properties.selected.is_empty());

    let _ = app.update(AppMessage::PidShell(Message::Properties(
        properties::Message::ValueChanged("重油反应塔".to_owned()),
    )));
    let _ = app.update(AppMessage::PidShell(Message::Properties(
        properties::Message::TogglePreview(true),
    )));
    assert!(says(&app, "改前影响预览"));

    let _ = app.update(AppMessage::PidShell(Message::Properties(
        properties::Message::ApplyBatch,
    )));
    assert!(says(&app, "批量更新为「重油反应塔」"));
    assert!(says(&app, "重油反应塔"));

    // Cross-tab safety: opening Tab B must block undo from Tab A without overwriting Tab B.
    let t_new = app.update(AppMessage::TabNew);
    app.drive_headless_task(t_new).unwrap();
    let _ = app.update(AppMessage::PidShell(Message::Properties(
        properties::Message::UndoLastBatch,
    )));
    assert!(
        app.pid_shell
            .properties
            .error
            .as_deref()
            .is_some_and(|e| e.contains("其他图纸标签页"))
    );
    assert!(app.pid_shell.properties.last_undo.is_some());

    // Switch back to Tab A and undo cleanly succeeds.
    app.active_tab = tab_a_idx;
    let _ = app.update(AppMessage::PidShell(Message::Properties(
        properties::Message::UndoLastBatch,
    )));
    assert!(says(&app, "已整批撤回"));
    assert!(app.pid_shell.properties.last_undo.is_none());
    render_once(&app);
}

#[test]
fn wave3_e04_drc_check_waiver_and_e05_deliverables_gate() {
    let _one = crate::headless_ui_lock();
    let mut app = launched_default();

    let _ = app.show_pid_screen(PidScreen::Editor);
    let _ = app.dispatch_command("PIDINSERT transmitter");
    let t = app.feed_command(crate::command::StepInput::Point(glam::DVec3::new(
        180.0, 140.0, 0.0,
    )));
    app.drive_headless_task(t).unwrap();
    let t = app.feed_command(crate::command::StepInput::Enter);
    app.drive_headless_task(t).unwrap();

    // E04 runs check automatically on entry; transmitter deterministically triggers a non-Error item.
    assert!(app.show_pid_screen(PidScreen::Validation));
    let report = app
        .pid_shell
        .validation
        .last_report
        .clone()
        .expect("E04 validation report populated");
    let warn_item = report
        .results
        .iter()
        .find(|r| r.severity != crate::pid::drc::Severity::Error)
        .expect("transmitter must yield at least one waivable warning/info rule")
        .clone();

    let _ = app.update(AppMessage::PidShell(Message::Validation(
        validation::Message::BeginWaive {
            rule_id: warn_item.rule_id.clone(),
            object_key: warn_item.object_key.clone(),
        },
    )));
    let _ = app.update(AppMessage::PidShell(Message::Validation(
        validation::Message::WaiverReasonChanged("工艺试车阶段暂保留预留口".to_owned()),
    )));
    let _ = app.update(AppMessage::PidShell(Message::Validation(
        validation::Message::SubmitWaiver,
    )));
    assert!(says(&app, "已登记规则"));
    assert!(!crate::pid::drc::waivers(&app.tabs[app.active_tab].scene.document).is_empty());

    // Gate must block delivery when DR-009 (missing legend standard) or other Error exists.
    assert!(app.show_pid_screen(PidScreen::Deliverables));
    let _ = app.update(AppMessage::PidShell(Message::Bom(
        bom::Message::DeliverPackage,
    )));
    assert!(app.pid_shell.bom.package_error.is_some());
    assert!(app.pid_shell.bom.package_summary.is_none());

    // Resolve DR-009 by storing MasterData and disable remaining blocking Error rules in A04 to test release flow.
    let ti = app.active_tab;
    crate::pid::master_data::store_in_drawing(
        &mut app.tabs[ti].scene.document,
        &crate::pid::master_data::defaults("HG/T 20519"),
    );
    assert!(app.show_pid_screen(PidScreen::Validation));
    let after_md = app
        .pid_shell
        .validation
        .last_report
        .clone()
        .expect("E04 auto-rechecked after master data update");
    for r in after_md
        .results
        .iter()
        .filter(|r| !r.waived && r.severity == crate::pid::drc::Severity::Error)
    {
        let _ = app.update(AppMessage::PidShell(Message::TagRules(
            tag_rules::Message::ToggleRule {
                id: r.rule_id.clone(),
                enabled: false,
            },
        )));
    }

    // E05 Deliverables renders filtered catalogs and writes deliverable package on pass.
    assert!(app.show_pid_screen(PidScreen::Deliverables));
    assert!(says(&app, "清册与移交"));
    for code in ["01", "04", "07", "08", "09", "S1", "S2", "S3", "S4"] {
        let _ = app.update(AppMessage::PidShell(Message::Bom(
            bom::Message::SelectCatalog(code),
        )));
        render_once(&app);
    }
    let _ = app.update(AppMessage::PidShell(Message::Bom(
        bom::Message::DeliverPackage,
    )));
    assert!(
        app.pid_shell.bom.package_error.is_none(),
        "unexpected gate error: {:?}",
        app.pid_shell.bom.package_error
    );
    assert!(app
        .pid_shell
        .bom
        .package_summary
        .as_deref()
        .is_some_and(|s| s.contains("发布门禁通过") && s.contains("范围不适用")));
    let export_dir = app
        .pid_shell
        .bom
        .last_export_dir
        .clone()
        .expect("deliverables export directory recorded");
    assert!(export_dir.join("00-总图清册摘要.txt").is_file());
    let bom_csv = export_dir.join("10-综合材料总表.csv");
    assert!(bom_csv.is_file());
    assert!(std::fs::metadata(&bom_csv).unwrap().len() > 0);
    let _ = std::fs::remove_dir_all(&export_dir);
}
