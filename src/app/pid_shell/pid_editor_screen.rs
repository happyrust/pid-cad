//! The editor screen: its layout against the design, each thing that can be
//! pressed against the command it stands for, what the inspector shows
//! against the records, and what of the general interface is no longer in
//! the module.

use std::collections::BTreeMap;

use iced::{Point, Rectangle, Size};
use serde_json::{json, Value};

use super::editor::{self, ImportedLabel, ImportedSymbol, Inspected, Tool};
use super::*;
use crate::app::pid_symbol_block_tests::{lettered, put_in_front, reference, restate, VALVE};
use crate::cli::GuiConfig;
use crate::pid::persist::PidAuthor;
use crate::pid::topology::{ConnectorKind, TopologyTable};
use crate::ui::dock::PanelId;

/// The design's frame.
const WINDOW: Size = Size::new(1600.0, 1000.0);

// ── An application in a window ───────────────────────────────────────────

/// The application as a launch leaves it once the startup prompts have been
/// answered, in a window of the design's size: in the module, or with
/// `--classic` and a drawing.
fn launched(classic: bool) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.default_assoc_prompted = true;
    app.donation_prompt_version = env!("OCS_APP_VERSION").to_owned();
    let cfg = GuiConfig {
        classic,
        new: true,
        ..GuiConfig::default()
    };
    let first = app.open_first_screen(&cfg);
    app.drive_headless_task(first)
        .expect("the first screen opens without a window");
    let _ = app.update(AppMessage::WindowResized(WINDOW.width, WINDOW.height));
    app
}

fn headless() -> iced::Renderer {
    use iced_test::core::renderer;
    iced_test::futures::futures::executor::block_on(<iced::Renderer as renderer::Headless>::new(
        renderer::Settings::default(),
        std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
    ))
    .expect("headless renderer")
}

/// Draw the window once, what is open over it included; where every
/// reporting widget is, in window coordinates.
fn drawn(app: &OpenCADStudio) -> BTreeMap<String, Rectangle> {
    drawn_at(app, WINDOW)
}

fn drawn_at(app: &OpenCADStudio, window: Size) -> BTreeMap<String, Rectangle> {
    use iced_test::core::{mouse, renderer, shell, window as core_window};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    crate::ui::wrap_bar::forget_bounds("");
    let mut renderer = headless();
    let mut ui = UserInterface::build(app.view_main(), window, Cache::default(), &mut renderer);
    // An interface lays what is open over it out when it is updated, and
    // draws none of it that it has not laid out.
    let _ = ui.update(
        &core_window::Headless,
        &shell::Waker::noop(),
        &[iced::Event::Window(iced::window::Event::RedrawRequested(
            iced::time::Instant::now(),
        ))],
        mouse::Cursor::Unavailable,
        &mut renderer,
        &mut Vec::new(),
    );
    ui.draw(
        &mut renderer,
        &app.active_theme,
        &renderer::Style {
            text_color: iced::Color::BLACK,
        },
        mouse::Cursor::Unavailable,
    );
    crate::ui::wrap_bar::recorded_bounds().into_iter().collect()
}

/// Where the part of the editor called `name` is.
fn at(parts: &BTreeMap<String, Rectangle>, name: &str) -> Rectangle {
    *parts
        .get(&editor::part(name))
        .unwrap_or_else(|| panic!("{name} is drawn: {:?}", parts.keys().collect::<Vec<_>>()))
}

/// Whether the text `label` is in the window.
fn says(app: &OpenCADStudio, label: &str) -> bool {
    use iced_test::core::widget;
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    use iced_test::Selector;
    let mut renderer = headless();
    let mut ui = UserInterface::build(app.view_main(), WINDOW, Cache::default(), &mut renderer);
    let mut find = Selector::find(label);
    ui.operate(&renderer, &mut widget::operation::black_box(&mut find));
    matches!(
        widget::Operation::finish(&find),
        widget::operation::Outcome::Some(Some(_))
    )
}

/// A click of the left button at `place`: what the widgets publish.
/// Nothing is given to the application.
fn press(app: &OpenCADStudio, place: Point) -> Vec<AppMessage> {
    press_at(app, WINDOW, place)
}

fn press_at(app: &OpenCADStudio, window: Size, place: Point) -> Vec<AppMessage> {
    use iced_test::core::{mouse, shell, window as core_window};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    let mut renderer = headless();
    let mut cache = Cache::default();
    let mut published = Vec::new();
    for event in [
        mouse::Event::CursorMoved { position: place },
        mouse::Event::ButtonPressed(mouse::Button::Left),
        mouse::Event::ButtonReleased(mouse::Button::Left),
    ] {
        let mut ui = UserInterface::build(app.view_main(), window, cache, &mut renderer);
        let _ = ui.update(
            &core_window::Headless,
            &shell::Waker::noop(),
            &[iced::Event::Mouse(event)],
            mouse::Cursor::Available(place),
            &mut renderer,
            &mut published,
        );
        cache = ui.into_cache();
    }
    published
}

fn told(published: &[AppMessage]) -> Vec<String> {
    published
        .iter()
        .map(|message| format!("{message:?}"))
        .collect()
}

/// The same click, with what it publishes given to the application as the
/// runtime gives it. What was published, as text.
fn click(app: &mut OpenCADStudio, place: Point) -> Vec<String> {
    let published = press(app, place);
    let said = told(&published);
    for message in published {
        // Opening a drawing and bringing one forward finish in the task.
        let task = app.update(message);
        app.drive_headless_task(task)
            .expect("what the press started runs without a window");
    }
    said
}

/// One request on the control channel, as an automation client makes it.
fn request(app: &mut OpenCADStudio, mut req: Value) -> Value {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let state = app.control_state();
    req["protocol"] = json!(1);
    req["document_id"] = state["document_id"].clone();
    req["revision"] = state["revision"].clone();
    req["client_id"] = json!("test");
    req["request_id"] = json!(format!(
        "pid-editor-{}",
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    let (response, task) = app.control_request(req.clone());
    app.drive_headless_task(task).unwrap();
    if matches!(response["status"].as_str(), Some("accepted" | "running")) {
        app.control_request(json!({"op": "operation", "request_id": req["request_id"]}))
            .0
    } else {
        response
    }
}

/// Give the command that is running `points`, then Enter: what picks in
/// the drawing area and the Enter key end in. (Not through the automation
/// channel, which gives no input to a command the user started in the
/// window — and a tool pressed is the user starting one.)
fn feed(app: &mut OpenCADStudio, points: &[[f64; 3]]) {
    use crate::command::StepInput;
    for [x, y, z] in points {
        assert!(running(app).is_some(), "a command waits for the point");
        let point = glam::DVec3::new(*x, *y, *z);
        let i = app.active_tab;
        app.tabs[i].last_cursor_world = point;
        let task = app.feed_command(StepInput::Point(point));
        app.drive_headless_task(task)
            .expect("the point is taken without a window");
    }
    let task = app.feed_command(StepInput::Enter);
    app.drive_headless_task(task)
        .expect("Enter is taken without a window");
}

/// Type `line` on the command line.
fn run(app: &mut OpenCADStudio, line: &str) {
    let task = app.dispatch_command(line);
    app.drive_headless_task(task)
        .expect("the command starts without a window");
}

/// The name of the command that is running.
fn running(app: &OpenCADStudio) -> Option<&'static str> {
    app.tabs[app.active_tab]
        .active_cmd
        .as_ref()
        .map(|command| command.name())
}

/// What the command line has said since entry `from`.
fn said_since(app: &OpenCADStudio, from: usize) -> Vec<String> {
    app.command_line.history[from..]
        .iter()
        .map(|entry| entry.text.clone())
        .collect()
}

/// What is on the drawing in front: every entity as it is, with its P&ID
/// record, in the drawing's order; and the topology table.
fn drawing(app: &OpenCADStudio) -> (Vec<(String, Option<PidAuthor>)>, Value) {
    let document = &app.tabs[app.active_tab].scene.document;
    let entities = document
        .entities()
        .map(|entity| {
            (
                format!("{entity:?}"),
                PidAuthor::load(document, entity.common().handle),
            )
        })
        .collect();
    let topology = serde_json::to_value(TopologyTable::load(document)).expect("a table");
    (entities, topology)
}

/// The block reference placed last.
fn last_symbol(app: &OpenCADStudio) -> document::Handle {
    app.tabs[app.active_tab]
        .scene
        .document
        .entities()
        .filter_map(|entity| match entity {
            document::EntityType::Insert(insert) => Some(insert.common.handle),
            _ => None,
        })
        .last()
        .expect("a symbol was placed")
}

/// The drawing in front.
fn doc(app: &OpenCADStudio) -> &document::Document {
    &app.tabs[app.active_tab].scene.document
}

fn select(app: &mut OpenCADStudio, handle: document::Handle) {
    let _ = app.automation_op(r#"{"op":"select","clear":true}"#);
    let selected = request(
        app,
        json!({"op": "select", "handles": [format!("{:X}", handle.value())]}),
    );
    assert_eq!(selected["ok"], true, "{selected}");
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
    Rectangle {
        x,
        y,
        width,
        height,
    }
}

// ── The layout ───────────────────────────────────────────────────────────

const PEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/docs/pid-platform/design/pid-studio-v2.pen"
);

/// The first node called `name` under `node`.
fn node_named<'a>(node: &'a Value, name: &str) -> Option<&'a Value> {
    if node["name"] == name {
        return Some(node);
    }
    node["children"]
        .as_array()?
        .iter()
        .find_map(|child| node_named(child, name))
}

