//! Exercise the actual editable model and E05 publication across independent app instances.
use super::super::*;
use super::Scratch;
use crate::app::pid_shell::properties::Message as Property;
use crate::pid::{master_data, persist::PidAuthor, propagate::split_props};
use document::{
    entities::{Circle, Line},
    types::Vector3,
    EntityType, Handle,
};
use std::{fs, path::Path};

const OBJECTS: [(&str, &str, &str); 4] = [
    ("01", "EQUIPMENT", "E-1001"),
    ("02", "VALVE", "V-1001"),
    ("03", "PIPE_LINE", "L-1001"),
    ("04", "INSTRUMENT", "I-1001"),
];

fn write_fixture(path: &Path, complete: bool) {
    use crate::pid::symbols::{placed_ports, SymbolLibrary};
    use document::entities::Insert;
    let mut app = OpenCADStudio::new_for_test();
    assert!(app.show_pid_screen(PidScreen::Editor));
    let scene = &mut app.tabs[app.active_tab].scene;
    let library = SymbolLibrary::builtin();
    library.instantiate(scene);
    let doc = &mut scene.document;
    doc.header.insertion_units = 4;
    let mut data = master_data::defaults("HG/T 20519");
    if complete {
        data.pipe_classes.push(master_data::Entry {
            name: "A1A".into(),
            attrs: vec![],
        });
        data.fluid_codes.push(master_data::Entry {
            name: "水".into(),
            attrs: vec![],
        });
    }
    master_data::store_in_drawing(doc, &data);
    let mut ends = Vec::new();
    for (_, code, tag) in OBJECTS {
        let mut fields = serde_json::json!({"名称":format!("Initial-{tag}")});
        let mut ports = String::new();
        let entity = match code {
            "EQUIPMENT" | "VALVE" => {
                let (block, x) = if code == "EQUIPMENT" {
                    ("PID_SYM_equipment_pump", 30.)
                } else {
                    fields["公称直径"] = "DN50".into();
                    fields["压力等级"] = "PN16".into();
                    ("PID_SYM_valve_gate_valve", 180.)
                };
                let insert = Insert::new(block, Vector3::new(x, 30., 0.));
                let mut points = placed_ports(doc, &insert);
                points.sort_by(|a, b| a.0.total_cmp(&b.0));
                let &(px, py) = if code == "EQUIPMENT" {
                    points.last()
                } else {
                    points.first()
                }
                .expect("symbol has ports");
                ends.push(Vector3::new(px, py, 0.));
                ports = library.symbol_ports(block).join(",");
                EntityType::Insert(insert)
            }
            "PIPE_LINE" => {
                fields["管道等级"] = "A1A".into();
                fields["公称直径"] = "DN50".into();
                fields["流体介质"] = "水".into();
                fields["设计压力"] = "1.0".into();
                fields["设计温度"] = "35".into();
                EntityType::Line(Line::from_points(ends[0], ends[1]))
            }
            "INSTRUMENT" => {
                fields["仪表回路"] = "1001".into();
                fields["仪表功能"] = "PT".into();
                let mut circle = Circle::new();
                circle.center = Vector3::new(105., 70., 0.);
                circle.radius = 7.;
                EntityType::Circle(circle)
            }
            _ => unreachable!(),
        };
        let h = doc.add_entity(entity).unwrap();
        PidAuthor {
            type_code: code.into(),
            topology: if code == "PIPE_LINE" {
                "pipe_line".into()
            } else {
                String::new()
            },
            tag: tag.into(),
            ports,
            tag_status: "ok".into(),
            tag_source: "manual".into(),
            props: fields.to_string(),
            ..Default::default()
        }
        .store(doc, h);
    }
    crate::io::save(doc, path).unwrap();
}

#[test]
fn issue_292_incomplete_master_blocks_publication() {
    let _guard = crate::headless_ui_lock();
    let dir = Scratch::new();
    let file = dir.0.join("Missing.dwg");
    write_fixture(&file, false);
    let mut app = open_model(&file);
    check_all(&app, 0);
    let checks = project_index::fresh_snapshot(&app)
        .unwrap()
        .report(&app, Trigger::BeforePublish);
    assert!(checks.release_blocked());
    for id in ["DR-022", "DR-104"] {
        assert!(
            checks.results.iter().any(|r| r.rule_id == id && !r.waived),
            "{id}"
        );
    }
    assert!(app.show_pid_screen(PidScreen::Deliverables));
    let out = dir.0.join("exports");
    fs::create_dir(&out).unwrap();
    let _ = update(&mut app, Message::OutputRootPicked(Some(out.clone())));
    let _ = update(&mut app, Message::DeliverPackage);
    let state = &app.pid_shell.bom;
    assert!(
        state
            .package_error
            .as_deref()
            .is_some_and(|e| e.contains("门禁")),
        "{:?}",
        state.package_error
    );
    assert!(state.last_export_dir.is_none());
    assert_eq!(fs::read_dir(out).unwrap().count(), 0);
}

fn open_model(path: &Path) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.default_assoc_prompted = true;
    app.donation_prompt_version = env!("OCS_APP_VERSION").to_owned();
    let task = app.update(AppMessage::OpenRecent(path.to_owned()));
    app.drive_headless_task(task).unwrap();
    if app.missing_fonts.is_some() {
        let _ = app.update(AppMessage::MissingFontsDismiss);
    }
    assert!(app.show_pid_screen(PidScreen::Editor));
    assert_eq!(app.tabs[app.active_tab].current_path.as_deref(), Some(path));
    app
}

fn object(app: &OpenCADStudio, tag: &str) -> (Handle, String) {
    let doc = &app.tabs[app.active_tab].scene.document;
    let list: Vec<_> = doc
        .model_space_entities()
        .filter_map(|e| {
            let h = e.common().handle;
            let a = PidAuthor::load(doc, h)?;
            (a.tag == tag).then(|| (h, split_props(&a.props).0["名称"].clone()))
        })
        .collect();
    assert_eq!(list.len(), 1, "model {tag}");
    list[0].clone()
}

fn check_all(app: &OpenCADStudio, changed: usize) {
    let books = preview(app).expect("live registers");
    assert_eq!(books.books[10].rows.len(), 4);
    for (i, (code, kind, tag)) in OBJECTS.iter().enumerate() {
        let expected = format!("{}-{tag}", if i < changed { "Edited" } else { "Initial" });
        let (h, actual) = object(app, tag);
        assert_eq!(actual, expected);
        let book = &books.books[i + 1];
        assert_eq!(book.item.code, *code);
        assert_eq!(book.rows.len(), 1, "{code}");
        let row = &book.rows[0];
        assert_eq!(row[2], *tag);
        assert_eq!(row[3], expected);
        assert_eq!(row[7], *kind);
        assert!(books.books[10].rows.contains(row));
        assert_eq!(
            book.links[0].handle(&project_index::snapshot(app).unwrap().summaries[0]),
            Some(h)
        );
    }
}

fn manipulate(app: &mut OpenCADStudio, action: Property) {
    let task = app.update(AppMessage::PidShell(ShellMessage::Properties(action)));
    app.drive_headless_task(task).unwrap();
    assert!(
        app.pid_shell.properties.error.is_none(),
        "{:?}",
        app.pid_shell.properties.error
    );
}

fn edit_name(app: &mut OpenCADStudio, tag: &str) {
    app.pid_shell.properties.selected.clear();
    manipulate(app, Property::QueryChanged(tag.into()));
    manipulate(app, Property::ToggleSelectAll);
    assert_eq!(app.pid_shell.properties.selected.len(), 1);
    manipulate(app, Property::ValueChanged(format!("Edited-{tag}")));
    manipulate(app, Property::TogglePreview(true));
    manipulate(app, Property::ApplyBatch);
}

fn click_for(app: &mut OpenCADStudio, code: &'static str, n: usize) -> Message {
    assert!(app.show_pid_screen(PidScreen::Deliverables));
    let _ = update(app, Message::SelectCatalog(code));
    let b = preview(app).unwrap();
    let volume = &b.books[code.parse::<usize>().unwrap()];
    let id = &volume.links[n].drawings[0];
    Message::Locate(locate::Request::new(Arc::downgrade(&b), code, n, id))
}