/// The toolbar, the palette and the inspector have the design's sizes —
/// read from the `.pen` — and the window is divided by them.
#[test]
fn the_parts_of_the_editor_have_the_sizes_the_design_gives_them() {
    let text = std::fs::read_to_string(PEN).unwrap_or_else(|e| panic!("{PEN}: {e}"));
    let pen: Value = serde_json::from_str(&text).expect("the design is JSON");
    let content = &pen["children"]
        .as_array()
        .expect("top-level nodes")
        .iter()
        .find(|node| node["id"] == "v2E01")
        .expect("the editor's frame")["descendants"]["v2erCt"];
    let designed = |name: &str, side: &str| {
        node_named(content, name).unwrap_or_else(|| panic!("no {name}"))[side]
            .as_f64()
            .unwrap_or_else(|| panic!("{name} has no {side}")) as f32
    };
    assert_eq!(
        editor::TOOLBAR_HEIGHT,
        designed("Editor Top Strip", "height")
    );
    assert_eq!(editor::PALETTE_WIDTH, designed("Left Dock Drawer", "width"));
    assert_eq!(
        editor::INSPECTOR_WIDTH,
        designed("Editor Inspector", "width")
    );

    let _one = crate::headless_ui_lock();
    let app = launched(false);
    let parts = drawn(&app);
    assert_eq!(at(&parts, "toolbar"), rect(114., 74., 1486., 38.));
    assert_eq!(at(&parts, "palette"), rect(114., 112., 244., 862.));
    assert_eq!(at(&parts, "drawing"), rect(358., 112., 950., 862.));
    assert_eq!(at(&parts, "inspector"), rect(1308., 112., 292., 862.));
    // What the drawing measures by is its frame.
    assert_eq!(app.win_size, (950., 862.));
    // And the frame is all drawing: nothing of the general interface takes
    // room above it, below it or beside it.
    let area = parts[crate::app::view::VIEWPORT_CAPTURE_BOUNDS_ID];
    assert_eq!(area, at(&parts, "drawing"));
}

// ── The general interface's bars ─────────────────────────────────────────

/// What the general interface reports of its ribbon, its quick access bar,
/// its drawing tabs and its status bar is in a `--classic` window and not
/// in the module; the Properties pallet is docked there and not here.
#[test]
fn the_general_interfaces_bars_are_not_in_the_module() {
    let _one = crate::headless_ui_lock();
    let general = launched(true);
    assert_eq!(general.pid_shell.current(), None);
    assert_eq!(general.win_size, (WINDOW.width, WINDOW.height));
    let in_general = drawn(&general);
    let module = launched(false);
    let in_module = drawn(&module);

    let bars: Vec<&String> = in_general
        .keys()
        .filter(|id| {
            *id == crate::ui::ribbon::APP_MENU_ID
                || id.starts_with("QAT_")
                || id.starts_with("DOC_TAB:")
        })
        .collect();
    assert!(
        bars.iter().any(|id| *id == crate::ui::ribbon::APP_MENU_ID)
            && bars.iter().any(|id| id.starts_with("QAT_"))
            && bars.iter().any(|id| id.starts_with("DOC_TAB:")),
        "the general interface has its menu button, its quick access bar and its tabs: {bars:?}"
    );
    // Its status bar: whatever it reports along the window's foot.
    let foot: Vec<&String> = in_general
        .iter()
        .filter(|(_, bounds)| bounds.y >= WINDOW.height - 40.0 && bounds.height <= 40.0)
        .map(|(id, _)| id)
        .collect();
    assert!(!foot.is_empty(), "the general status bar reports its parts");
    for id in bars.iter().chain(&foot) {
        assert!(!in_module.contains_key(*id), "{id} is not in the module");
    }
    // The ribbon took the top of the general window; the module's drawing
    // starts right under its own tabs.
    let area = crate::app::view::VIEWPORT_CAPTURE_BOUNDS_ID;
    assert!(in_general[area].y > 100.0, "{:?}", in_general[area]);
    assert!(
        in_general[area].y + in_general[area].height < WINDOW.height - 10.0,
        "the general status bar is under the drawing: {:?}",
        in_general[area]
    );

    // The Properties pallet, wanted in both: drawn in the general window,
    // and not beside the module's own inspector.
    let (mut general, mut module) = (general, module);
    general.show_properties = true;
    module.show_properties = true;
    assert!(general.dock_panel_visible(PanelId::Properties));
    assert!(!module.dock_panel_visible(PanelId::Properties));
    // Nothing of the module is in the general window.
    assert!(
        !in_general
            .keys()
            .any(|id| id.starts_with(editor::BOUNDS_PREFIX)
                || id.starts_with(chrome::CHROME_BOUNDS_PREFIX)
                || id.starts_with(BOUNDS_PREFIX)),
        "{:?}",
        in_general.keys().collect::<Vec<_>>()
    );
}

/// The general interface's drawing tabs take no room between the docks of
/// the module either: a `--classic` window lays its docks out beside the
/// tab bar, over the height of the bar and the drawing, and the module lays
/// them out over the height of the drawing alone.
#[test]
fn the_general_drawing_tabs_take_no_room_between_the_docks_of_the_module() {
    let _one = crate::headless_ui_lock();
    let drawing = |app: &OpenCADStudio| {
        app.tabs[app.active_tab]
            .scene
            .selection
            .borrow()
            .view
            .vp_size
            .1
    };
    let tab_bar = crate::ui::style::kit_metrics::TAB_BAR_H;
    let general = launched(true);
    // The tabs are shown, and between the docks, as a launch leaves them.
    assert!(general.show_file_tabs && !general.file_tabs_above_docks);
    assert!(general.doc_tabs_in_center());
    assert_eq!(general.dock_workspace_size().1, drawing(&general) + tab_bar);
    let module = launched(false);
    // The same settings, and nothing of them between the docks.
    assert!(module.show_file_tabs && !module.file_tabs_above_docks);
    assert!(!module.doc_tabs_in_center());
    assert_eq!(module.dock_workspace_size().1, drawing(&module));
}

// ── The tools ────────────────────────────────────────────────────────────

/// Every tool the toolbar and the connector menu have.
fn tools(app: &OpenCADStudio) -> Vec<Tool> {
    let mut tools = vec![Tool::Pipe, Tool::Branch, Tool::Signal];
    tools.extend(
        editor::place_tools(app)
            .into_iter()
            .map(|(id, _)| Tool::Place(id)),
    );
    tools.extend(editor::CONNECTOR_KINDS.map(Tool::Connector));
    tools
}

/// The assembled window (with the labelled navigation and both side panels open) leaves 440px for the canvas.
#[test]
fn all_floating_tools_remain_clickable_inside_a_narrow_editor_canvas() {
    let _one = crate::headless_ui_lock();
    let mut app = launched(false);
    let window = Size::new(1090.0, 800.0);
    let _ = app.update(AppMessage::WindowResized(window.width, window.height));
    let before = drawing(&app);
    let parts = drawn_at(&app, window);
    let canvas = at(&parts, "drawing");
    assert!((400.0..465.0).contains(&canvas.width), "{canvas:?}");
    let inside = |bounds: Rectangle| {
        assert!(
            bounds.width > 10.0 && bounds.height > 10.0
                && bounds.x >= canvas.x - 0.5 && bounds.y >= canvas.y - 0.5
                && bounds.x + bounds.width <= canvas.x + canvas.width + 0.5
                && bounds.y + bounds.height <= canvas.y + canvas.height + 0.5,
            "full target {bounds:?} must fit inside {canvas:?}"
        );
        bounds.center()
    };

    for tool in std::iter::once(Tool::Select)
        .chain(tools(&app).into_iter().filter(|t| !matches!(t, Tool::Connector(_))))
    {
        let target = at(&parts, &format!("tool:{}", tool.key()));
        assert_eq!(
            told(&press_at(&app, window, inside(target))),
            [format!("PidShell(Editor(Tool({tool:?})))")]
        );
    }

    let head = at(&parts, "tool:connector");
    assert!(head.y > at(&parts, "tool:select").y, "the capsule should wrap");
    let toggle = press_at(&app, window, inside(head));
    assert_eq!(told(&toggle), ["PidShell(Editor(ConnectorMenu(true)))"]);
    for message in toggle {
        let _ = app.update(message);
    }
    let opened = drawn_at(&app, window);
    for kind in editor::CONNECTOR_KINDS {
        let tool = Tool::Connector(kind);
        let target = at(&opened, &format!("tool:{}", tool.key()));
        assert_eq!(
            told(&press_at(&app, window, inside(target))),
            [format!("PidShell(Editor(Tool({tool:?})))")]
        );
    }
    assert_eq!(drawing(&app), before, "layout and opening the menu do not edit the drawing");
}

/// Pressing a tool is typing its command: the same command is running
/// afterwards, and the command line has said the same.
#[test]
fn each_tool_starts_the_command_the_command_line_starts() {
    let _one = crate::headless_ui_lock();
    let lines: Vec<String> = tools(&launched(false))
        .iter()
        .map(|tool| tool.line().expect("a command"))
        .collect();
    assert_eq!(
        lines,
        [
            "PIDPIPE",
            "PIDPIPE run",
            "PIDPIPE signal",
            "PIDINSERT equipment",
            "PIDINSERT valve",
            "PIDINSERT instrument",
            "PIDCONNECTOR pipe_in",
            "PIDCONNECTOR pipe_out",
            "PIDCONNECTOR signal_in",
            "PIDCONNECTOR signal_out",
        ]
    );

    for tool in tools(&launched(false)) {
        let line = tool.line().expect("a command");
        let (mut pressed, mut typed) = (launched(false), launched(false));
        // A line for a run to go under and for a connector to sit on.
        for app in [&mut pressed, &mut typed] {
            run(app, "PIDPIPE");
            feed(app, &[[0.0, 0.0, 0.0], [200.0, 0.0, 0.0]]);
            run(app, "PIDPIPE signal");
            feed(app, &[[0.0, 100.0, 0.0], [200.0, 100.0, 0.0]]);
            assert_eq!(running(app), None);
        }
        let from = pressed.command_line.history.len();
        assert_eq!(typed.command_line.history.len(), from);

        if let Tool::Connector(_) = &tool {
            // The kinds are under the tool once it is pressed.
            let head = at(&drawn(&pressed), "tool:connector").center();
            assert_eq!(
                click(&mut pressed, head),
                ["PidShell(Editor(ConnectorMenu(true)))"]
            );
        }
        let button = at(&drawn(&pressed), &format!("tool:{}", tool.key())).center();
        let published = click(&mut pressed, button);
        assert_eq!(
            published,
            [format!("PidShell(Editor(Tool({tool:?})))")],
            "{line}"
        );
        let _ = typed.dispatch_command(&line);

        assert!(running(&pressed).is_some(), "{line} is running");
        assert_eq!(running(&pressed), running(&typed), "{line}");
        assert_eq!(
            said_since(&pressed, from),
            said_since(&typed, from),
            "{line}"
        );
        assert!(editor::tool_is_lit(&pressed, &tool), "{line} is lit");
        assert!(!editor::tool_is_lit(&pressed, &Tool::Select));
        assert!(!pressed.pid_shell.editor.connector_menu, "{line}");

        // 选择 ends it, as the Escape key does.
        let select = at(&drawn(&pressed), "tool:select").center();
        assert_eq!(
            click(&mut pressed, select),
            ["PidShell(Editor(Tool(Select)))"]
        );
        let _ = typed.update(AppMessage::CommandEscape);
        assert_eq!(running(&pressed), None);
        assert_eq!(
            said_since(&pressed, from),
            said_since(&typed, from),
            "{line}"
        );
        assert!(editor::tool_is_lit(&pressed, &Tool::Select));
        assert!(!editor::tool_is_lit(&pressed, &tool));
        assert_eq!(drawing(&pressed), drawing(&typed), "{line}");
    }
}

/// The rest of what the editor has to press, each against what it does.
#[test]
fn every_other_part_of_the_editor_that_can_be_pressed_does_what_it_says() {
    let _one = crate::headless_ui_lock();
    let mut app = launched(false);
    let parts = drawn(&app);

    // 保存 is QSAVE (not run here: an unnamed drawing asks for a file).
    assert_eq!(
        told(&press(&app, at(&parts, "save").center())),
        ["Command(\"QSAVE\")"]
    );
    // The three steps of the zoom control.
    for (step, line) in [
        ("zoom:out", "ZOOM OUT"),
        ("zoom:in", "ZOOM IN"),
        ("zoom:fit", "ZOOM EXTENTS"),
    ] {
        assert_eq!(
            told(&press(&app, at(&parts, step).center())),
            [format!("Command({line:?})")]
        );
    }
    assert_eq!(
        told(&press(&app, at(&parts, "export_dual").center())),
        ["PidShell(OpenExport(SingleTab(1)))"]
    );
    assert_eq!(
        told(&press(&app, at(&parts, "back_convert").center())),
        ["PidShell(SwitchWorkspace(Convert))"]
    );

    // Both new drawing entry points go through the same template confirmation.
    assert_eq!(
        told(&press(&app, at(&parts, "open").center())),
        ["OpenFile"]
    );
    let first = app.tabs[app.active_tab].id;
    assert_eq!(
        click(&mut app, at(&parts, "new").center()),
        ["PidShell(Editor(OpenTemplateModal))"]
    );
    assert_eq!(app.tabs[app.active_tab].id, first);
    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::ConfirmCreateFromTemplate,
    )));
    let second = app.tabs[app.active_tab].id;
    assert_ne!(second, first, "the new drawing is in front");

    // A tab brings its drawing forward; its cross closes it.
    let parts = drawn(&app);
    let index = app
        .tabs
        .iter()
        .position(|tab| tab.id == first)
        .expect("the first drawing");
    assert_eq!(
        click(&mut app, at(&parts, &format!("tab:{first}")).center()),
        [format!("TabSwitch({index})")]
    );
    assert_eq!(app.tabs[app.active_tab].id, first);
    assert_eq!(
        told(&press(
            &app,
            at(&parts, &format!("tab-close:{second}")).center()
        )),
        [format!("TabClose({second})")]
    );
    // The general interface's Start tab is not one of them.
    assert!(app.tabs.iter().any(|tab| tab.is_start));
    let tabs: Vec<&String> = parts
        .keys()
        .filter(|id| id.starts_with(&editor::part("tab:")))
        .collect();
    assert_eq!(tabs.len(), 2, "{tabs:?}");

    // The switch of the command line (hidden by default in P&ID shell).
    assert!(app.command_line_hidden);
    assert_eq!(
        click(&mut app, at(&parts, "command-line").center()),
        ["Command(\"COMMANDLINETOGGLE\")"]
    );
    assert!(!app.command_line_hidden);
    let switch = at(&drawn(&app), "command-line").center();
    let _ = click(&mut app, switch);
    assert!(app.command_line_hidden);

    // A square of the palette starts placing its symbol, as the docked
    // palette's cell does (what is placed is compared with the command
    // line's in the test of the line, the symbol and the connector).
    let block = "PID_SYM_equipment_pump";
    let square = at(&drawn(&app), &format!("symbol:{block}")).center();
    assert_eq!(
        click(&mut app, square),
        [format!("PidShell(Editor(Symbol({block:?})))")]
    );
    assert_eq!(running(&app), Some("PIDINSERT"));
    assert!(editor::symbol_is_lit(&app, block));
    assert!(!editor::symbol_is_lit(&app, "PID_SYM_equipment_vessel"));
    // Every symbol of the library has its square, and no other does.
    let squares: Vec<String> = drawn(&app)
        .keys()
        .filter_map(|id| id.strip_prefix(&editor::part("symbol:")).map(str::to_owned))
        .collect();
    let mut library = app.pid_symbols.block_names();
    library.sort();
    assert_eq!(squares, library);
}

// ── A line, a symbol, a connector ────────────────────────────────────────

/// A pipe line, a symbol and a connector made from the editor — the tool,
/// the palette's square and the connector menu pressed — are, object for
/// object and record for record, what the same three typed on the command
/// line are.
#[test]
fn a_line_a_symbol_and_a_connector_from_the_editor_are_what_the_command_line_makes() {
    let _one = crate::headless_ui_lock();
    let (mut pressed, mut typed) = (launched(false), launched(false));

    // A pipe line.
    let tool = at(&drawn(&pressed), "tool:pipe").center();
    let _ = click(&mut pressed, tool);
    run(&mut typed, "PIDPIPE");
    for app in [&mut pressed, &mut typed] {
        feed(app, &[[0.0, 0.0, 0.0], [200.0, 0.0, 0.0]]);
    }
    // A symbol.
    let block = "PID_SYM_equipment_vessel";
    let square = at(&drawn(&pressed), &format!("symbol:{block}")).center();
    let _ = click(&mut pressed, square);
    run(&mut typed, &format!("PIDINSERT {block}"));
    for app in [&mut pressed, &mut typed] {
        feed(app, &[[80.0, 150.0, 0.0]]);
    }
    // A connector on the line.
    let head = at(&drawn(&pressed), "tool:connector").center();
    let _ = click(&mut pressed, head);
    let kind = Tool::Connector(ConnectorKind::PipeOut);
    let item = at(&drawn(&pressed), &format!("tool:{}", kind.key())).center();
    assert_eq!(
        click(&mut pressed, item),
        [format!("PidShell(Editor(Tool({kind:?})))")]
    );
    run(&mut typed, "PIDCONNECTOR pipe_out");
    for app in [&mut pressed, &mut typed] {
        feed(app, &[[80.0, 0.0, 0.0]]);
        assert_eq!(running(app), None);
    }

    let (entities, topology) = drawing(&pressed);
    assert_eq!((entities.clone(), topology.clone()), drawing(&typed));
    // And the three are there.
    let types: Vec<&str> = entities
        .iter()
        .filter_map(|(_, author)| author.as_ref().map(|author| author.type_code.as_str()))
        .collect();
    assert!(types.contains(&"PIPE_LINE"), "{types:?}");
    assert!(types.contains(&"EQUIPMENT"), "{types:?}");
    assert_eq!(topology["pipe_lines"].as_array().map(Vec::len), Some(1));
    assert_eq!(topology["connectors"].as_array().map(Vec::len), Some(1));
    assert_eq!(topology["connectors"][0]["kind"], "pipe_out");
}

/// Drive the real card widget with a cursor and a button press/release. The
/// deliberately asymmetric symbols are invented and use no customer data.
#[cfg(debug_assertions)]
#[test]
fn editor_palette_click_194_finds_the_right_variant_and_joins_both_ports() {
    use crate::pid::symbols::SymbolLibrary;

    let _one = crate::headless_ui_lock();
    let cases = [
        ("G2", 0, "2\"", "二型"),
        ("G2", 270, "3/4\"", "二型"),
        ("G1", 0, "1/2\"", "一型"),
        ("G1", 180, "1/2\"", "一型"),
        ("G1", 270, "3/4\"", "一型"),
    ];
    let mut symbols = Vec::new();
    let mut types = Vec::new();
    let mut profiles = Vec::new();
    for (family, angle, nps, label) in cases {
        let id = format!("globe_{}_{angle}", family.to_ascii_lowercase());
        let block = format!("PID_SYM_valve_{id}");
        symbols.push(json!({
            "id": id, "label":format!("合成截止阀{label} · {angle}° {nps}"),
            "geometry":[{"kind":"line", "from":[-1,0], "to":[4,0]}],
            "ports":[
                {"name":"P1","at":[-1,0],"type":"equal","direction":"bidir"},
                {"name":"P2","at":[4,0],"type":"equal","direction":"bidir"}
            ]
        }));
        types.push(json!({"symbol":block,"types":["VALVE"]}));
        profiles.push(json!({
            "block":block, "family":family, "angle_deg":angle, "nominal":nps, "span_mm":5
        }));
    }
    let lib = json!({
        "standard":"QA194_SYNTHETIC_ONLY",
        "categories":[{"id":"valve","label":"阀门","symbols":symbols}],
        "symbol_type_map":types, "inline_mm":profiles
    });
    let library = SymbolLibrary::load(&lib.to_string()).unwrap();
    let mut app = launched(false);
    app.pid_symbols = library.clone();
    let cards = |app: &OpenCADStudio| {
        drawn(app)
            .into_iter()
            .filter_map(|(id, bounds)| {
                Some((
                    id.strip_prefix(&editor::part("symbol:"))?.to_owned(),
                    bounds,
                ))
            })
            .collect::<BTreeMap<_, _>>()
    };
    assert_eq!(cards(&app).len(), 5);
    let _ = editor::update(
        &mut app,
        editor::Message::SelectSymbolCategory(Some("valve".to_owned())),
    );
    for (query, count) in [
        ("Globe Valve Type 2", 2),
        ("  gLoBe VaLvE TyPe 1  ", 3),
        ("截止阀二型", 2),
        ("截止阀一型", 3),
        ("阀门", 5),
        ("G2", 2),
        ("不存在的规格", 0),
    ] {
        let _ = editor::update(&mut app, editor::Message::SymbolQueryChanged(query.into()));
        assert_eq!(cards(&app).len(), count, "{query}");
    }
    for (family, angle, nps, _) in cases {
        let mut app = launched(false);
        app.pid_symbols = library.clone();
        run(&mut app, "SETVAR INSUNITS 4");
        run(&mut app, "PIDPIPE");
        feed(&mut app, &[[0., 0., 0.], [10., 0., 0.]]);
        run(&mut app, "PIDPIPE run");
        let host = if angle == 270 {
            [[40., 0., 0.], [40., 100., 0.]]
        } else {
            [[0., 30., 0.], [100., 30., 0.]]
        };
        feed(&mut app, &host);
        run(&mut app, &format!("PIDSETPROP L-1001-01 公称直径 {nps}"));
        let before = drawing(&app).1;
        assert_eq!(before["pipe_runs"][0]["props"]["公称直径"], nps);
        let id = format!("globe_{}_{angle}", family.to_ascii_lowercase());
        let block = format!("PID_SYM_valve_{id}");
        let _ = editor::update(
            &mut app,
            editor::Message::SymbolQueryChanged(format!("{family} {angle}°")),
        );
        let found = cards(&app);
        assert_eq!(found.len(), 1, "{family} {angle}");
        let place = found[&block].center();
        let messages = click(&mut app, place);
        assert_eq!(running(&app), Some("PIDFITTING"), "{messages:?}");
        assert!(editor::symbol_is_lit(&app, &block), "active card {block}");
        assert!(editor::tool_is_lit(&app, &Tool::Place("valve".into())));
        feed(&mut app, &[[40., 30., 0.]]);
        assert!(!editor::symbol_is_lit(&app, &block));
        let table = drawing(&app).1;
        let fits = table["fittings"].as_array().unwrap();
        assert_eq!(fits.len(), 1, "{family} {angle}: {table}");
        let fit = &fits[0];
        assert_eq!(fit["fitting_type"], id);
        assert_eq!(fit["run_tag"], table["pipe_runs"][0]["tag"]);
        assert_ne!(fit["ports"]["P1"], fit["ports"]["P2"]);
        let segments = table["pipe_segments"].as_array().unwrap();
        assert_eq!(segments.len(), 2);
        let points = match angle {
            0 => [[39., 30.], [44., 30.]],
            180 => [[41., 30.], [36., 30.]],
            270 => [[40., 31.], [40., 26.]],
            _ => unreachable!(),
        };
        for (name, point) in ["P1", "P2"].into_iter().zip(points) {
            let segment = segments
                .iter()
                .find(|s| s["handle"] == fit["ports"][name])
                .unwrap();
            let peer = format!("{}:{name}", fit["handle"].as_str().unwrap());
            assert_eq!(segment["run_tag"], fit["run_tag"]);
            assert!(["start", "end"].iter().any(|&end| {
                segment[end]["point"] == json!(point) && segment[end]["peer"] == peer
            }));
        }
        run(&mut app, "UNDO");
        assert_eq!(drawing(&app).1, before);
    }
}