fn ship(app: &mut OpenCADStudio, dir: &Path) -> Vec<Vec<u8>> {
    assert!(app.show_pid_screen(PidScreen::Deliverables));
    let _ = update(app, Message::OutputRootPicked(Some(dir.to_owned())));
    let _ = update(app, Message::DeliverPackage);
    let st = &app.pid_shell.bom;
    assert!(st.package_error.is_none(), "{:?}", st.package_error);
    let dest = st.last_export_dir.as_ref().unwrap();
    assert_eq!(fs::read_dir(dest).unwrap().count(), 15);
    let books = preview(app).unwrap();
    OBJECTS
        .iter()
        .enumerate()
        .map(|(i, (_, _, tag))| {
            let volume = &books.books[i + 1];
            let actual = fs::read(dest.join(volume.filename())).unwrap();
            assert_eq!(actual, volume.bytes());
            let csv = std::str::from_utf8(&actual).unwrap();
            assert_eq!(csv.lines().count(), 2);
            assert!(
                csv.lines()
                    .nth(1)
                    .unwrap()
                    .contains(&format!(",{tag},Edited-{tag},")),
                "{csv}"
            );
            actual
        })
        .collect()
}

#[test]
fn issue_292_edit_undo_reopen_and_publish_four_registers() {
    let _guard = crate::headless_ui_lock();
    let scratch = Scratch::new();
    let base = scratch.0.as_path();
    let initial = base.join("Project.dwg");
    let saved = base.join("reopen").join("Project.dwg");
    fs::create_dir(saved.parent().unwrap()).unwrap();
    write_fixture(&initial, true);
    let original = fs::read(&initial).unwrap();
    let mut a = open_model(&initial);
    check_all(&a, 0);
    for (i, (code, _, tag)) in OBJECTS.into_iter().enumerate() {
        let click = click_for(&mut a, code, 0);
        let _ = update(&mut a, click.clone());
        assert_eq!(a.pid_shell.bom.locate_error, None);
        assert_eq!(a.pid_shell.current(), Some(PidScreen::Editor));
        assert_eq!(
            a.tabs[a.active_tab].scene.selected_handles_in_order(),
            vec![object(&a, tag).0]
        );
        edit_name(&mut a, tag);
        check_all(&a, i + 1);
        let _ = update(&mut a, click);
        assert!(a.pid_shell.bom.locate_error.is_some());
        manipulate(&mut a, Property::UndoLastBatch);
        check_all(&a, i);
        edit_name(&mut a, tag);
        check_all(&a, i + 1);
    }
    let evaluated = project_index::fresh_snapshot(&a).unwrap();
    let checks = evaluated.report(&a, Trigger::BeforePublish);
    assert!(!checks.release_blocked(), "{:?}", checks.results);
    let live = ship(&mut a, base);
    crate::io::save(&a.tabs[a.active_tab].scene.document, &saved).unwrap();
    drop(a);
    let mut b = open_model(&saved);
    check_all(&b, 4);
    let cold = ship(&mut b, base);
    assert_eq!(live, cold);
    assert_eq!(fs::read(&initial).unwrap(), original);
    if let Some(path) = std::env::var_os("OCS_292_CASE_DIR") {
        let dir = PathBuf::from(path);
        fs::create_dir(&dir).unwrap();
        fs::copy(&initial, dir.join("initial.dwg")).unwrap();
        fs::copy(&saved, dir.join("edited.dwg")).unwrap();
        for (i, bytes) in cold.iter().enumerate() {
            fs::write(dir.join(format!("{}.csv", OBJECTS[i].0)), bytes).unwrap();
        }
    }
}