/// Optional private acceptance. The caller supplies a palette independently
/// reconstructed from a matching source archive. No native asset goes into Git.
#[test]
#[ignore = "requires a locally verified QA194_NATIVE_PALETTE"]
fn native_palette_194_click_and_edit() {
    use crate::pid::symbols::SymbolLibrary;

    let _one = crate::headless_ui_lock();
    let path = std::env::var_os("QA194_NATIVE_PALETTE").expect("private palette required");
    let raw = std::fs::read_to_string(path).unwrap();
    let lib = SymbolLibrary::load(&raw).unwrap();
    let data: Value = serde_json::from_str(&raw).unwrap();
    let data = data.get("reviewed").unwrap_or(&data);
    assert_eq!(data["standard"], "ANSI_SI_REVIEWED");
    let cases = data["inline_mm"].as_array().unwrap();
    assert!(matches!(cases.len(), 1 | 5));
    assert_eq!(cases[0]["family"], "G2");
    assert_eq!(cases[0]["angle_deg"], 0);
    for case in cases {
        let mut app = launched(false);
        app.pid_symbols = lib.clone();
        let block = case["block"].as_str().unwrap();
        let angle = case["angle_deg"].as_i64().unwrap();
        let family = case["family"].as_str().unwrap();
        let nominal = case["nominal"].as_str().unwrap();
        let number = family.strip_prefix('G').unwrap();
        let chinese = if family == "G2" {
            "截止阀二型"
        } else {
            "截止阀一型"
        };
        let mut symbol_name = String::from("symbol:");
        symbol_name.push_str(block);
        run(&mut app, "SETVAR INSUNITS 4");
        run(&mut app, "PIDPIPE");
        feed(&mut app, &[[0., 0., 0.], [10., 0., 0.]]);
        run(&mut app, "PIDPIPE run");
        let host = if angle == 270 {
            [[40., 0., 0.], [40., 100., 0.]]
        } else {
            [[0., 30., 0.], [100., 30., 0.]]
        };
        feed(&mut app, &host);
        run(
            &mut app,
            &format!("PIDSETPROP L-1001-01 公称直径 {nominal}"),
        );
        let before = drawing(&app).1;
        assert_eq!(before["pipe_runs"][0]["props"]["公称直径"], nominal);
        let _ = editor::update(
            &mut app,
            editor::Message::SelectSymbolCategory(Some("valve".to_owned())),
        );
        for term in [
            chinese.to_owned(),
            format!("Globe Valve Type {number}"),
            format!("{family} {angle}°"),
        ] {
            let _ = editor::update(&mut app, editor::Message::SymbolQueryChanged(term));
            assert!(at(&drawn(&app), &symbol_name).width > 0.);
        }
        let bounds = drawn(&app);
        let rect = at(&bounds, &symbol_name);
        assert_eq!(
            bounds
                .keys()
                .filter(|k| k.starts_with("PID_EDITOR:symbol:"))
                .count(),
            1
        );
        let messages = click(&mut app, rect.center());
        assert_eq!(running(&app), Some("PIDFITTING"), "{messages:?}");
        assert!(editor::symbol_is_lit(&app, block));
        feed(&mut app, &[[40., 30., 0.]]);
        assert!(!editor::symbol_is_lit(&app, block));
        let table = drawing(&app).1;
        let fit = &table["fittings"][0];
        assert_eq!(table["fittings"].as_array().unwrap().len(), 1);
        assert_eq!(
            fit["fitting_type"],
            block.strip_prefix("PID_SYM_valve_").unwrap()
        );
        let segments = table["pipe_segments"].as_array().unwrap();
        assert_eq!(segments.len(), 2);
        assert_eq!(fit["run_tag"], table["pipe_runs"][0]["tag"]);
        let handle = last_symbol(&app);
        let document = doc(&app);
        let document::EntityType::Insert(insert) = document.get_entity(handle).unwrap() else {
            panic!("expected a valve");
        };
        assert_eq!(insert.block_name, block);
        assert!((insert.rotation.to_degrees() - angle as f64).abs() < 1e-8);
        let placed = crate::pid::symbols::placed_ports(document, insert);
        assert_eq!(placed.len(), 2);
        let mut seen = std::collections::HashSet::new();
        for (index, (x, y)) in placed.into_iter().enumerate() {
            let name = format!("连接点{}", index + 1);
            let segment = fit["ports"][&name].as_str().unwrap();
            assert!(seen.insert(segment));
            let host = segments.iter().find(|s| s["handle"] == segment).unwrap();
            let end = if (index == 0) == (angle == 0) {
                "end"
            } else {
                "start"
            };
            assert_eq!(host["run_tag"], fit["run_tag"]);
            assert_eq!(
                host[end]["peer"],
                format!("{}:{name}", fit["handle"].as_str().unwrap())
            );
            assert!((host[end]["point"][0].as_f64().unwrap() - x).abs() < 1e-8);
            assert!((host[end]["point"][1].as_f64().unwrap() - y).abs() < 1e-8);
        }
        select(&mut app, handle);
        assert!(matches!(editor::inspected(&app), Inspected::Object(_)));
        run(&mut app, "UNDO");
        assert_eq!(drawing(&app).1, before);
        run(&mut app, "REDO");
        assert_eq!(drawing(&app).1, table);
        if let Some(dir) = std::env::var_os("QA194_CLICK_OUTPUT") {
            let dir = std::path::PathBuf::from(dir).canonicalize().unwrap();
            assert!(dir.is_dir());
            assert!(!dir.starts_with(env!("CARGO_MANIFEST_DIR")));
            #[cfg(windows)]
            assert_ne!(
                dir.to_string_lossy()
                    .trim_start_matches(r"\\?\")
                    .get(..2)
                    .unwrap()
                    .to_ascii_uppercase(),
                "C:"
            );
            let dest = dir.join(format!("{family}-{angle}.dwg"));
            assert!(!dest.exists());
            let reply = request(&mut app, json!({"op":"save", "path":dest}));
            assert_eq!(reply["ok"], true, "{reply}");
            assert!(dest.is_file());
        }
        eprintln!("verified native card {family}-{angle} search, press, both ends, inspect, undo and redo");
    }
}

// ── The inspector ────────────────────────────────────────────────────────

/// The inspector shows the selected object as its records have it, and a
/// value typed in it lands in the record — the same record `PIDSETPROP`
/// leaves.
#[test]
fn the_inspector_shows_the_selected_objects_record_and_writes_to_it() {
    let _one = crate::headless_ui_lock();
    let (mut edited, mut typed) = (launched(false), launched(false));
    assert_eq!(editor::inspected(&edited), Inspected::Nothing);
    assert!(says(&edited, "没有选中对象"));

    for app in [&mut edited, &mut typed] {
        run(app, "PIDINSERT vessel");
        feed(app, &[[80.0, 150.0, 0.0]]);
        let handle = last_symbol(app);
        select(app, handle);
    }
    let handle = last_symbol(&edited);
    let author = PidAuthor::load(doc(&edited), handle).expect("a record");
    let Inspected::Object(object) = editor::inspected(&edited) else {
        panic!("one P&ID object is selected");
    };
    assert_eq!(object.handle, handle);
    assert_eq!(object.tag, author.tag);
    assert_eq!(object.type_code, author.type_code);
    assert_eq!(object.symbol.as_deref(), Some("容器"));
    let Some(document::EntityType::Insert(insert)) = doc(&edited).get_entity(handle) else {
        panic!("the symbol is a block reference");
    };
    assert_eq!(
        object.placement,
        Some((insert.x_scale(), insert.rotation.to_degrees()))
    );
    assert_eq!(object.ports, None, "not a fitting");
    // The fields of its kind, each with what the record has: nothing yet.
    let keys: Vec<&str> = object.fields.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, ["名称", "描述", "设计压力", "设计温度", "操作压力"]);
    assert!(object.fields.iter().all(|(_, value)| value.is_empty()));
    // It is on the screen: the tag, the type and each field's row.
    assert!(!author.tag.is_empty() && says(&edited, &author.tag));
    assert!(says(&edited, "EQUIPMENT / 容器"));
    let parts = drawn(&edited);
    for row in ["pid_tag", "pid_props_名称", "pid_props_设计压力"] {
        let _ = at(&parts, &format!("field:{row}"));
    }

    // A value typed into a row and entered.
    let send = |app: &mut OpenCADStudio, message: editor::Message| {
        let _ = app.update(AppMessage::PidShell(Message::Editor(message)));
    };
    send(
        &mut edited,
        editor::Message::FieldInput {
            handle,
            field: "pid_props_设计压力".to_owned(),
            text: "1.6MPa".to_owned(),
        },
    );
    // Typed, not entered: the record is as it was.
    assert_eq!(
        PidAuthor::load(doc(&edited), handle).expect("a record"),
        author
    );
    send(&mut edited, editor::Message::FieldSubmit);
    let _ = typed.dispatch_command("PIDSETPROP 设计压力 1.6MPa");
    let after = PidAuthor::load(doc(&edited), handle).expect("a record");
    assert_ne!(after, author);
    assert_eq!(
        after,
        PidAuthor::load(doc(&typed), last_symbol(&typed)).expect("a record"),
        "the record PIDSETPROP leaves"
    );
    let Inspected::Object(object) = editor::inspected(&edited) else {
        panic!("still selected");
    };
    assert!(
        object
            .fields
            .contains(&("设计压力".to_owned(), "1.6MPa".to_owned())),
        "{:?}",
        object.fields
    );

    // The tag.
    send(
        &mut edited,
        editor::Message::FieldInput {
            handle,
            field: "pid_tag".to_owned(),
            text: "V-9001".to_owned(),
        },
    );
    send(&mut edited, editor::Message::FieldSubmit);
    let retagged = PidAuthor::load(doc(&edited), handle).expect("a record");
    assert_eq!(retagged.tag, "V-9001");
    assert_eq!(retagged.tag_source, "manual");
    assert!(matches!(
        editor::inspected(&edited),
        Inspected::Object(object) if object.tag == "V-9001"
    ));

    // A session that may not write: the row takes nothing, and says so.
    edited.collab.readonly = true;
    let before = edited.command_line.history.len();
    send(
        &mut edited,
        editor::Message::FieldInput {
            handle,
            field: "pid_tag".to_owned(),
            text: "V-9002".to_owned(),
        },
    );
    send(&mut edited, editor::Message::FieldSubmit);
    assert_eq!(
        PidAuthor::load(doc(&edited), handle).expect("a record"),
        retagged
    );
    assert!(
        !said_since(&edited, before).is_empty(),
        "the refusal is said"
    );
    assert!(
        !drawn(&edited).contains_key(&editor::part("field:pid_tag")),
        "and the rows are not typed in"
    );
}