/// A project member must be opened explicitly. An old reference must never
/// jump to a different drawing, a replaced file or a removed object.
#[test]
fn issue_292_project_member_and_replaced_file_require_fresh_selection() {
    let _guard = crate::headless_ui_lock();
    let scratch = Scratch::new();
    project_index::create_empty(&scratch.0).unwrap();
    let primary = scratch.0.join("A.dwg");
    let other = scratch.0.join("B.dwg");
    write_fixture(&primary, true);
    crate::io::save(&super::coverage_document(Some("E-9999")), &other).unwrap();
    // Stage two real revisions before opening A. Windows denies writes
    // during an edit. Use the older fingerprint to simulate a stale view.
    let saved = fs::read(&primary).unwrap();
    let replacement = fs::read(&other).unwrap();
    assert_ne!(saved.len(), replacement.len());
    fs::write(&primary, &replacement).unwrap();
    let previous = crate::io::edit_lock::FileFingerprint::capture(&primary).unwrap();
    fs::write(&primary, &saved).unwrap();
    let mut app = open_model(&primary);
    let original = app.active_tab;
    project_index::set_scope(&mut app, Scope::AllProject);
    let books = preview(&app).unwrap();
    let index = books.books[1]
        .links
        .iter()
        .position(|link| link.tag == "E-9999")
        .unwrap();
    let remote = click_for(&mut app, "01", index);
    let _ = update(&mut app, remote);
    let error = app.pid_shell.bom.locate_error.as_deref().unwrap();
    assert!(error.contains("尚未打开") && error.contains("B"), "{error}");
    assert_eq!(app.active_tab, original);
    assert!(app.tabs[original]
        .scene
        .selected_handles_in_order()
        .is_empty());

    project_index::set_scope(&mut app, Scope::Current);
    let outdated = click_for(&mut app, "01", 0);
    assert_ne!(
        app.tabs[original].disk_fingerprint.as_ref(),
        Some(&previous)
    );
    app.tabs[original].disk_fingerprint = Some(previous);
    let _ = update(&mut app, outdated);
    let error = app.pid_shell.bom.locate_error.as_deref().unwrap();
    assert!(error.contains("换版"), "{error}");
    assert_eq!(app.active_tab, original);
    assert!(app.tabs[original]
        .scene
        .selected_handles_in_order()
        .is_empty());
    assert_eq!(fs::read(&primary).unwrap(), saved);
    assert_eq!(fs::read(&other).unwrap(), replacement);
    drop(app);

    // Reopen the saved original in a fresh instance before deleting the
    // in-memory object. A stale click cannot select a surviving neighbour.
    let mut reopened = open_model(&primary);
    let old = click_for(&mut reopened, "01", 0);
    let (handle, _) = object(&reopened, "E-1001");
    let scene = &mut reopened.tabs[reopened.active_tab].scene;
    let _ = scene.document.remove_entity(handle);
    assert!(scene.document.get_entity(handle).is_none());
    scene.bump_geometry();
    let _ = update(&mut reopened, old);
    assert!(reopened.pid_shell.bom.locate_error.is_some());
    assert!(reopened.tabs[reopened.active_tab]
        .scene
        .selected_handles_in_order()
        .is_empty());
    let refreshed = preview(&reopened).unwrap();
    assert!(refreshed.books[1].rows.is_empty());
    assert_eq!(refreshed.books[10].rows.len(), 3);
    assert_eq!(fs::read(&primary).unwrap(), saved);
}

// Exercise the buttons in the full shell. Capture the messages before
// applying them so a drawing can also change between click and dispatch.
mod controls {
    use super::*;
    use crate::ui::style::pid_tokens::PidTheme;

    const SIZE: iced::Size = iced::Size::new(1700., 1100.);
    const SHEET: &str = "DWG292";

    fn dispatch(app: &mut OpenCADStudio, messages: Vec<AppMessage>) {
        assert!(!messages.is_empty());
        for message in messages {
            let task = app.update(message);
            app.drive_headless_task(task).unwrap();
        }
    }

    fn catalog(app: &mut OpenCADStudio, code: &str) {
        assert!(app.show_pid_screen(PidScreen::Deliverables));
        let item = CATALOG.iter().find(|c| c.code == code).unwrap();
        let mut ui = iced_test::Simulator::with_size(Default::default(), SIZE, app.view_main());
        ui.click(item.title)
            .unwrap_or_else(|err| panic!("catalog {code}: {err:?}"));
        let messages: Vec<_> = ui.into_messages().collect();
        assert!(messages.iter().any(|message| matches!(message,
            AppMessage::PidShell(ShellMessage::Bom(Message::SelectCatalog(c))) if *c == code)));
        dispatch(app, messages);
        assert_eq!(app.pid_shell.bom.selected_code, code);
    }

    fn locate_button(app: &OpenCADStudio, tag: &str) -> Vec<AppMessage> {
        let mut ui = iced_test::Simulator::with_size(Default::default(), SIZE, app.view_main());
        // The combined register repeats the same drawing label in every row.
        // Aim down the action column at the visible tag, independent of the
        // catalog's ordering, row numbers and internal link metadata.
        let x = ui
            .find(SHEET)
            .expect("visible drawing button")
            .visible_bounds()
            .unwrap()
            .center_x();
        let y = ui
            .find(tag)
            .expect("visible row tag")
            .visible_bounds()
            .unwrap()
            .center_y();
        ui.point_at(iced::Point::new(x, y));
        let _ = ui.simulate(iced_test::simulator::click());
        let events: Vec<_> = ui.into_messages().collect();
        assert_eq!(
            events
                .iter()
                .filter(|m| matches!(
                    m,
                    AppMessage::PidShell(ShellMessage::Bom(Message::Locate(_)))
                ))
                .count(),
            1,
            "expected one locate event for {tag} at {x},{y}"
        );
        events
    }