/// What the inspector says of a pipe line, of an object that is not a P&ID
/// object, and of several.
#[test]
fn the_inspector_says_what_kind_of_thing_is_selected() {
    let mut app = launched(false);
    run(&mut app, "PIDPIPE");
    feed(&mut app, &[[0.0, 0.0, 0.0], [200.0, 0.0, 0.0]]);
    run(&mut app, "LINE");
    feed(&mut app, &[[0.0, 50.0, 0.0], [10.0, 60.0, 0.0]]);
    let handles: Vec<(document::Handle, bool)> = app.tabs[app.active_tab]
        .scene
        .document
        .entities()
        .map(|entity| {
            let handle = entity.common().handle;
            let document = &app.tabs[app.active_tab].scene.document;
            (handle, PidAuthor::load(document, handle).is_some())
        })
        .collect();
    let plain = handles
        .iter()
        .find(|(_, authored)| !authored)
        .expect("the plain line")
        .0;
    select(&mut app, plain);
    assert!(
        matches!(editor::inspected(&app), Inspected::Plain(kind) if !kind.is_empty()),
        "{:?}",
        editor::inspected(&app)
    );

    let line = handles
        .iter()
        .map(|(handle, _)| *handle)
        .find(|handle| {
            let document = &app.tabs[app.active_tab].scene.document;
            PidAuthor::load(document, *handle).is_some_and(|author| author.type_code == "PIPE_LINE")
        })
        .expect("the pipe line");
    select(&mut app, line);
    let Inspected::Object(object) = editor::inspected(&app) else {
        panic!("the pipe line is a P&ID object");
    };
    let keys: Vec<&str> = object.fields.iter().map(|(key, _)| key.as_str()).collect();
    assert!(
        crate::pid::propagate::LINE_FIELDS
            .iter()
            .all(|field| keys.contains(field)),
        "a line has the five line fields: {keys:?}"
    );
    assert_eq!(object.placement, None, "not a block reference");

    let _ = app.automation_op(r#"{"op":"select","clear":true}"#);
    let both = request(
        &mut app,
        json!({"op": "select", "handles": [
            format!("{:X}", plain.value()),
            format!("{:X}", line.value()),
        ]}),
    );
    assert_eq!(both["ok"], true, "{both}");
    assert_eq!(editor::inspected(&app), Inspected::Several(2));
}

// ── The inspector, of what a `.pid` import placed ────────────────────────

/// The module with `sheet` -- a drawing as a `.pid` import leaves one -- in
/// front, in place of the blank drawing a launch opens.
fn with_sheet(sheet: document::Document) -> OpenCADStudio {
    let mut app = launched(false);
    assert!(editor::has_drawing(&app), "a launch opens a drawing");
    put_in_front(&mut app, sheet);
    app
}

/// Every text the inspector shows, in the order it lays them out.
fn inspector_says(app: &OpenCADStudio) -> Vec<String> {
    use iced_test::core::widget::{self, Operation};
    use iced_test::runtime::user_interface::{Cache, UserInterface};

    /// The texts whose middle is inside a rectangle of the window.
    struct Texts {
        within: Rectangle,
        found: Vec<String>,
    }
    impl Operation for Texts {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn text(&mut self, _id: Option<&widget::Id>, bounds: Rectangle, text: &str) {
            if self.within.contains(bounds.center()) {
                self.found.push(text.to_owned());
            }
        }
    }

    let mut texts = Texts {
        within: at(&drawn(app), "inspector"),
        found: Vec::new(),
    };
    let mut renderer = headless();
    let mut ui = UserInterface::build(app.view_main(), WINDOW, Cache::default(), &mut renderer);
    ui.operate(&renderer, &mut texts);
    assert_eq!(
        texts.found.get(..2),
        Some(["对象属性".to_owned(), "最近操作".to_owned()].as_slice()),
        "inspector top tabs are rendered: {:?}",
        texts.found
    );
    texts.found[2..].to_vec()
}

/// The rows of the inspector that can be typed in, by the ids they report
/// their rectangles under.
fn typed_rows(app: &OpenCADStudio) -> Vec<String> {
    let rows = editor::part("field:");
    drawn(app)
        .into_keys()
        .filter(|id| id.starts_with(&rows))
        .collect()
}

/// What the inspector shows of the imported symbol that is selected.
fn symbol_shown(app: &OpenCADStudio) -> ImportedSymbol {
    match editor::inspected(app) {
        Inspected::Symbol(symbol) => symbol,
        other => panic!("an imported symbol is selected: {other:?}"),
    }
}

fn owned(read: &[&str]) -> Vec<String> {
    read.iter().map(|text| (*text).to_owned()).collect()
}

/// Selected, a symbol a `.pid` import placed is shown by what its drawing
/// file says it is (plan 2026-11-20-pid-symbol-identity, SI-4; SPEC §4.6)
/// and no longer as an entity that is no P&ID object: its tag in the
/// title's place, the class its item is published as by the inspector's
/// name for it, the name of its symbol, where the tag came from, and what
/// its labels read, in the order the sheet files them. A symbol the file
/// gives no name says so in the title's place and has no row for where a
/// tag came from. None of it can be typed over.
#[test]
fn the_inspector_shows_what_the_drawing_file_says_an_imported_symbol_is() {
    let _one = crate::headless_ui_lock();
    let mut app = with_sheet(crate::io::pid::sheet_of_a_tagged_valve_and_its_labels());
    let tagged = reference(&app, VALVE, (100.0, 100.0));
    let untagged = reference(&app, VALVE, (170.0, 100.0));

    select(&mut app, tagged);
    assert_eq!(
        editor::inspected(&app),
        Inspected::Symbol(ImportedSymbol {
            handle: tagged,
            tag: Some("GV-101".to_owned()),
            kind: "管道元件".to_owned(),
            symbol: Some("Ball Valve".to_owned()),
            tag_source: Some("图纸文件".to_owned()),
            name_in_file: None,
            labels: owned(&["GV-101", "DN50", "PN16", "CS"]),
        })
    );
    assert_eq!(
        inspector_says(&app),
        [
            "GV-101",
            "类型",
            "管道元件",
            "符号",
            "Ball Valve",
            "位号来源",
            "图纸文件",
            "标注",
            "4 条",
            "GV-101",
            "DN50",
            "PN16",
            "CS",
        ]
    );
    assert_eq!(typed_rows(&app), owned(&[]), "none of it is typed over");

    select(&mut app, untagged);
    assert_eq!(
        editor::inspected(&app),
        Inspected::Symbol(ImportedSymbol {
            handle: untagged,
            tag: None,
            kind: "管道元件".to_owned(),
            symbol: Some("Ball Valve".to_owned()),
            tag_source: None,
            name_in_file: None,
            labels: owned(&["DN80"]),
        })
    );
    assert_eq!(
        inspector_says(&app),
        [
            "（没有位号）",
            "类型",
            "管道元件",
            "符号",
            "Ball Valve",
            "标注",
            "1 条",
            "DN80",
        ]
    );
    assert_eq!(typed_rows(&app), owned(&[]));
}

/// A symbol the drawing file says less of is shown by what the file does
/// say (SPEC §4.6). One whose item is published as no class is shown by
/// the kind SmartPlant holds the item as; one the file states no item for
/// says that the drawing does not say what it is; and a class the inspector
/// has no name of its own for is shown as it is written. A symbol no label
/// hangs on counts none. The labels of such symbols name them by what they
/// do state.
#[test]
fn the_inspector_shows_a_symbol_the_file_says_less_of_by_what_it_does_say() {
    let _one = crate::headless_ui_lock();
    let mut app = with_sheet(crate::io::pid::sheet_of_symbols_the_file_says_less_of());
    let connector = reference(&app, VALVE, (100.0, 100.0));
    let unstated = reference(&app, VALVE, (170.0, 100.0));
    let branch = reference(&app, VALVE, (100.0, 160.0));

    select(&mut app, connector);
    assert_eq!(
        editor::inspected(&app),
        Inspected::Symbol(ImportedSymbol {
            handle: connector,
            tag: None,
            kind: "OPC".to_owned(),
            symbol: Some("Ball Valve".to_owned()),
            tag_source: None,
            name_in_file: None,
            labels: owned(&["TO UNIT 2"]),
        })
    );
    assert_eq!(
        inspector_says(&app),
        [
            "（没有位号）",
            "类型",
            "OPC",
            "符号",
            "Ball Valve",
            "标注",
            "1 条",
            "TO UNIT 2",
        ]
    );

    select(&mut app, unstated);
    assert_eq!(
        editor::inspected(&app),
        Inspected::Symbol(ImportedSymbol {
            handle: unstated,
            tag: None,
            kind: "图纸里没有写".to_owned(),
            symbol: Some("Ball Valve".to_owned()),
            tag_source: None,
            name_in_file: None,
            labels: owned(&["SPARE"]),
        })
    );
    assert_eq!(
        inspector_says(&app),
        [
            "（没有位号）",
            "类型",
            "图纸里没有写",
            "符号",
            "Ball Valve",
            "标注",
            "1 条",
            "SPARE",
        ]
    );

    select(&mut app, branch);
    assert_eq!(
        editor::inspected(&app),
        Inspected::Symbol(ImportedSymbol {
            handle: branch,
            tag: Some("ZZ-9".to_owned()),
            kind: "PIDBranchPoint".to_owned(),
            symbol: Some("Ball Valve".to_owned()),
            tag_source: Some("图纸文件".to_owned()),
            name_in_file: None,
            labels: Vec::new(),
        })
    );
    assert_eq!(
        inspector_says(&app),
        [
            "ZZ-9",
            "类型",
            "PIDBranchPoint",
            "符号",
            "Ball Valve",
            "位号来源",
            "图纸文件",
            "标注",
            "0 条",
        ]
    );

    for (lettering, hangs_on) in [
        ("TO UNIT 2", "属于 OPC · Ball Valve"),
        ("SPARE", "属于 Ball Valve"),
    ] {
        let text = lettered(&app, lettering);
        select(&mut app, text);
        assert_eq!(
            editor::inspected(&app),
            Inspected::Label(ImportedLabel {
                handle: text,
                text: lettering.to_owned(),
                of: hangs_on.to_owned(),
            })
        );
    }
}

/// Where a tag came from is said for each source a record can mark (SPEC
/// §4.6): the plant database of a backup, beside the drawing file's own
/// name for the item where the record keeps it; a published `_Data.xml`,
/// which a record marks with no source; and a source this version does not
/// know, as it is written. The records are restated here: no import gives
/// a tag from a database yet. And of a symbol's labels six are listed,
/// each without the blanks around it, and the rest are counted; selected,
/// such a text reads without its blanks too.
#[test]
fn the_inspector_says_where_a_tag_came_from_and_lists_six_labels() {
    let _one = crate::headless_ui_lock();
    let mut app = with_sheet(crate::io::pid::sheet_of_a_tagged_valve_and_its_labels());
    let valve = reference(&app, VALVE, (100.0, 100.0));
    // The tag, where it came from and the name the file has, once the
    // valve is selected anew.
    let tagged = |app: &mut OpenCADStudio, pairs: &[(&str, &str)]| {
        restate(app, valve, pairs);
        select(app, valve);
        let shown = symbol_shown(app);
        (shown.tag, shown.tag_source, shown.name_in_file)
    };
    let some = |text: &str| Some(text.to_owned());

    assert_eq!(
        tagged(
            &mut app,
            &[
                ("label", "GV-101A"),
                ("tag_source", "database"),
                ("label_in_file", "GV-101"),
            ]
        ),
        (some("GV-101A"), some("备份数据库"), some("GV-101"))
    );
    assert_eq!(
        inspector_says(&app),
        [
            "GV-101A",
            "类型",
            "管道元件",
            "符号",
            "Ball Valve",
            "位号来源",
            "备份数据库",
            "图纸文件里的名字",
            "GV-101",
            "标注",
            "4 条",
            "GV-101",
            "DN50",
            "PN16",
            "CS",
        ]
    );
    assert_eq!(
        tagged(&mut app, &[("tag_source", ""), ("label_in_file", "")]),
        (some("GV-101A"), some("_Data.xml"), None)
    );
    assert_eq!(
        tagged(&mut app, &[("tag_source", "survey")]),
        (some("GV-101A"), some("survey"), None)
    );

    // One of its labels lettered with blanks around it.
    let blanked = lettered(&app, "PN16");
    let i = app.active_tab;
    match app.tabs[i].scene.document.get_entity_mut(blanked) {
        Some(document::EntityType::Text(text)) => text.value = "  PN16 ".to_owned(),
        other => panic!("a text: {other:?}"),
    }
    // More texts of the sheet hung on the valve: its labels then, and what
    // the inspector's block of them says.
    let hang = |app: &mut OpenCADStudio, letterings: &[&str]| {
        for lettering in letterings {
            let text = lettered(app, lettering);
            restate(app, text, &[("label_of", "612"), ("label_on", "symbol")]);
        }
        select(app, valve);
        let says = inspector_says(app);
        let from = says
            .iter()
            .position(|text| text == "标注")
            .expect("the block of its labels");
        (symbol_shown(app).labels, says[from..].to_vec())
    };
    // Two more make six, and all six are listed.
    let six = ["GV-101", "DN50", "PN16", "CS", "DN80", "P-1001-50-CS"];
    let (labels, block) = hang(&mut app, &["DN80", "P-1001-50-CS"]);
    assert_eq!(labels, six);
    assert_eq!(block[..2], ["标注", "6 条"]);
    assert_eq!(block[2..], six);
    // Two more make eight: six are listed and the rest are counted.
    let (labels, block) = hang(&mut app, &["DWG-0201", "NOTE 4"]);
    assert_eq!(labels[..6], six);
    assert_eq!(labels[6..], ["DWG-0201", "NOTE 4"]);
    assert_eq!(block[..2], ["标注", "8 条"]);
    assert_eq!(block[2..8], six);
    assert_eq!(block[8..], ["另有 2 条"]);

    // Selected, the text itself reads without its blanks too.
    select(&mut app, blanked);
    assert_eq!(
        editor::inspected(&app),
        Inspected::Label(ImportedLabel {
            handle: blanked,
            text: "PN16".to_owned(),
            of: "属于 GV-101A".to_owned(),
        })
    );
}

/// Selected, a text a `.pid` import placed as the lettering of a label is
/// shown by what it reads and what its label hangs on (SPEC §4.6): its
/// symbol by its tag, a symbol with no tag by what it is and by its
/// symbol's name, a run of line, another object. Once its symbol is erased
/// it says the symbol is not on the sheet, and an undo gives the symbol
/// back. A symbol that states neither what it is nor its symbol's name is
/// still a symbol to its labels.
#[test]
fn the_inspector_says_what_the_label_of_a_selected_text_hangs_on() {
    let _one = crate::headless_ui_lock();
    let mut app = with_sheet(crate::io::pid::sheet_of_a_tagged_valve_and_its_labels());
    // What the inspector shows once the text that reads `lettering` is
    // selected, beside the label it is expected to show.
    let of_the_text = |app: &mut OpenCADStudio, lettering: &str, hangs_on: &str| {
        let text = lettered(app, lettering);
        select(app, text);
        (
            editor::inspected(app),
            Inspected::Label(ImportedLabel {
                handle: text,
                text: lettering.to_owned(),
                of: hangs_on.to_owned(),
            }),
        )
    };

    for (lettering, hangs_on) in [
        ("DN50", "属于 GV-101"),
        // Filed before its valve.
        ("GV-101", "属于 GV-101"),
        ("DN80", "属于 管道元件 · Ball Valve"),
        ("P-1001-50-CS", "管线上的标注"),
        ("DWG-0201", "其他对象上的标注"),
    ] {
        let (shown, expected) = of_the_text(&mut app, lettering, hangs_on);
        assert_eq!(shown, expected);
        assert_eq!(inspector_says(&app), [lettering, hangs_on]);
    }
    assert_eq!(typed_rows(&app), owned(&[]), "none of it is typed over");

    let valve = reference(&app, VALVE, (100.0, 100.0));
    select(&mut app, valve);
    run(&mut app, "ERASE");
    assert!(
        !doc(&app)
            .model_space_entities()
            .any(|entity| entity.common().handle == valve),
        "the valve is erased"
    );
    let (shown, expected) = of_the_text(&mut app, "DN50", "所属的图例不在图上");
    assert_eq!(shown, expected);
    app.undo_steps(1);
    let (shown, expected) = of_the_text(&mut app, "DN50", "属于 GV-101");
    assert_eq!(shown, expected, "the valve is back");

    let untagged = reference(&app, VALVE, (170.0, 100.0));
    restate(
        &mut app,
        untagged,
        &[("class", ""), ("item_type", ""), ("symbol", "")],
    );
    let (shown, expected) = of_the_text(&mut app, "DN80", "属于一个没有位号的图例");
    assert_eq!(shown, expected);
}

/// Whatever else is selected is shown as it was (SPEC §4.6): a text of an
/// import that is no label's, its run of line -- though it state what a
/// label states --, a block reference whose record does not say it is a
/// symbol and a text that does not say what its label hangs on are entities
/// that are no P&ID object; several objects are counted; and an object
/// drawn in this program is the object its `PID_AUTHOR` record makes it,
/// whatever else it states.
#[test]
fn the_inspector_shows_what_else_is_selected_as_it_did() {
    let _one = crate::headless_ui_lock();
    let mut app = with_sheet(crate::io::pid::sheet_of_a_tagged_valve_and_its_labels());
    let plain = |kind: &str| Inspected::Plain(kind.to_owned());

    let note = lettered(&app, "NOTE 4");
    select(&mut app, note);
    assert_eq!(editor::inspected(&app), plain("Text"));
    assert_eq!(inspector_says(&app), ["Text · 不是 P&ID 对象"]);

    let run_of_line = doc(&app)
        .model_space_entities()
        .find(|entity| {
            !matches!(
                entity,
                document::EntityType::Insert(_) | document::EntityType::Text(_)
            )
        })
        .map(|entity| entity.common().handle)
        .expect("the run of line");
    select(&mut app, run_of_line);
    assert_eq!(editor::inspected(&app), plain("LwPolyline"));
    // The lettering of a label is a text.
    restate(
        &mut app,
        run_of_line,
        &[("label_of", "612"), ("label_on", "symbol")],
    );
    select(&mut app, run_of_line);
    assert_eq!(editor::inspected(&app), plain("LwPolyline"));

    let valve = reference(&app, VALVE, (100.0, 100.0));
    let label = lettered(&app, "DN50");
    // Nor is the run of line a label of the valve it names.
    select(&mut app, valve);
    assert_eq!(symbol_shown(&app).labels, ["GV-101", "DN50", "PN16", "CS"]);
    let _ = app.automation_op(r#"{"op":"select","clear":true}"#);
    assert_eq!(editor::inspected(&app), Inspected::Nothing);
    let both = request(
        &mut app,
        json!({"op": "select", "handles": [
            format!("{:X}", valve.value()),
            format!("{:X}", label.value()),
        ]}),
    );
    assert_eq!(both["ok"], true, "{both}");
    assert_eq!(editor::inspected(&app), Inspected::Several(2));

    restate(&mut app, valve, &[("role", "geometry")]);
    select(&mut app, valve);
    assert_eq!(editor::inspected(&app), plain("Insert"));
    restate(&mut app, label, &[("label_on", "")]);
    select(&mut app, label);
    assert_eq!(editor::inspected(&app), plain("Text"));

    // A vessel placed from the palette, made to state what an imported
    // symbol states.
    let mut app = launched(false);
    run(&mut app, "PIDINSERT vessel");
    feed(&mut app, &[[80.0, 150.0, 0.0]]);
    let vessel = last_symbol(&app);
    restate(
        &mut app,
        vessel,
        &[("role", "symbol"), ("graphic", "612"), ("label", "V-1")],
    );
    select(&mut app, vessel);
    assert!(
        matches!(editor::inspected(&app), Inspected::Object(object) if object.handle == vessel),
        "{:?}",
        editor::inspected(&app)
    );
}

/// What the sheet says of the selection -- the labels of a symbol, what a
/// label hangs on -- takes the whole of model space to find, and the
/// inspector is drawn again at every message. So it is looked up the first
/// time the inspector asks and kept until the selection is refreshed
/// (`OpenCADStudio::refresh_properties`): a change to the sheet that
/// nothing was told of shows once the selection is refreshed, while what
/// the entity's own record states is read at every drawing. What is kept
/// is shown for that entity of that drawing alone: asked of any other, the
/// inspector reads the sheet for that one and keeps what it read in its
/// turn.
#[test]
fn what_the_sheet_says_of_the_selection_is_looked_up_once_and_kept_until_a_refresh() {
    let sheet = crate::io::pid::sheet_of_a_tagged_valve_and_its_labels;
    let mut app = with_sheet(sheet());
    let valve = reference(&app, VALVE, (100.0, 100.0));
    let other = reference(&app, VALVE, (170.0, 100.0));
    let cs = lettered(&app, "CS");

    select(&mut app, valve);
    assert_eq!(symbol_shown(&app).labels, ["GV-101", "DN50", "PN16", "CS"]);
    // One label hung on the other valve and the valve given another tag,
    // behind the program's back.
    restate(&mut app, cs, &[("label_of", "613")]);
    restate(&mut app, valve, &[("label", "GV-102")]);
    let shown = symbol_shown(&app);
    assert_eq!(
        shown.labels,
        ["GV-101", "DN50", "PN16", "CS"],
        "as they were looked up when the inspector first asked"
    );
    assert_eq!(
        shown.tag.as_deref(),
        Some("GV-102"),
        "its own record is read now"
    );
    app.refresh_properties();
    assert_eq!(symbol_shown(&app).labels, ["GV-101", "DN50", "PN16"]);

    // Another entity selected and nothing refreshed: what was kept was the
    // valve's, so the sheet is read for this one, and what is read is kept
    // in its turn.
    let first = app.active_tab;
    app.tabs[first].scene.select_entity(other, true);
    let shown = symbol_shown(&app);
    assert_eq!(
        (shown.handle, shown.labels),
        (other, owned(&["CS", "DN80"]))
    );
    restate(&mut app, cs, &[("label_of", "612")]);
    assert_eq!(
        symbol_shown(&app).labels,
        ["CS", "DN80"],
        "as they were looked up when the inspector first asked of this valve"
    );
    restate(&mut app, cs, &[("label_of", "613")]);
    // What a label hangs on is kept as the labels of a symbol are.
    app.tabs[first].scene.select_entity(cs, true);
    let hangs_on_the_other = Inspected::Label(ImportedLabel {
        handle: cs,
        text: "CS".to_owned(),
        of: "属于 管道元件 · Ball Valve".to_owned(),
    });
    assert_eq!(editor::inspected(&app), hangs_on_the_other);
    restate(&mut app, cs, &[("label_of", "612")]);
    assert_eq!(editor::inspected(&app), hangs_on_the_other);
    restate(&mut app, cs, &[("label_of", "613")]);

    // The same sheet in a second drawing and the same valve selected
    // there, then the first drawing brought forward and nothing refreshed:
    // what was kept was the other drawing's.
    select(&mut app, valve);
    let task = app.update(AppMessage::TabNew);
    app.drive_headless_task(task)
        .expect("a drawing opens without a window");
    assert_ne!(app.active_tab, first, "the new drawing is in front");
    put_in_front(&mut app, sheet());
    assert_eq!(
        reference(&app, VALVE, (100.0, 100.0)),
        valve,
        "the sheet is built the same way twice"
    );
    select(&mut app, valve);
    assert_eq!(symbol_shown(&app).labels, ["GV-101", "DN50", "PN16", "CS"]);
    app.active_tab = first;
    assert_eq!(symbol_shown(&app).labels, ["GV-101", "DN50", "PN16"]);
}

/// The inspector has a name of its own for each class the items of a
/// drawing file are published as (the eleven of SPEC §2.2), and none for
/// any other, which it shows as it is written.
#[test]
fn the_inspector_names_the_classes_a_drawing_file_publishes_its_items_as() {
    let named: Vec<(&str, Option<&str>)> = [
        "PIDPipingComponent",
        "PIDInstrument",
        "PIDControlSystemFunction",
        "PIDInlineInstrument",
        "PIDNote",
        "PIDNozzle",
        "PIDProcessEquipment",
        "PIDMechanicalEquipment",
        "PIDProcessVessel",
        "PIDHeatTransferEquipment",
        "PIDPipingConnector",
        "PIDBranchPoint",
        "pidnozzle",
        "PIDNozzle ",
        "",
    ]
    .into_iter()
    .map(|class| (class, editor::class_name(class)))
    .collect();
    assert_eq!(
        named,
        [
            ("PIDPipingComponent", Some("管道元件")),
            ("PIDInstrument", Some("仪表")),
            ("PIDControlSystemFunction", Some("控制系统功能")),
            ("PIDInlineInstrument", Some("在线仪表")),
            ("PIDNote", Some("注释")),
            ("PIDNozzle", Some("管口")),
            ("PIDProcessEquipment", Some("工艺设备")),
            ("PIDMechanicalEquipment", Some("机械设备")),
            ("PIDProcessVessel", Some("容器")),
            ("PIDHeatTransferEquipment", Some("换热设备")),
            ("PIDPipingConnector", Some("管段")),
            ("PIDBranchPoint", None),
            ("pidnozzle", None),
            ("PIDNozzle ", None),
            ("", None),
        ]
    );
}

// ── Which tool is lit, and what a row holds ──────────────────────────────

/// The tools that are lit, of all the toolbar and the connector menu have.
fn lit(app: &OpenCADStudio) -> Vec<Tool> {
    let mut all = vec![Tool::Select];
    all.extend(tools(app));
    all.into_iter()
        .filter(|tool| editor::tool_is_lit(app, tool))
        .collect()
}

/// The squares of the palette that are lit, by block name.
fn lit_squares(app: &OpenCADStudio) -> Vec<String> {
    app.pid_symbols
        .block_names()
        .into_iter()
        .filter(|block| editor::symbol_is_lit(app, block))
        .collect()
}

/// Which tool is lit is read off the command that is running — its name
/// and what it was started with — and off nothing else: it is the same
/// whether the command was typed or a tool was pressed, and whatever was
/// pressed before.
#[test]
fn the_tool_that_is_lit_is_the_command_that_is_running() {
    let mut app = launched(false);
    // A line for a run to go under and for a connector to sit on.
    run(&mut app, "PIDPIPE");
    feed(&mut app, &[[0.0, 0.0, 0.0], [200.0, 0.0, 0.0]]);
    run(&mut app, "PIDPIPE signal");
    feed(&mut app, &[[0.0, 100.0, 0.0], [200.0, 100.0, 0.0]]);
    assert_eq!(lit(&app), [Tool::Select], "nothing is running");
    assert!(lit_squares(&app).is_empty());

    // Typed, never pressed: each command lights its own tool and no other.
    for tool in tools(&app) {
        let line = tool.line().expect("a command");
        run(&mut app, &line);
        assert_eq!(lit(&app), [tool], "{line}, typed");
        let _ = app.update(AppMessage::CommandEscape);
        assert_eq!(lit(&app), [Tool::Select], "{line}, ended");
    }
    // With an argument the tool does not give: still that kind of command.
    run(&mut app, "PIDPIPE run L-1001");
    assert_eq!(lit(&app), [Tool::Branch]);
    let _ = app.update(AppMessage::CommandEscape);

    // What was pressed before does not count: 管线 pressed and ended, then
    // a signal line typed.
    let press = |app: &mut OpenCADStudio, message: editor::Message| {
        let _ = app.update(AppMessage::PidShell(Message::Editor(message)));
    };
    press(&mut app, editor::Message::Tool(Tool::Pipe));
    assert_eq!(lit(&app), [Tool::Pipe]);
    let _ = app.update(AppMessage::CommandEscape);
    run(&mut app, "PIDPIPE signal");
    assert_eq!(lit(&app), [Tool::Signal], "typed after 管线 was pressed");
    let _ = app.update(AppMessage::CommandEscape);

    // A symbol being placed lights its square and its category's tool,
    // typed by its id, typed by its block name or pressed.
    let pump = "PID_SYM_equipment_pump".to_owned();
    let vessel = "PID_SYM_equipment_vessel".to_owned();
    run(&mut app, "PIDINSERT pump");
    assert_eq!(lit_squares(&app), [pump.as_str()]);
    assert_eq!(lit(&app), [Tool::Place("equipment".to_owned())]);
    let _ = app.update(AppMessage::CommandEscape);
    press(&mut app, editor::Message::Symbol(pump.clone()));
    assert_eq!(lit_squares(&app), [pump.as_str()]);
    let _ = app.update(AppMessage::CommandEscape);
    run(&mut app, &format!("PIDINSERT {vessel}"));
    assert_eq!(
        lit_squares(&app),
        [vessel],
        "typed after the pump was pressed"
    );
    assert_eq!(lit(&app), [Tool::Place("equipment".to_owned())]);
    let _ = app.update(AppMessage::CommandEscape);
    run(&mut app, "PIDINSERT gate_valve");
    assert_eq!(lit(&app), [Tool::Place("valve".to_owned())]);
    let _ = app.update(AppMessage::CommandEscape);

    // A command no tool stands for lights none, 选择 included.
    run(&mut app, "LINE");
    assert!(lit(&app).is_empty(), "{:?}", lit(&app));
    assert!(lit_squares(&app).is_empty());
}

/// A row that was typed in and not entered holds what was typed only while
/// its object stays the one selected. Select another object and come back:
/// the row is the object's value again, and Enter there writes nothing.
#[test]
fn a_row_typed_in_is_dropped_when_another_object_is_selected() {
    let mut app = launched(false);
    run(&mut app, "PIDINSERT vessel");
    feed(&mut app, &[[80.0, 150.0, 0.0]]);
    let first = last_symbol(&app);
    run(&mut app, "PIDINSERT pump");
    feed(&mut app, &[[200.0, 150.0, 0.0]]);
    let second = last_symbol(&app);
    assert_ne!(first, second);
    let record = |app: &OpenCADStudio, handle| PidAuthor::load(doc(app), handle).expect("a record");
    let (before_first, before_second) = (record(&app, first), record(&app, second));
    let send = |app: &mut OpenCADStudio, message: editor::Message| {
        let _ = app.update(AppMessage::PidShell(Message::Editor(message)));
    };

    select(&mut app, first);
    send(
        &mut app,
        editor::Message::FieldInput {
            handle: first,
            field: "pid_props_设计压力".to_owned(),
            text: "1.6MPa".to_owned(),
        },
    );
    // Typed, not entered; then another object, and back.
    select(&mut app, second);
    assert!(
        matches!(editor::inspected(&app), Inspected::Object(object) if object.handle == second)
    );
    select(&mut app, first);
    send(&mut app, editor::Message::FieldSubmit);
    assert_eq!(
        record(&app, first),
        before_first,
        "what was typed before the other object was selected is gone"
    );
    assert_eq!(record(&app, second), before_second);

    // While the object stays selected the row keeps what is typed, and
    // Enter writes it.
    send(
        &mut app,
        editor::Message::FieldInput {
            handle: first,
            field: "pid_props_设计压力".to_owned(),
            text: "2.5MPa".to_owned(),
        },
    );
    send(&mut app, editor::Message::FieldSubmit);
    let Inspected::Object(object) = editor::inspected(&app) else {
        panic!("the first symbol is selected");
    };
    assert!(
        object
            .fields
            .contains(&("设计压力".to_owned(), "2.5MPa".to_owned())),
        "{:?}",
        object.fields
    );
}

// ── While a dialog is up, and without a drawing ──────────────────────────

/// While the general interface has a dialog up in the drawing, nothing of
/// the module round it takes a press: not the navigation, not a tool, not
/// the palette, not a tab, not a switch of the status bar.
#[test]
fn nothing_round_the_drawing_takes_a_press_while_a_dialog_is_up() {
    let _one = crate::headless_ui_lock();
    let mut app = launched(false);
    let parts = drawn(&app);
    let outer_places = [
        parts[&chrome::nav_bounds_id(PidScreen::Editor)].center(),
        parts["PID_CHROME:help"].center(),
        parts["PID_CHROME:status:ortho"].center(),
        at(&parts, "symbol:PID_SYM_equipment_vessel").center(),
        at(&parts, "new").center(),
        at(&parts, "save").center(),
    ];
    let canvas_pipe = at(&parts, "tool:pipe").center();
    for place in outer_places {
        assert_eq!(press(&app, place).len(), 1, "{place:?} takes a press");
    }
    assert_eq!(
        told(&press(&app, canvas_pipe)),
        ["PidShell(Editor(Tool(Pipe)))"]
    );

    let _ = app.dispatch_command("DWGPROPS");
    assert!(app.active_modal.is_some(), "the dialog is up");
    assert!(app.dialog_is_up());
    for place in outer_places {
        let published = press(&app, place);
        assert!(published.is_empty(), "{place:?}: {:?}", told(&published));
    }
    let pipe_during_modal = told(&press(&app, canvas_pipe));
    assert!(
        !pipe_during_modal
            .iter()
            .any(|m| m.starts_with("PidShell") || m.starts_with("Command")),
        "modal captures pointer over canvas floating bar: {pipe_during_modal:?}"
    );

    let _ = app.update(AppMessage::CloseModal);
    assert!(!app.dialog_is_up());
    for place in outer_places {
        assert_eq!(press(&app, place).len(), 1, "{place:?} takes a press again");
    }
    assert_eq!(
        told(&press(&app, canvas_pipe)),
        ["PidShell(Editor(Tool(Pipe)))"]
    );
}

/// With no drawing open the editor says so where the drawing would be, the
/// tools take no press, and a drawing can be made from there. The general
/// interface's Start page is not what stands there.
#[test]
fn without_a_drawing_the_editor_says_so_and_offers_one() {
    let _one = crate::headless_ui_lock();
    let mut app = launched(false);
    let only = app.tabs[app.active_tab].id;
    let closing = app.update(AppMessage::TabClose(only));
    app.drive_headless_task(closing)
        .expect("the drawing closes without a window");
    assert!(app.tabs[app.active_tab].is_start, "no drawing is open");
    assert!(!editor::has_drawing(&app));

    assert!(says(&app, "没有打开的图纸"));
    let parts = drawn(&app);
    for tool in [
        "tool:pipe",
        "tool:select",
        "save",
        "symbol:PID_SYM_equipment_vessel",
    ] {
        let published = press(&app, at(&parts, tool).center());
        assert!(published.is_empty(), "{tool}: {:?}", told(&published));
    }
    assert!(!parts.contains_key(&editor::part("zoom:in")));
    assert!(!parts.contains_key(&editor::part("command-line")));
    assert_eq!(editor::inspected(&app), Inspected::Nothing);

    assert_eq!(
        click(&mut app, at(&parts, "empty-new").center()),
        ["PidShell(Editor(OpenTemplateModal))"]
    );
    let _ = app.update(AppMessage::PidShell(Message::Editor(
        editor::Message::ConfirmCreateFromTemplate,
    )));
    assert!(editor::has_drawing(&app), "a drawing is in front");
    assert!(!says(&app, "没有打开的图纸"));
}

/// A session that may not write to the drawing has no tool to press but
/// 选择, and the inspector's rows are not typed in.
#[test]
fn a_read_only_session_has_no_writing_tool() {
    let _one = crate::headless_ui_lock();
    let mut app = launched(false);
    app.collab.readonly = true;
    let parts = drawn(&app);
    for tool in [
        "tool:pipe",
        "tool:branch",
        "tool:signal",
        "tool:connector",
        "save",
        "symbol:PID_SYM_equipment_vessel",
    ] {
        let published = press(&app, at(&parts, tool).center());
        assert!(published.is_empty(), "{tool}: {:?}", told(&published));
    }
    assert_eq!(
        told(&press(&app, at(&parts, "tool:select").center())),
        ["PidShell(Editor(Tool(Select)))"]
    );
}

mod drawing_isolation;
mod e01;

#[test]
#[ignore = "Requires a separately generated project catalogue"]
fn library_project_dialog_and_cross_project_isolation() {
    use crate::app::pid_shell::assets_studio::project::Action;
    use crate::app::pid_shell::assets_studio::Message as Studio;
    let _guard = crate::headless_ui_lock();
    let source = std::path::PathBuf::from(std::env::var_os("PID_TEST_CATALOGUE").unwrap());
    let parent = std::env::temp_dir().join(format!("lib-ui-{}", std::process::id()));
    let dir = parent.join("one");
    let other = parent.join("two");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let mut app = launched(false);
    let index = app.active_tab;
    app.tabs[index].current_path = Some(dir.join("test.dwg"));
    crate::app::pid_shell::assets_studio::project::follow(&mut app, false);
    let send = |app: &mut crate::app::OpenCADStudio, action| {
        let _ = crate::app::pid_shell::assets_studio::update(app, Studio::Library(action));
    };
    send(
        &mut app,
        Action::Chosen(Some(dir.clone()), Some(source.clone())),
    );
    send(&mut app, Action::Cancel);
    send(&mut app, Action::Confirm);
    assert!(!dir.join("pid-project.json").exists());
    send(&mut app, Action::Chosen(Some(dir.clone()), Some(source)));
    send(&mut app, Action::Confirm);
    let lib = app.pid_symbols.catalogue().expect("selected library");
    assert_eq!(lib.entries.len(), 728);
    assert_eq!(app.collab.symbol_revision.as_ref(), Some(&lib.revision));
    let _ = crate::app::pid_shell::assets_studio::view(&app);
    send(&mut app, Action::Role(Some("connector".into())));
    let _ = crate::app::pid_shell::assets_studio::view(&app);
    send(&mut app, Action::Refresh);
    assert_eq!(app.pid_symbols.block_names().len(), 5);
    app.tabs[index].current_path = Some(other.join("other.dwg"));
    crate::app::pid_shell::assets_studio::project::follow(&mut app, false);
    assert!(app.pid_symbols.catalogue().is_none());
    assert!(app.collab.symbol_revision.is_none());
    app.tabs[index].current_path = Some(dir.join("test.dwg"));
    crate::app::pid_shell::assets_studio::project::follow(&mut app, false);
    assert!(app.pid_symbols.catalogue().is_some());
}