    fn selected(app: &OpenCADStudio) -> Vec<Handle> {
        app.tabs[app.active_tab].scene.selected_handles_in_order()
    }

    #[test]
    fn issue_292_buttons_select_exact_object_in_each_register_and_combined_table() {
        let _guard = crate::headless_ui_lock();
        let scratch = Scratch::new();
        let path = scratch.0.join(format!("{SHEET}.dwg"));
        write_fixture(&path, true);
        let original = fs::read(&path).unwrap();
        let mut app = open_model(&path);
        let id = app.tabs[app.active_tab].id;
        for theme in [PidTheme::Light, PidTheme::Dark] {
            app.apply_pid_appearance(theme);
            for combined in [false, true] {
                for (code, kind, tag) in OBJECTS {
                    let code = if combined { "10" } else { code };
                    let expected = object(&app, tag).0;
                    catalog(&mut app, code);
                    let events = locate_button(&app, tag);
                    assert_ne!(selected(&app), vec![expected]);
                    dispatch(&mut app, events);
                    assert_eq!(app.pid_shell.bom.locate_error, None);
                    assert_eq!(app.pid_shell.current(), Some(PidScreen::Editor));
                    let tab = &app.tabs[app.active_tab];
                    assert_eq!(tab.id, id);
                    assert_eq!(tab.current_path.as_deref(), Some(path.as_path()));
                    assert_eq!(selected(&app), vec![expected], "{code} {tag}");
                    let author = PidAuthor::load(&tab.scene.document, selected(&app)[0]).unwrap();
                    assert_eq!(author.tag, tag);
                    assert_eq!(author.type_code, kind);
                    assert!(!tab.dirty);
                }
            }
        }
        assert_eq!(fs::read(&path).unwrap(), original);
    }

    #[test]
    fn issue_292_buttons_reject_changed_fingerprint_and_deleted_target() {
        let _guard = crate::headless_ui_lock();
        let scratch = Scratch::new();
        let path = scratch.0.join(format!("{SHEET}.dwg"));
        // Two real file versions. Do not overwrite an edit-locked file.
        crate::io::save(&super::super::coverage_document(Some("E-9000")), &path).unwrap();
        let previous = crate::io::edit_lock::FileFingerprint::capture(&path).unwrap();
        fs::remove_file(&path).unwrap();
        write_fixture(&path, true);
        let original = fs::read(&path).unwrap();
        let mut app = open_model(&path);
        let i = app.active_tab;
        let current = app.tabs[i].disk_fingerprint.clone().unwrap();
        assert_ne!(current, previous);
        let preserved = object(&app, "V-1001").0;
        let target = object(&app, "E-1001").0;
        app.tabs[i].scene.select_entities(&[preserved]);
        for (changed, reason) in [(true, "换版"), (false, "失效")] {
            catalog(&mut app, "01");
            let events = locate_button(&app, "E-1001");
            assert_eq!(selected(&app), vec![preserved]);
            if changed {
                app.tabs[i].disk_fingerprint = Some(previous.clone());
            } else {
                let scene = &mut app.tabs[i].scene;
                scene.document.remove_entity(target).unwrap();
                scene.bump_geometry();
                assert!(scene.document.get_entity(target).is_none());
            }
            dispatch(&mut app, events);
            assert_eq!(app.active_tab, i);
            assert_eq!(app.pid_shell.current(), Some(PidScreen::Deliverables));
            assert_eq!(selected(&app), vec![preserved]);
            let error = app
                .pid_shell
                .bom
                .locate_error
                .as_deref()
                .expect("rejection");
            assert!(error.contains(reason), "{error}");
            let mut ui = iced_test::Simulator::with_size(Default::default(), SIZE, app.view_main());
            assert!(
                ui.find(error).unwrap().visible_bounds().is_some(),
                "missing visible error {error}"
            );
            drop(ui);
            app.tabs[i].disk_fingerprint = Some(current.clone());
        }
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}
