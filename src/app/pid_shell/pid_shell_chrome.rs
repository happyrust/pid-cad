//! The shell as it is drawn: the three bars and their sizes, the navigation,
//! what the bars say about the collaboration session, what can be pressed —
//! and the drawing inside it, the general interface's drawing area, which
//! has to behave in its frame exactly as it does drawn on its own.

use std::collections::BTreeMap;

use iced::{Point, Rectangle, Size};
use serde_json::Value;

use super::chrome::{self, SyncStatus};
use super::*;
use crate::cli::GuiConfig;
use crate::ui::style::pid_tokens::ColorToken;

/// The design's frame.
const WINDOW: Size = Size::new(1600.0, 1000.0);
/// What the shell's bars and the editor's own parts leave of it for the
/// drawing: the frame the general interface's drawing area is laid out in.
const CONTENT: Size = Size::new(
    WINDOW.width - chrome::NAV_WIDTH - editor::PALETTE_WIDTH - editor::INSPECTOR_WIDTH,
    WINDOW.height
        - chrome::TITLE_BAR_HEIGHT
        - chrome::STATUS_BAR_HEIGHT
        - editor::TOOLBAR_HEIGHT
        - editor::TABS_HEIGHT,
);
/// Where that frame starts in the window.
const ORIGIN: iced::Vector = iced::Vector::new(
    chrome::NAV_WIDTH + editor::PALETTE_WIDTH,
    chrome::TITLE_BAR_HEIGHT + editor::TOOLBAR_HEIGHT + editor::TABS_HEIGHT,
);

// ── An application in a window ───────────────────────────────────────────

/// The application as a launch leaves it once the startup prompts have been
/// answered, in a window of `window`: in the shell, or with `--classic`.
fn launched(classic: bool, window: Size) -> OpenCADStudio {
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
    let _ = app.update(AppMessage::WindowResized(window.width, window.height));
    app
}

/// The shell in the design's frame.
fn shell() -> OpenCADStudio {
    launched(false, WINDOW)
}

/// Another application in the same state, whose drawing is drawn on its
/// own — the same view of it, in a window the size of the drawing's frame
/// ([`root`]): what the drawing inside the shell has to match.
fn alone() -> OpenCADStudio {
    launched(false, WINDOW)
}

/// What a window of `window` holds: the drawing alone when the window is
/// the size of the drawing's frame, the whole main window otherwise.
fn root(app: &OpenCADStudio, window: Size) -> iced::Element<'_, AppMessage> {
    if window == CONTENT {
        app.view_classic()
    } else {
        app.view_main()
    }
}

fn headless() -> iced::Renderer {
    use iced_test::core::renderer;
    iced_test::futures::futures::executor::block_on(<iced::Renderer as renderer::Headless>::new(
        renderer::Settings::default(),
        std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
    ))
    .expect("headless renderer")
}

/// Draw the window once; where every reporting widget is, in window
/// coordinates.
fn drawn(app: &OpenCADStudio, window: Size) -> BTreeMap<String, Rectangle> {
    crate::ui::wrap_bar::forget_bounds("");
    draw_preserving_bounds(app, window);
    crate::ui::wrap_bar::recorded_bounds().into_iter().collect()
}

fn draw_preserving_bounds(app: &OpenCADStudio, window: Size) {
    use iced_test::core::{mouse, renderer};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    let mut renderer = headless();
    let mut ui = UserInterface::build(root(app, window), window, Cache::default(), &mut renderer);
    ui.draw(
        &mut renderer,
        &app.active_theme,
        &renderer::Style {
            text_color: iced::Color::BLACK,
        },
        mouse::Cursor::Unavailable,
    );
}

/// Query the live bounds map across redraws. Clearing all positions between
/// frames would hide a button that survived the tab switch.
#[test]
fn missing_fonts_status_bounds_follow_the_visible_drawing_and_page() {
    let _one = crate::headless_ui_lock();
    const ID: &str = "PID_CHROME:status:fonts";

    fn query(app: &mut OpenCADStudio, id: &str) -> Option<Value> {
        let (response, _) = app.control_request(serde_json::json!({
            "protocol": 1, "op": "ui_bounds", "prefix": id
        }));
        assert_eq!(response["ok"], true, "{response}");
        response["widgets"]
            .as_array()
            .expect("ui_bounds widget list")
            .iter()
            .find(|widget| widget["id"] == id)
            .map(|widget| widget["bounds"].clone())
    }

    for read_only in [false, true] {
        let mut app = shell();
        app.read_only = read_only;
        let missing = app.active_tab;
        app.tabs[missing].missing_shx = vec!["missing.shx".into()];
        let _ = app.update(AppMessage::TabNew);
        let complete = app.active_tab;
        assert_ne!(complete, missing);
        assert!(app.tabs[complete].missing_shx.is_empty());
        let _ = app.update(AppMessage::TabSwitch(missing));
        let _ = drawn(&app, WINDOW);
        let first = query(&mut app, ID).expect("missing font action");
        assert!(first[2].as_f64().unwrap() > 0.0);
        assert!(query(&mut app, "PID_CHROME:status:ortho").is_some());

        let _ = app.update(AppMessage::TabSwitch(complete));
        assert_eq!(app.active_tab, complete);
        assert_eq!(query(&mut app, ID), None, "before the next frame");
        assert!(query(&mut app, "PID_CHROME:status:ortho").is_some());
        for _ in 0..3 {
            draw_preserving_bounds(&app, WINDOW);
            crate::ui::wrap_bar::end_frame();
        }
        assert_eq!(
            query(&mut app, ID),
            None,
            "complete tab, read_only={read_only}"
        );
        assert!(query(&mut app, "PID_CHROME:status:ortho").is_some());

        let _ = app.update(AppMessage::TabSwitch(missing));
        assert_eq!(app.active_tab, missing);
        let narrow = Size::new(1180.0, WINDOW.height);
        let _ = app.update(AppMessage::WindowResized(narrow.width, narrow.height));
        draw_preserving_bounds(&app, narrow);
        let restored = query(&mut app, ID).expect("restored action");
        assert_ne!(
            first[0], restored[0],
            "position must come from the new layout"
        );

        let _ = app.update(AppMessage::WindowResized(WINDOW.width, WINDOW.height));
        assert!(app.show_pid_screen(PidScreen::Review));
        assert_eq!(query(&mut app, ID), None, "discard the editor position");
        draw_preserving_bounds(&app, WINDOW);
        assert!(query(&mut app, ID).is_some());
        assert!(app.show_pid_screen(PidScreen::Properties));
        assert_eq!(query(&mut app, ID), None, "before drawing properties");
        draw_preserving_bounds(&app, WINDOW);
        assert_eq!(query(&mut app, ID), None, "left the drawing page");
        assert!(app.show_pid_screen(PidScreen::Editor));
        draw_preserving_bounds(&app, WINDOW);
        assert!(query(&mut app, ID).is_some());
    }
}

/// Whether the text `label` is in the window.
fn says(app: &OpenCADStudio, window: Size, label: &str) -> bool {
    use iced_test::core::widget;
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    use iced_test::Selector;
    let mut renderer = headless();
    let mut ui = UserInterface::build(root(app, window), window, Cache::default(), &mut renderer);
    let mut find = Selector::find(label);
    ui.operate(&renderer, &mut widget::operation::black_box(&mut find));
    matches!(
        widget::Operation::finish(&find),
        widget::operation::Outcome::Some(Some(_))
    )
}

/// Feed pointer events to the window one at a time, the pointer being where
/// each event says, and give the application what the widgets publish — as
/// the runtime does. The messages are returned as well.
fn pointer(app: &mut OpenCADStudio, window: Size, steps: &[(Point, Pointer)]) -> Vec<String> {
    use iced_test::core::{mouse, shell, window as core_window};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    let mut renderer = headless();
    let mut cache = Cache::default();
    let mut published = Vec::new();
    for (at, step) in steps {
        let event = iced::Event::Mouse(match step {
            Pointer::Move => mouse::Event::CursorMoved { position: *at },
            Pointer::Press(button) => mouse::Event::ButtonPressed(*button),
            Pointer::Release(button) => mouse::Event::ButtonReleased(*button),
        });
        let mut messages = Vec::new();
        {
            let mut ui = UserInterface::build(root(app, window), window, cache, &mut renderer);
            let _ = ui.update(
                &core_window::Headless,
                &shell::Waker::noop(),
                std::slice::from_ref(&event),
                mouse::Cursor::Available(*at),
                &mut renderer,
                &mut messages,
            );
            cache = ui.into_cache();
        }
        for message in messages {
            published.push(format!("{message:?}"));
            let _ = app.update(message);
        }
    }
    published
}

#[derive(Clone, Copy)]
enum Pointer {
    Move,
    Press(iced::mouse::Button),
    Release(iced::mouse::Button),
}

/// A click with the left button at `at`.
fn click(at: Point) -> [(Point, Pointer); 3] {
    [
        (at, Pointer::Move),
        (at, Pointer::Press(iced::mouse::Button::Left)),
        (at, Pointer::Release(iced::mouse::Button::Left)),
    ]
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
    Rectangle {
        x,
        y,
        width,
        height,
    }
}

// ── The three bars ───────────────────────────────────────────────────────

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

/// Preserve the archived shell measurements separately from the new desktop geometry.
#[test]
fn desktop_geometry_keeps_the_drawing_aligned_and_preserves_the_legacy_fixture() {
    let text = std::fs::read_to_string(PEN).unwrap_or_else(|e| panic!("{PEN}: {e}"));
    let pen: Value = serde_json::from_str(&text).expect("the design is JSON");
    for (shell_name, nav_name, expected_nav_w) in [
        (
            "component/App Shell · Convert (Nav 200)",
            "Nav",
            chrome::NAV_WIDTH,
        ),
        (
            "component/App Shell · Edit (Nav 200)",
            "Nav",
            chrome::NAV_WIDTH,
        ),
        (
            "component/App Shell · Assets (Nav 200)",
            "Nav",
            chrome::NAV_WIDTH,
        ),
        (
            "component/App Shell · Convert (Rail 48)",
            "Nav Rail",
            chrome::NAV_RAIL_WIDTH,
        ),
        (
            "component/App Shell · Edit (Rail 48)",
            "Nav Rail",
            chrome::NAV_RAIL_WIDTH,
        ),
        (
            "component/App Shell · Assets (Rail 48)",
            "Nav Rail",
            chrome::NAV_RAIL_WIDTH,
        ),
    ] {
        let shell_node = pen["children"]
            .as_array()
            .expect("top-level nodes")
            .iter()
            .find(|node| node["name"] == shell_name)
            .unwrap_or_else(|| panic!("missing {shell_name}"));
        let designed = |name: &str, side: &str| {
            node_named(shell_node, name).unwrap_or_else(|| panic!("no {name}"))[side]
                .as_f64()
                .unwrap_or_else(|| panic!("{name} has no {side}")) as f32
        };
        assert_eq!(44., designed("Title Bar", "height"));
        assert_eq!(
            if nav_name == "Nav" {
                200.
            } else {
                expected_nav_w
            },
            designed(nav_name, "width")
        );
        assert_eq!(chrome::STATUS_BAR_HEIGHT, designed("Status Bar", "height"));
        assert_eq!(
            (WINDOW.width, WINDOW.height),
            (
                shell_node["width"].as_f64().expect("a width") as f32,
                shell_node["height"].as_f64().expect("a height") as f32
            ),
            "the frame these tests lay the window out in is the design's"
        );
    }

    let _one = crate::headless_ui_lock();
    let app = shell();
    let at = drawn(&app, WINDOW);
    assert_eq!(chrome::NAV_WIDTH, 16. + 82. + 16.);
    assert_eq!(at["PID_CHROME:title"], rect(114., 0., 1486., 74.));
    assert_eq!(at["PID_CHROME:nav"], rect(0., 0., 114., 1000.));
    assert_eq!(at["PID_CHROME:status"], rect(114., 974., 1486., 26.));
    assert_eq!(at["PID_SHELL:editor"], rect(114., 74., 1486., 900.));
    // What the drawing measures by is its own frame inside that area.
    assert_eq!(app.win_size, (CONTENT.width, CONTENT.height));
}

// ── The navigation ───────────────────────────────────────────────────────

#[test]
fn the_navigation_draws_the_implemented_screens_under_the_designs_groups() {
    let groups = chrome::nav_groups();
    let listed: Vec<PidScreen> = nav().collect();
    let grouped: Vec<PidScreen> = groups
        .iter()
        .flat_map(|(_, screens)| screens.iter().copied())
        .collect();
    assert_eq!(grouped, listed);
    for (group, screens) in &groups {
        assert!(!screens.is_empty());
        assert!(screens.iter().all(|screen| screen.group() == *group));
    }

    let _one = crate::headless_ui_lock();
    // 1. Edit workspace starts with labelled navigation, collapses to Rail 48 on ToggleNavRail,
    // and keeps that manual state across screen/workspace switches until toggled back.
    let mut app = shell();
    let at_edit = drawn(&app, WINDOW);
    let nav_area = at_edit["PID_CHROME:nav"];
    assert_eq!(nav_area.width, chrome::NAV_WIDTH);
    assert!(at_edit.contains_key("PID_CHROME:nav_toggle"));
    for screen in PidScreen::ALL {
        let entry = at_edit.get(&chrome::nav_bounds_id(screen));
        assert_eq!(
            entry.is_some(),
            screen.workspace() == PidWorkspace::Edit,
            "{screen:?} in Edit workspace nav"
        );
        if let Some(entry) = entry {
            assert!(
                entry.x >= nav_area.x && entry.x + entry.width <= nav_area.x + nav_area.width,
                "{screen:?} is in the navigation: {entry:?}"
            );
            assert!(
                says(&app, WINDOW, chrome::nav_label(screen)),
                "{screen:?} is labelled"
            );
        }
    }
    assert!(says(&app, WINDOW, "绘图编辑"));
    assert!(says(&app, WINDOW, "属性"));
    assert!(says(&app, WINDOW, "校审"));
    assert!(says(&app, WINDOW, "移交"));

    let _ = app.update(AppMessage::PidShell(Message::ToggleNavRail));
    let at_rail = drawn(&app, WINDOW);
    let rail_area = at_rail["PID_CHROME:nav"];
    assert_eq!(rail_area.width, chrome::NAV_RAIL_WIDTH);
    assert!(at_rail.contains_key("PID_CHROME:nav_toggle"));
    for screen in PidScreen::ALL {
        let entry = at_rail.get(&chrome::nav_bounds_id(screen));
        assert_eq!(
            entry.is_some(),
            screen.workspace() == PidWorkspace::Edit,
            "{screen:?} in Edit workspace rail"
        );
        if let Some(entry) = entry {
            assert!(
                entry.x >= rail_area.x && entry.x + entry.width <= rail_area.x + rail_area.width,
                "{screen:?} is in the rail navigation: {entry:?}"
            );
        }
    }

    assert!(app.show_pid_screen(PidScreen::Review));
    assert!(app.pid_shell.use_rail(PidScreen::Review));
    assert!(app.show_pid_screen(PidScreen::BatchConvert));
    assert!(app.pid_shell.use_rail(PidScreen::BatchConvert));

    // 2. Toggle back to labelled navigation and verify Convert workspace lists the 3 Phase-1 screens.
    let _ = app.update(AppMessage::PidShell(Message::ToggleNavRail));
    assert!(!app.pid_shell.use_rail(PidScreen::BatchConvert));
    let at_conv = drawn(&app, WINDOW);
    for screen in PidScreen::ALL {
        let entry = at_conv.get(&chrome::nav_bounds_id(screen));
        assert_eq!(
            entry.is_some(),
            screen.workspace() == PidWorkspace::Convert,
            "{screen:?} in Convert workspace nav"
        );
    }
    assert!(says(&app, WINDOW, "智能转换"));

    // 3. Assets workspace lists the 3 shared library/template screens.
    assert!(app.show_pid_screen(PidScreen::AssetSymbols));
    let at_assets = drawn(&app, WINDOW);
    for screen in PidScreen::ALL {
        let entry = at_assets.get(&chrome::nav_bounds_id(screen));
        assert_eq!(
            entry.is_some(),
            screen.workspace() == PidWorkspace::Assets,
            "{screen:?} in Assets workspace nav"
        );
    }
    assert!(says(&app, WINDOW, "标准与模板"));
}

// ── The collaboration session ────────────────────────────────────────────

/// Six states: Off hides the footer card in local offline mode; the other 5 states
/// render in the navigation footer with their own wording and dot colour.
#[test]
fn the_sync_status_says_what_the_session_is() {
    let _one = crate::headless_ui_lock();
    let mut app = shell();
    app.pid_shell.nav_expanded_override = Some(true);
    let mut seen = Vec::new();

    // No server named: Off does not render sync/server/avatar cards.
    assert!(!app.collab.wanted());
    assert_eq!(SyncStatus::of(&app), SyncStatus::Off);
    assert_eq!(SyncStatus::Off.label(), "未连接协同服务器");
    assert_eq!(SyncStatus::Off.dot(), ColorToken::TextMuted);
    assert_eq!(chrome::server_address(&app), None);
    let at = drawn(&app, WINDOW);
    assert!(!at.contains_key("PID_CHROME:sync"));
    assert!(!at.contains_key("PID_CHROME:server"));
    assert!(
        !at.contains_key("PID_CHROME:avatar"),
        "nobody is named either"
    );
    seen.push(SyncStatus::Off.label());

    let mut check = |app: &OpenCADStudio, expected: SyncStatus, label: &str, dot: ColorToken| {
        let status = SyncStatus::of(app);
        assert_eq!(status, expected);
        assert_eq!(status.label(), label);
        assert_eq!(status.dot(), dot, "{label}");
        assert!(says(app, WINDOW, label), "the navigation says {label:?}");
        seen.push(label.to_owned());
    };

    // A server and a user named; the first connection is being made.
    app.collab.server_url = "ws://127.0.0.1:3240/ws".to_owned();
    app.collab.user_id = "wang".to_owned();
    check(
        &app,
        SyncStatus::Connecting,
        "正在连接协同服务器…",
        ColorToken::Amber,
    );
    let address = chrome::server_address(&app).expect("a server is named");
    assert!(address.contains("127.0.0.1:3240"), "{address}");
    assert!(
        says(&app, WINDOW, &address),
        "the title bar shows the address"
    );
    assert_eq!(chrome::user_initial(&app).as_deref(), Some("W"));
    let at = drawn(&app, WINDOW);
    assert!(at.contains_key("PID_CHROME:server"));
    assert!(at.contains_key("PID_CHROME:avatar"));

    // The connection is up.
    app.collab.connected = true;
    app.collab.base_revision = 12;
    check(
        &app,
        SyncStatus::Connected { revision: 12 },
        "已连接 · 修订 12",
        ColorToken::Success,
    );

    // The server has made this session read-only.
    app.collab.readonly = true;
    check(
        &app,
        SyncStatus::ReadOnly { revision: 12 },
        "已连接 · 只读 · 修订 12",
        ColorToken::Amber,
    );
    app.collab.readonly = false;

    // The drawing is no longer what the room has.
    let code = crate::pid::collab_state::REMOTE_UNAPPLIED;
    app.collab
        .mark_diverged(code, "op 7 could not be applied".to_owned());
    check(
        &app,
        SyncStatus::Diverged,
        "与服务器上的图纸不一致，已停止同步",
        ColorToken::Danger,
    );

    // The connection went down and has failed to come back three times.
    app.collab.connected = false;
    app.collab.reconnect_attempts = 3;
    check(
        &app,
        SyncStatus::Retrying { failed: 3 },
        "连接已断开，重试第 3 次",
        ColorToken::Danger,
    );

    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 6, "six states, six different texts");
}

/// The breadcrumb and the status bar say what is in front.
#[test]
fn the_bars_say_what_is_in_front() {
    let _one = crate::headless_ui_lock();
    let mut app = shell();
    // The breadcrumb names the screen; the drawing in front is named once,
    // on its tab in the editor.
    let name = app.tabs[app.active_tab].tab_display_name();
    assert_eq!(chrome::breadcrumb(&app, PidScreen::Editor), "P&ID 编辑器");
    assert!(drawn(&app, WINDOW).contains_key("PID_CHROME:crumb"));
    assert!(says(&app, WINDOW, &name), "the tab names the drawing");
    assert!(!says(&app, WINDOW, &format!("P&ID 编辑器 / {name}")));

    app.snapper.snap_enabled = true;
    app.ortho_mode = false;
    assert_eq!(
        chrome::status_text(&app, PidScreen::Editor),
        "编辑中 · 渐变主题 · 捕捉 开 · 正交 关"
    );
    let _ = app.update(AppMessage::ToggleOrtho);
    let _ = app.update(AppMessage::ToggleSnapEnabled);
    assert_eq!(
        chrome::status_text(&app, PidScreen::Editor),
        "编辑中 · 渐变主题 · 捕捉 关 · 正交 开"
    );
    // On the bar it is three parts, two of them switches.
    for part in ["编辑中 · 渐变主题", "捕捉 关", "正交 开"] {
        assert!(says(&app, WINDOW, part), "the status bar says {part:?}");
    }
    app.collab.readonly = true;
    assert_eq!(
        chrome::status_text(&app, PidScreen::Editor),
        "只读 · 渐变主题 · 捕捉 关 · 正交 开"
    );
}

// ── What can be pressed ──────────────────────────────────────────────────

/// Every part of the shell that takes a press does something; the parts
/// that only show something take none.
#[test]
fn every_part_of_the_shell_that_can_be_pressed_does_something() {
    let _one = crate::headless_ui_lock();
    let mut app = shell();
    app.collab.server_url = "ws://127.0.0.1:3240/ws".to_owned();
    app.collab.user_id = "wang".to_owned();
    let at = drawn(&app, WINDOW);

    // Clicking a Wave-3 Phase-2 nav item switches to that screen cleanly, then return to Editor.
    let props_entry = at[&chrome::nav_bounds_id(PidScreen::Properties)].center();
    let published = pointer(&mut app, WINDOW, &click(props_entry));
    assert_eq!(published, ["PidShell(Show(Properties))"]);
    assert_eq!(app.pid_shell.current(), Some(PidScreen::Properties));
    let at_props = drawn(&app, WINDOW);
    let editor_entry = at_props[&chrome::nav_bounds_id(PidScreen::Editor)].center();
    let published = pointer(&mut app, WINDOW, &click(editor_entry));
    assert_eq!(published, ["PidShell(Show(Editor))"]);
    assert_eq!(app.pid_shell.current(), Some(PidScreen::Editor));

    // Workspace pill switches to Convert workspace and back to Edit.
    let ws_convert = at["PID_CHROME:ws:convert"].center();
    let published = pointer(&mut app, WINDOW, &click(ws_convert));
    assert_eq!(published, ["PidShell(SwitchWorkspace(Convert))"]);
    assert_eq!(app.pid_shell.current(), Some(PidScreen::BatchConvert));

    let at_conv = drawn(&app, WINDOW);
    let entry = at_conv[&chrome::nav_bounds_id(PidScreen::SppidFiles)].center();
    let published = pointer(&mut app, WINDOW, &click(entry));
    assert_eq!(published, ["PidShell(Show(SppidFiles))"]);
    assert_eq!(app.pid_shell.current(), Some(PidScreen::SppidFiles));

    let ws_assets = at_conv["PID_CHROME:ws:assets"].center();
    let published = pointer(&mut app, WINDOW, &click(ws_assets));
    assert_eq!(published, ["PidShell(SwitchWorkspace(Assets))"]);
    assert_eq!(app.pid_shell.current(), Some(PidScreen::AssetSymbols));

    let ws_edit = at_conv["PID_CHROME:ws:edit"].center();
    let published = pointer(&mut app, WINDOW, &click(ws_edit));
    assert_eq!(published, ["PidShell(SwitchWorkspace(Edit))"]);
    assert_eq!(app.pid_shell.current(), Some(PidScreen::Editor));

    // Nav rail toggle collapses and expands manually (and via Ctrl+B) without disrupting the editor.
    let published = pointer(&mut app, WINDOW, &click(at["PID_CHROME:nav_toggle"].center()));
    assert_eq!(published, ["PidShell(ToggleNavRail)"]);
    assert!(app.pid_shell.use_rail(PidScreen::Editor));
    let at_collapsed = drawn(&app, WINDOW);
    let published = pointer(&mut app, WINDOW, &click(at_collapsed["PID_CHROME:nav_toggle"].center()));
    assert_eq!(published, ["PidShell(ToggleNavRail)"]);
    assert!(!app.pid_shell.use_rail(PidScreen::Editor));
    let _ = app.update(AppMessage::ShortcutPressed("CTRL+B".into()));
    assert!(app.pid_shell.use_rail(PidScreen::Editor));
    let _ = app.update(AppMessage::ShortcutPressed("CTRL+B".into()));
    assert!(!app.pid_shell.use_rail(PidScreen::Editor));

    // Theme toggle flips Light <-> Dark and syncs active_theme.
    let theme_before = app.pid_shell.theme;
    let published = pointer(&mut app, WINDOW, &click(at["PID_CHROME:theme"].center()));
    assert_eq!(published, ["PidShell(ToggleTheme)"]);
    assert_ne!(app.pid_shell.theme, theme_before);
    let _ = pointer(&mut app, WINDOW, &click(at["PID_CHROME:theme"].center()));
    assert_eq!(app.pid_shell.theme, theme_before);

    // Search trigger opens S09 command palette; Escape closes it.
    let published = pointer(&mut app, WINDOW, &click(at["PID_CHROME:search"].center()));
    assert_eq!(published, ["PidShell(CommandPalette(Open))"]);
    assert!(app.pid_shell.command_palette.open);
    let _ = app.update(AppMessage::PidShell(Message::CommandPalette(
        command_palette::Message::Close,
    )));
    assert!(!app.pid_shell.command_palette.open);

    // Help opens the wiki (kept, in a test build, instead of opened).
    let _ = crate::sys::launches::taken();
    let published = pointer(&mut app, WINDOW, &click(at["PID_CHROME:help"].center()));
    assert_eq!(published, ["Command(\"HELP\")"]);
    assert_eq!(
        crate::sys::launches::taken(),
        ["open https://github.com/happyrust/pid-cad/wiki"]
    );

    // The two drafting aids the status bar names are their switches.
    let (snap, ortho) = (app.snapper.snap_enabled, app.ortho_mode);
    let place = at["PID_CHROME:status:snap"].center();
    assert_eq!(
        pointer(&mut app, WINDOW, &click(place)),
        ["ToggleSnapEnabled"]
    );
    assert_eq!(app.snapper.snap_enabled, !snap);
    let place = at["PID_CHROME:status:ortho"].center();
    assert_eq!(pointer(&mut app, WINDOW, &click(place)), ["ToggleOrtho"]);
    assert_eq!(app.ortho_mode, !ortho);

    // These read-only parts never navigate.
    for part in ["server", "crumb", "avatar", "sync", "scope"] {
        let place = at[&format!("PID_CHROME:{part}")].center();
        let published = pointer(&mut app, WINDOW, &click(place));
        assert!(published.is_empty(), "{part}: {published:?}");
    }

    // A blank drawing has a missing legend standard. Its footer opens Engineering Review.
    assert!(says(&app, WINDOW, "工程校审 1 项阻断"));
    let place = drawn(&app, WINDOW)["PID_CHROME:preflight"].center();
    assert_eq!(pointer(&mut app, WINDOW, &click(place)), ["PidShell(Show(Validation))"]);
    assert_eq!(app.pid_shell.current(), Some(PidScreen::Validation));

    // After correcting the actual issue, the same widget is only an indicator again.
    let i = app.active_tab;
    crate::pid::master_data::store_in_drawing(
        &mut app.tabs[i].scene.document,
        &crate::pid::master_data::defaults("HG/T 20519"),
    );
    assert!(says(&app, WINDOW, "预检就绪 · 0 阻断"));
    let place = drawn(&app, WINDOW)["PID_CHROME:preflight"].center();
    assert!(pointer(&mut app, WINDOW, &click(place)).is_empty());
    assert_eq!(app.pid_shell.current(), Some(PidScreen::Validation));
    // And nothing in the shell is left out of this test: these are all its parts.
    let parts: Vec<&str> = at
        .keys()
        .filter_map(|id| id.strip_prefix(chrome::CHROME_BOUNDS_PREFIX))
        .collect();
    assert_eq!(
        parts,
        [
            "avatar",
            "crumb",
            "help",
            "nav",
            "nav:deliverables",
            "nav:editor",
            "nav:properties",
            "nav:validation",
            "nav_toggle",
            "preflight",
            "scope",
            "search",
            "server",
            "status",
            "status:ortho",
            "status:snap",
            "sync",
            "theme",
            "title",
            "ws:assets",
            "ws:convert",
            "ws:edit",
        ]
    );
}

/// Drawing the whole window in a test — these tests do, to learn where
/// things are — leaves the process as it was: no application, in this test
/// or another, is told that nothing renders its scene and has the warning
/// dialog put in front of it.
#[test]
fn drawing_the_window_in_a_test_puts_no_gpu_warning_up() {
    let _one = crate::headless_ui_lock();
    let mut app = shell();
    for _ in 0..5 {
        let _ = drawn(&app, WINDOW);
    }
    let _ = app.update(AppMessage::Noop);
    assert!(app.active_modal.is_none());
    assert!(app.pending_startup_modals.is_empty());
    let _ = app.update(AppMessage::ToggleOrtho);
    assert!(app.ortho_mode, "a key still reaches the application");
}

// ── The general interface in its frame ───────────────────────────────────

/// The drawing area, in window coordinates.
fn canvas(app: &OpenCADStudio, window: Size) -> Rectangle {
    let _ = drawn(app, window);
    crate::ui::wrap_bar::window_bounds(crate::app::view::VIEWPORT_CAPTURE_BOUNDS_ID)
        .expect("the drawing area reports where it is")
}

/// The lines of the drawing in front, as `(start, end)`.
fn lines(app: &OpenCADStudio) -> Vec<([f64; 2], [f64; 2])> {
    app.tabs[app.active_tab]
        .scene
        .document
        .entities()
        .filter_map(|entity| match entity {
            document::EntityType::Line(line) => {
                Some(([line.start.x, line.start.y], [line.end.x, line.end.y]))
            }
            _ => None,
        })
        .collect()
}

/// The drawing is laid out in its frame inside the shell exactly as on its
/// own in a window of that size, and the drawing area is where the frame
/// puts it.
#[test]
fn the_editor_is_laid_out_in_the_content_area_as_in_a_window_of_its_own() {
    let _one = crate::headless_ui_lock();
    let (inside, apart) = (shell(), alone());
    let in_shell = canvas(&inside, WINDOW);
    let on_its_own = canvas(&apart, CONTENT);
    assert_eq!(in_shell, on_its_own + ORIGIN);
    assert!(
        in_shell.width > 400.0 && in_shell.height > 300.0,
        "{in_shell:?}"
    );
}

/// The window after `steps`, as it is drawn then: RGBA, one pixel for each
/// logical pixel. The pointer stays where the last step left it, so what
/// hovering there shows is in the picture, and so is an overlay the steps
/// opened (a context menu).
fn picture(app: &mut OpenCADStudio, window: Size, steps: &[(Point, Pointer)]) -> Vec<u8> {
    picture_after(app, window, steps, std::time::Duration::ZERO)
}

/// [`picture`], taken once the pointer has rested for `rest` where the last
/// step left it: a tooltip that waits before it shows is in it.
fn picture_after(
    app: &mut OpenCADStudio,
    window: Size,
    steps: &[(Point, Pointer)],
    rest: std::time::Duration,
) -> Vec<u8> {
    use iced_test::core::renderer::Headless as _;
    use iced_test::core::{mouse, renderer, shell, window as core_window};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    let mut headless = headless();
    let mut cache = Cache::default();
    let mut cursor = mouse::Cursor::Unavailable;
    for (at, step) in steps {
        cursor = mouse::Cursor::Available(*at);
        let event = iced::Event::Mouse(match step {
            Pointer::Move => mouse::Event::CursorMoved { position: *at },
            Pointer::Press(button) => mouse::Event::ButtonPressed(*button),
            Pointer::Release(button) => mouse::Event::ButtonReleased(*button),
        });
        let mut messages = Vec::new();
        {
            let mut ui = UserInterface::build(root(app, window), window, cache, &mut headless);
            let _ = ui.update(
                &core_window::Headless,
                &shell::Waker::noop(),
                std::slice::from_ref(&event),
                cursor,
                &mut headless,
                &mut messages,
            );
            cache = ui.into_cache();
        }
        for message in messages {
            let _ = app.update(message);
        }
    }
    if !rest.is_zero() {
        std::thread::sleep(rest);
    }
    let mut ui = UserInterface::build(root(app, window), window, cache, &mut headless);
    // An interface lays its overlay out when it is updated, and draws none
    // it has not laid out. Twice: a tooltip whose wait is over opens on the
    // first, and is laid out by the second at the latest.
    for _ in 0..2 {
        let _ = ui.update(
            &core_window::Headless,
            &shell::Waker::noop(),
            &[iced::Event::Window(iced::window::Event::RedrawRequested(
                iced::time::Instant::now(),
            ))],
            cursor,
            &mut headless,
            &mut Vec::new(),
        );
    }
    ui.draw(
        &mut headless,
        &app.active_theme,
        &renderer::Style {
            text_color: iced::Color::WHITE,
        },
        cursor,
    );
    headless.screenshot(
        Size::new(window.width as u32, window.height as u32),
        1.0,
        iced::Color::BLACK,
    )
}

/// The pixels of `area` out of a picture of a window `window` wide.
fn cut(pixels: &[u8], window: Size, area: Rectangle) -> Vec<u8> {
    let stride = window.width as usize * 4;
    let (left, top) = (area.x as usize, area.y as usize);
    let (width, height) = (area.width as usize, area.height as usize);
    let mut out = Vec::with_capacity(width * height * 4);
    for row in top..top + height {
        let start = row * stride + left * 4;
        out.extend_from_slice(&pixels[start..start + width * 4]);
    }
    out
}

/// How many pixels of two pictures of the same size differ by more than a
/// rounding of anti-aliasing, and the box they lie in: `(left, top, right,
/// bottom)`.
fn differing(a: &[u8], b: &[u8], width: usize) -> (usize, Option<(usize, usize, usize, usize)>) {
    assert_eq!(a.len(), b.len(), "pictures of one size");
    let mut count = 0;
    let mut within: Option<(usize, usize, usize, usize)> = None;
    let (ours, theirs) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
    for (index, (one, other)) in ours.iter().zip(theirs).enumerate() {
        let (x, y) = (index % width, index / width);
        // An anti-aliased edge rasterized 208 pixels further right can come
        // out one level off in a channel (a rounded corner did), and one
        // step of its coverage off where a sample falls on its other side
        // (the corner of the command line's filled MCP button did); a thing
        // in another place differs by far more than that.
        let apart = (0..4).any(|channel| {
            let apart = one[channel].abs_diff(other[channel]);
            apart > 2 && apart > 2 + coverage_step(a, b, width, (x, y), channel)
        });
        if apart {
            count += 1;
            within = Some(match within {
                None => (x, y, x, y),
                Some((left, top, right, bottom)) => {
                    (left.min(x), top.min(y), right.max(x), bottom.max(y))
                }
            });
        }
    }
    (count, within)
}

/// One step of the rasterizer's anti-aliasing at `at` in `channel`. It
/// samples an edge four times each way in a pixel, so a sample that falls
/// on the other side of the edge moves the pixel by a sixteenth of how far
/// apart the two colours meeting there are: the spread of the channel over
/// the pixel and its neighbours, in both pictures.
fn coverage_step(a: &[u8], b: &[u8], width: usize, at: (usize, usize), channel: usize) -> u8 {
    let height = a.len() / 4 / width;
    let (mut low, mut high) = (u8::MAX, u8::MIN);
    for row in at.1.saturating_sub(1)..=(at.1 + 1).min(height - 1) {
        for column in at.0.saturating_sub(1)..=(at.0 + 1).min(width - 1) {
            for picture in [a, b] {
                let level = picture[(row * width + column) * 4 + channel];
                low = low.min(level);
                high = high.max(level);
            }
        }
    }
    (high - low).div_ceil(16)
}

/// How many pixels of `picture` are not what `before` has there, outside
/// `area`: what came up beside the thing in `area` — its tooltip, its menu —
/// and not the thing itself lighting under the pointer.
fn beside(picture: &[u8], before: &[u8], width: usize, area: Rectangle) -> usize {
    assert_eq!(picture.len(), before.len(), "pictures of one size");
    picture
        .as_chunks::<4>()
        .0
        .iter()
        .zip(before.as_chunks::<4>().0)
        .enumerate()
        .filter(|(index, (one, other))| {
            let at = Point::new((index % width) as f32 + 0.5, (index / width) as f32 + 0.5);
            !area.contains(at)
                && one
                    .iter()
                    .zip(other.iter())
                    .any(|(one, other)| one.abs_diff(*other) > 2)
        })
        .count()
}

/// With `OCS_PID_SHELL_PICTURES` naming a folder, the two pictures a
/// comparison is about are written there, for looking at.
fn keep_pictures(what: &str, in_shell: &[u8], on_its_own: &[u8]) {
    let Some(folder) = std::env::var_os("OCS_PID_SHELL_PICTURES") else {
        return;
    };
    let folder = std::path::PathBuf::from(folder);
    let name = what.replace(' ', "-");
    for (side, pixels) in [("in-shell", in_shell), ("on-its-own", on_its_own)] {
        if let Some(picture) =
            image::RgbaImage::from_raw(CONTENT.width as u32, CONTENT.height as u32, pixels.to_vec())
        {
            let _ = picture.save(folder.join(format!("{name}-{side}.png")));
        }
    }
}

/// Whatever the general interface shows in the drawing's frame — the
/// tooltip of a docked pallet, the drawing area's own menu, a dialog, and
/// what stands there while no drawing is open — it shows at the same place
/// inside the shell as on its own: the two pictures are the same, pixel for
/// pixel (to within a rounding of anti-aliasing, see `differing`), and
/// each has the thing in it. The drawing itself is not in them (a headless
/// frame has no GPU scene); where the pointer lands on it is the business
/// of the tests below.
///
/// Before the editor had its own toolbar and tabs this test held four
/// things of the general interface's bars, which the module no longer
/// draws. What became of each:
///
/// * the tooltip of a quick access button — now the tooltip of a cell of
///   the docked symbol palette, which `PIDPALETTE` still opens beside the
///   drawing: an overlay of a widget inside the frame, as that one was;
/// * the menu of a drawing's tab (an `iced_aw` overlay) — the editor's tabs
///   have no menu, and nothing in the frame opens an overlay of that kind
///   by default; how such an overlay is placed is still held by the test
///   after this one, on a list that drops from a picker;
/// * the ribbon's undo-history dropdown — there is no ribbon; the dropdown
///   the editor has is the connector tool's, outside the frame, and
///   `pid_editor_screen` presses its rows;
/// * the Start page — the editor shows none; what stands in its place is
///   compared here.
#[test]
fn what_the_editor_shows_is_drawn_in_the_frame_where_a_window_of_its_own_draws_it() {
    let _one = crate::headless_ui_lock();
    let (mut inside, mut apart) = (shell(), alone());
    let frame = rect(ORIGIN.x, ORIGIN.y, CONTENT.width, CONTENT.height);
    let whole = rect(0.0, 0.0, CONTENT.width, CONTENT.height);
    let width = CONTENT.width as usize;
    // One frame each first: the corner widgets of the drawing area go by
    // what the frame before measured.
    let _ = drawn(&apart, CONTENT);
    let _ = drawn(&inside, WINDOW);

    let compare = |inside: &mut OpenCADStudio,
                   apart: &mut OpenCADStudio,
                   what: &str,
                   steps: &[(Point, Pointer)]| {
        let shifted: Vec<(Point, Pointer)> = steps
            .iter()
            .map(|(at, step)| (*at + ORIGIN, *step))
            .collect();
        let in_shell = cut(&picture(inside, WINDOW, &shifted), WINDOW, frame);
        let on_its_own = cut(&picture(apart, CONTENT, steps), CONTENT, whole);
        keep_pictures(what, &in_shell, &on_its_own);
        let (count, within) = differing(&in_shell, &on_its_own, width);
        assert_eq!(count, 0, "{what}: {count} pixels differ, within {within:?}");
        on_its_own
    };
    // That a picture shows what it is said to show: it is not the picture
    // taken before the thing was brought up.
    let shows = |picture: &[u8], before: &[u8], what: &str| {
        let (count, _) = differing(picture, before, width);
        assert!(
            count > 500,
            "{what} is in the picture ({count} pixels of it)"
        );
    };

    // As it starts.
    let plain = compare(&mut inside, &mut apart, "plain", &[]);

    // The symbol palette docked beside the drawing, and the tooltip of one
    // of its cells with the pointer on it.
    for app in [&mut inside, &mut apart] {
        let _ = app.dispatch_command("PIDPALETTE");
    }
    let cells = drawn(&apart, CONTENT);
    let (id, cell) = cells
        .iter()
        .find(|(id, _)| id.starts_with(crate::ui::window::pid_palette::CELL_BOUNDS_PREFIX))
        .map(|(id, cell)| (id.clone(), *cell))
        .unwrap_or_else(|| {
            panic!(
                "the palette is docked beside the drawing: {:?}",
                cells.keys().collect::<Vec<_>>()
            )
        });
    assert_eq!(drawn(&inside, WINDOW)[&id], cell + ORIGIN);
    let docked = compare(&mut inside, &mut apart, "docked palette", &[]);
    shows(&docked, &plain, "the docked palette");
    let tooltip = compare(
        &mut inside,
        &mut apart,
        "tooltip",
        &[(cell.center(), Pointer::Move)],
    );
    let shown = beside(&tooltip, &docked, width, cell);
    assert!(
        shown > 100,
        "the tooltip is in the picture ({shown} pixels of it beside the cell)"
    );
    for app in [&mut inside, &mut apart] {
        let _ = app.dispatch_command("PIDPALETTE");
    }

    // The drawing area's own menu, open at a point of the drawing area as a
    // right-click there leaves it.
    for app in [&mut inside, &mut apart] {
        let selection = &app.tabs[app.active_tab].scene.selection;
        selection.borrow_mut().menu.open(Point::new(300.0, 200.0));
    }
    let menu = compare(&mut inside, &mut apart, "canvas menu", &[]);
    shows(&menu, &plain, "the drawing area's menu");
    for app in [&mut inside, &mut apart] {
        let selection = &app.tabs[app.active_tab].scene.selection;
        selection.borrow_mut().menu.close();
    }

    // A dialog.
    for app in [&mut inside, &mut apart] {
        let _ = app.dispatch_command("DWGPROPS");
        assert!(app.active_modal.is_some(), "the dialog is up");
    }
    let dialog = compare(&mut inside, &mut apart, "dialog", &[]);
    shows(&dialog, &plain, "the dialog");
    for app in [&mut inside, &mut apart] {
        let _ = app.update(AppMessage::CloseModal);
        assert!(app.active_modal.is_none());
    }

    // No drawing: what the editor shows where the general interface has
    // its Start page.
    for app in [&mut inside, &mut apart] {
        let _ = app.update(AppMessage::TabSwitch(0));
        assert!(app.tabs[app.active_tab].is_start);
    }
    let empty = compare(&mut inside, &mut apart, "no drawing", &[]);
    shows(&empty, &plain, "what stands for a drawing");
}

/// An overlay of something in a frame — the list that drops from a picker,
/// which is drawn above the window like a context menu or a tooltip — opens
/// where it opens in a window of its own, and takes the pointer there.
#[test]
fn an_overlay_of_what_is_in_a_frame_opens_where_it_would_in_a_window_of_its_own() {
    use iced::widget::{column, container, pick_list, row, Space};
    use iced::{Element, Fill};
    use iced_test::core::renderer::Headless as _;
    use iced_test::core::{mouse, renderer, shell, window as core_window};
    use iced_test::runtime::user_interface::{Cache, UserInterface};

    let _one = crate::headless_ui_lock();
    const INNER: Size = Size::new(392.0, 356.0);
    const OUTER: Size = Size::new(INNER.width + ORIGIN.x, INNER.height + ORIGIN.y);
    fn picker<'a>() -> Element<'a, AppMessage> {
        container(
            pick_list(Some("alpha"), ["alpha", "beta", "gamma"], |name: &&str| {
                (*name).to_owned()
            })
            .on_select(|picked| AppMessage::Command(picked.to_owned()))
            .width(160),
        )
        .padding(42)
        .width(Fill)
        .height(Fill)
        .into()
    }
    fn framed<'a>() -> Element<'a, AppMessage> {
        column![
            Space::new().height(ORIGIN.y),
            row![Space::new().width(ORIGIN.x), rebase::Rebase::new(picker())],
        ]
        .into()
    }
    // The picture after `steps`, and what the widgets published.
    fn after(
        view: fn() -> Element<'static, AppMessage>,
        size: Size,
        steps: &[(Point, Pointer)],
    ) -> (Vec<u8>, Vec<String>) {
        let mut headless = headless();
        let mut cache = Cache::default();
        let mut cursor = mouse::Cursor::Unavailable;
        let mut published = Vec::new();
        for (at, step) in steps {
            cursor = mouse::Cursor::Available(*at);
            let event = iced::Event::Mouse(match step {
                Pointer::Move => mouse::Event::CursorMoved { position: *at },
                Pointer::Press(button) => mouse::Event::ButtonPressed(*button),
                Pointer::Release(button) => mouse::Event::ButtonReleased(*button),
            });
            let mut messages = Vec::new();
            let mut ui = UserInterface::build(view(), size, cache, &mut headless);
            let _ = ui.update(
                &core_window::Headless,
                &shell::Waker::noop(),
                std::slice::from_ref(&event),
                cursor,
                &mut headless,
                &mut messages,
            );
            cache = ui.into_cache();
            published.extend(messages.iter().map(|message| format!("{message:?}")));
        }
        let mut ui = UserInterface::build(view(), size, cache, &mut headless);
        // An interface lays its overlay out when it is updated, and draws
        // none it has not laid out.
        let _ = ui.update(
            &core_window::Headless,
            &shell::Waker::noop(),
            &[iced::Event::Window(iced::window::Event::RedrawRequested(
                iced::time::Instant::now(),
            ))],
            cursor,
            &mut headless,
            &mut Vec::new(),
        );
        ui.draw(
            &mut headless,
            &iced::Theme::Dark,
            &renderer::Style {
                text_color: iced::Color::WHITE,
            },
            cursor,
        );
        let pixels = headless.screenshot(
            Size::new(size.width as u32, size.height as u32),
            1.0,
            iced::Color::BLACK,
        );
        (pixels, published)
    }

    let frame = rect(ORIGIN.x, ORIGIN.y, INNER.width, INNER.height);
    let on_picker = Point::new(100.0, 57.0);
    // The second row of the open list, a row below the picker.
    let on_row = Point::new(100.0, 57.0 + 62.0);
    for (what, steps) in [
        ("closed", vec![]),
        ("open", click(on_picker).to_vec()),
        ("picked", [click(on_picker), click(on_row)].concat()),
    ] {
        let shifted: Vec<(Point, Pointer)> = steps
            .iter()
            .map(|(at, step)| (*at + ORIGIN, *step))
            .collect();
        let (alone, said_alone) = after(picker, INNER, &steps);
        let (in_frame, said_in_frame) = after(framed, OUTER, &shifted);
        let (count, within) =
            differing(&cut(&in_frame, OUTER, frame), &alone, INNER.width as usize);
        assert_eq!(count, 0, "{what}: {count} pixels differ, within {within:?}");
        assert_eq!(said_in_frame, said_alone, "{what}");
        if what == "open" {
            let (closed, _) = after(picker, INNER, &[]);
            let (list, _) = differing(&alone, &closed, INNER.width as usize);
            assert!(
                list > 500,
                "the open list is in the picture ({list} pixels)"
            );
        }
        if what == "picked" {
            assert_eq!(
                said_alone.len(),
                1,
                "a row of the list was picked: {said_alone:?}"
            );
        }
    }
}

/// Picking an object, selecting by a window and snapping to an end point
/// are the same with the shell around the editor as without, the pointer
/// being at the same place of the drawing area.
///
/// Two things are held. What the drawing area is told — every message its
/// widgets publish for a click on an object and for a window dragged round
/// it, with the positions they carry — is the same in both, which is all
/// that picking and selecting go by. (Whether the object ends up selected is
/// not asked here: a headless frame builds no pick geometry, and the count
/// is none in both.) And snapping is asked outright: a line begun a few
/// pixels off another's end starts on that end.
#[test]
fn selecting_and_snapping_in_the_shell_are_what_they_are_without_it() {
    let _one = crate::headless_ui_lock();
    let (mut inside, mut apart) = (shell(), alone());
    let area = canvas(&apart, CONTENT);
    // On whole pixels, as a pointer is: the frame starts on a whole pixel,
    // so the place in the frame is then the same number in both, to the bit
    // (a fraction would come back from the shift a rounding of `f32` off).
    let at = |fx: f32, fy: f32| {
        Point::new(
            (area.x + area.width * fx).round(),
            (area.y + area.height * fy).round(),
        )
    };
    let left = iced::mouse::Button::Left;

    let mut results = Vec::new();
    for (app, window, shift) in [
        (&mut apart, CONTENT, iced::Vector::ZERO),
        (&mut inside, WINDOW, ORIGIN),
    ] {
        app.ortho_mode = false;
        // A line by two clicks, with nothing pulling the points.
        app.snapper.snap_enabled = false;
        let _ = app.dispatch_command("LINE");
        let _ = pointer(app, window, &click(at(0.3, 0.4) + shift));
        let _ = pointer(app, window, &click(at(0.7, 0.6) + shift));
        let _ = app.update(AppMessage::CommandEscape);
        app.finish_all_pending_history();

        // Picking it: a click on its middle.
        let pick = pointer(app, window, &click(at(0.5, 0.5) + shift));
        let _ = app.update(AppMessage::CommandEscape);

        // A window round it, corner to corner with the button held.
        let window_drag = pointer(
            app,
            window,
            &[
                (at(0.2, 0.3) + shift, Pointer::Move),
                (at(0.2, 0.3) + shift, Pointer::Press(left)),
                (at(0.5, 0.5) + shift, Pointer::Move),
                (at(0.8, 0.7) + shift, Pointer::Move),
                (at(0.8, 0.7) + shift, Pointer::Release(left)),
            ],
        );
        let _ = app.update(AppMessage::CommandEscape);

        // A second line begun a few pixels off the first one's end, with
        // object snap on.
        app.snapper.snap_enabled = true;
        let near = at(0.7, 0.6) + iced::Vector::new(3.0, 2.0);
        let _ = app.dispatch_command("LINE");
        let _ = pointer(app, window, &click(near + shift));
        let _ = pointer(app, window, &click(at(0.5, 0.8) + shift));
        let _ = app.update(AppMessage::CommandEscape);
        app.finish_all_pending_history();
        results.push((pick, window_drag, lines(app)));
    }
    assert_eq!(results[1], results[0], "in the shell, and on its own");
    let (pick, window_drag, drawn_lines) = &results[0];
    // The drawing area was told of the press, the moves and the release,
    // each with where it happened.
    assert!(pick.len() >= 3, "{pick:?}");
    assert!(window_drag.len() >= 4, "{window_drag:?}");
    assert!(
        window_drag
            .iter()
            .any(|message| message.contains("Move") && message.contains("Point")),
        "{window_drag:?}"
    );
    assert_eq!(drawn_lines.len(), 2, "{drawn_lines:?}");
    assert_eq!(
        drawn_lines[1].0, drawn_lines[0].1,
        "the second line starts on the first one's end: it snapped"
    );
}

/// A point picked on the canvas is the same point of the drawing with the
/// shell around the editor as without: a line drawn by two clicks.
#[test]
fn a_point_picked_in_the_shell_is_the_point_picked_without_it() {
    let _one = crate::headless_ui_lock();
    let (mut inside, mut apart) = (shell(), alone());
    let area = canvas(&apart, CONTENT);
    // On whole pixels, as a pointer is (see the test above).
    let from = Point::new(
        (area.x + area.width * 0.3).round(),
        (area.y + area.height * 0.4).round(),
    );
    let to = Point::new(
        (area.x + area.width * 0.7).round(),
        (area.y + area.height * 0.6).round(),
    );

    for (app, window, shift) in [
        (&mut apart, CONTENT, iced::Vector::ZERO),
        (&mut inside, WINDOW, ORIGIN),
    ] {
        // Neither aid may pull the picked point.
        app.snapper.snap_enabled = false;
        app.ortho_mode = false;
        let _ = app.dispatch_command("LINE");
        let _ = pointer(app, window, &click(from + shift));
        let _ = pointer(app, window, &click(to + shift));
        let _ = app.update(AppMessage::CommandEscape);
        app.finish_all_pending_history();
    }
    let (drawn_apart, drawn_inside) = (lines(&apart), lines(&inside));
    assert_eq!(drawn_apart.len(), 1, "{drawn_apart:?}");
    assert_eq!(drawn_inside, drawn_apart);
    let ([x0, y0], [x1, y1]) = drawn_apart[0];
    assert!(
        (x1 - x0).abs() > 1e-6 && (y1 - y0).abs() > 1e-6,
        "a real line"
    );
}

/// Optional capture helper for #45 side-by-side design/implementation
/// comparison: when `OCS_PID_SHELL_SNAPSHOT_DIR` is set, writes real headless
/// rendered PNGs (`app-editor-dark.png`, `app-editor-light.png`,
/// `app-editor-readonly-dark.png`) at the design's 1600x1000 frame size.
#[test]
fn pid_shell_snapshot_capture_when_requested() {
    let Some(dir) = std::env::var_os("OCS_PID_SHELL_SNAPSHOT_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    let _one = crate::headless_ui_lock();

    let save_shot = |name: &str, app: &mut OpenCADStudio| {
        let pixels = picture(app, WINDOW, &[]);
        let img = image::RgbaImage::from_raw(WINDOW.width as u32, WINDOW.height as u32, pixels)
            .expect("valid RGBA frame");
        img.save(dir.join(name)).expect("write screenshot PNG");
    };

    // 1. Connected collaborative editor (dark)
    let mut app = shell();
    let _ = app.dispatch_command("COLORTHEME 0");
    app.collab.server_url = "ws://127.0.0.1:3240/ws".to_owned();
    app.collab.user_id = "u1".to_owned();
    app.collab.display_name = "王工".to_owned();
    app.collab.drawing_id = "PID-1001-01".to_owned();
    app.collab.connected = true;
    app.collab.session_id = Some("s-u1".to_owned());
    app.collab.base_revision = 128;
    app.collab.peers = vec![
        crate::app::collab::PeerInfo {
            session_id: "s-u2".to_owned(),
            user_id: "u2".to_owned(),
            display_name: "李工".to_owned(),
            disconnected: false,
            hold_until: None,
        },
        crate::app::collab::PeerInfo {
            session_id: "s-u3".to_owned(),
            user_id: "u3".to_owned(),
            display_name: "赵工".to_owned(),
            disconnected: false,
            hold_until: None,
        },
    ];
    app.collab.claims.insert("P-1001A".to_owned(), "u2".to_owned());
    app.collab.claims.insert("XV-1012".to_owned(), "u1".to_owned());
    save_shot("app-editor-dark.png", &mut app);

    // 2. Connected collaborative editor (light)
    let _ = app.dispatch_command("COLORTHEME 1");
    save_shot("app-editor-light.png", &mut app);

    // 3. Read-only collaborative editor (dark)
    let _ = app.dispatch_command("COLORTHEME 0");
    app.collab.readonly = true;
    app.collab.readonly_level = Some("state".to_owned());
    app.collab.readonly_reason = Some("图纸处于「单人编辑」，当前会话只读".to_owned());
    app.collab.readonly_holder = Some("s-u2".to_owned());
    save_shot("app-editor-readonly-dark.png", &mut app);

    // 4. Stage 1 & v2.2 Light Design Parity Snapshots
    let mut light_app = launched(false, WINDOW);
    let _ = light_app.dispatch_command("COLORTHEME 1");
    let _ = light_app.show_pid_screen(PidScreen::Editor);
    let _ = light_app.dispatch_command("PIDPIPE 100,200 320,200");
    let _ = light_app.dispatch_command("PIDINSERT valve 210,200");
    save_shot("e01-editor-light.png", &mut light_app);

    let _ = light_app.show_pid_screen(PidScreen::BatchConvert);
    save_shot("s01-batch-empty.png", &mut light_app);

    light_app.pid_shell.batch_convert.batch_label = "示例装置 · 急冷油工段".to_owned();
    light_app.pid_shell.batch_convert.results = vec![
        super::batch_convert::BatchSheetRow {
            path: std::path::PathBuf::from("PID-1001-01.dwg"),
            file_name: "PID-1001-01.dwg".to_owned(),
            format_tag: "DWG".to_owned(),
            drawing_number: "PID-1001-01".to_owned(),
            drawing_title: "急冷油循环系统".to_owned(),
            symbol_count: 68,
            high_count: 68,
            medium_count: 0,
            low_count: 0,
            fallback_count: 0,
            pipe_runs: 18,
            nozzle_count: 8,
            duplicate_count: 0,
            recognized_tags: vec!["V-1001".to_owned(), "P-1001A".to_owned()],
            recognized_lines: vec!["QO-1001-200-B1A".to_owned()],
            strict_ok: true,
            error: None,
        },
        super::batch_convert::BatchSheetRow {
            path: std::path::PathBuf::from("PID-1001-02.dxf"),
            file_name: "PID-1001-02.dxf".to_owned(),
            format_tag: "DXF".to_owned(),
            drawing_number: "PID-1001-02".to_owned(),
            drawing_title: "急冷油分离塔".to_owned(),
            symbol_count: 54,
            high_count: 48,
            medium_count: 4,
            low_count: 2,
            fallback_count: 0,
            pipe_runs: 14,
            nozzle_count: 6,
            duplicate_count: 1,
            recognized_tags: vec!["T-1002".to_owned(), "XV-1012".to_owned()],
            recognized_lines: vec!["QO-1002-150-B1A".to_owned()],
            strict_ok: false,
            error: None,
        },
    ];
    save_shot("s02-batch-results.png", &mut light_app);

    let _ = light_app.show_pid_screen(PidScreen::Review);
    save_shot("s03-review.png", &mut light_app);

    let _ = light_app.show_pid_screen(PidScreen::SppidFiles);
    light_app.pid_shell.sppid_files.mode = super::sppid_files::SppidMode::Empty;
    save_shot("s06-sppid-empty.png", &mut light_app);

    let _ = light_app.show_pid_screen(PidScreen::AssetSymbols);
    save_shot("a01-assets.png", &mut light_app);
    let _ = light_app.update(AppMessage::PidShell(Message::AssetsStudio(
        assets_studio::Message::QueryChanged("gate_valve".to_owned()),
    )));
    save_shot("a01-valve-gradient.png", &mut light_app);
    let _ = light_app.update(AppMessage::PidShell(Message::ToggleTheme));
    save_shot("a01-valve-dark.png", &mut light_app);
}

#[test]
fn desktop_workspaces_and_theme_control_remain_reachable_at_small_widths() {
    let _guard = crate::headless_ui_lock();
    for width in [854., 1024., 1280., 1600.] {
        let size = Size::new(width, 576.);
        let mut app = launched(false, size);
        for route in [
            PidScreen::BatchConvert,
            PidScreen::AssetRules,
            PidScreen::Editor,
        ] {
            assert!(app.show_pid_screen(route));
            let at = drawn(&app, size);
            let nav = at["PID_CHROME:nav"];
            assert_eq!(nav.y, 0.);
            assert_eq!(nav.height, size.height);
            let title = at["PID_CHROME:title"];
            assert_eq!(title.x, nav.width);
            let mut previous = title.x;
            for id in ["ws:convert", "ws:edit", "ws:assets", "search"] {
                let b = at[&format!("PID_CHROME:{id}")];
                assert!(
                    b.x >= previous
                        && b.x + b.width <= size.width
                        && b.width >= 24.
                        && b.height >= 24.
                        && b.y + b.height <= title.height,
                    "{route:?} {width} {id} {b:?}"
                );
                previous = b.x + b.width;
            }
            for id in ["theme", "help", "nav_toggle"] {
                let b = at[&format!("PID_CHROME:{id}")];
                assert!(
                    b.x >= 0.
                        && b.x + b.width <= width
                        && b.y >= 0.
                        && b.y + b.height <= size.height
                        && b.width >= 24.
                        && b.height >= 24.,
                    "{route:?} {width} {id} {b:?}"
                );
            }
            if route == PidScreen::AssetRules {
                let b = at["PID_ASSETS:rules:validation"];
                assert!(
                    b.width >= 116. && b.height <= 38. && b.x + b.width <= width,
                    "{width} {b:?}"
                );
                assert_eq!(pointer(&mut app, size, &click(b.center())).len(), 1);
                assert_eq!(app.pid_shell.current(), Some(PidScreen::Validation));
            }
        }
    }
}

#[test]
fn desktop_theme_selection_preserves_screen_nav_and_document() {
    let _guard = crate::headless_ui_lock();
    let mut app = shell();
    let tab = app.active_tab;
    let frame = app.win_size;
    for polarity in [PidTheme::Dark, PidTheme::Light] {
        let at = drawn(&app, WINDOW);
        let messages = pointer(&mut app, WINDOW, &click(at["PID_CHROME:theme"].center()));
        assert_eq!(messages.len(), 1);
        assert_eq!(app.pid_shell.theme, polarity);
        assert_eq!(PidTheme::from_iced(&app.active_theme), polarity);
        assert_eq!(app.pid_shell.current(), Some(PidScreen::Editor));
        assert_eq!(app.active_tab, tab);
        assert_eq!(frame, app.win_size);
        assert!(!app.pid_shell.use_rail(PidScreen::Editor));
    }
}

#[test]
fn desktop_status_filters_retain_source_indices_and_respect_empty_results() {
    use batch_convert::{BatchFacet, BatchSheetRow};
    let _guard = crate::headless_ui_lock();
    let mut app = shell();
    assert!(app.show_pid_screen(PidScreen::BatchConvert));
    for index in 0..3 {
        let name = format!("管道仪表流程图第{index}套设备与公用工程系统-长图号-A0-{index}.dxf");
        app.pid_shell.batch_convert.results.push(BatchSheetRow {
            path: name.clone().into(),
            file_name: name,
            format_tag: "DXF".into(),
            drawing_number: format!("N-{index}"),
            drawing_title: "设备与公用工程".into(),
            symbol_count: 10,
            high_count: 10 - index,
            medium_count: index,
            low_count: 0,
            fallback_count: usize::from(index == 2),
            pipe_runs: 2,
            nozzle_count: 0,
            duplicate_count: 0,
            recognized_tags: vec![],
            recognized_lines: vec![],
            strict_ok: false,
            error: None,
        });
    }
    for width in [854., 1024., 1600.] {
        let size = Size::new(width, 720.);
        let _ = app.update(AppMessage::WindowResized(width, 720.));
        let at = drawn(&app, size);
        let key = at["PID_BATCH:facet:HasFallback"];
        assert_eq!(pointer(&mut app, size, &click(key.center())).len(), 1);
        assert_eq!(app.pid_shell.batch_convert.facet, BatchFacet::HasFallback);
        let after = drawn(&app, size);
        assert!(!after.contains_key("PID_BATCH:review:0"));
        assert!(!after.contains_key("PID_BATCH:review:1"));
        let target = after["PID_BATCH:review:2"];
        assert!(
            target.x > key.x + key.width && target.x + target.width <= width && target.width >= 48.
        );
        let _ = app.update(AppMessage::PidShell(Message::ToggleTheme));
        assert_eq!(app.pid_shell.batch_convert.facet, BatchFacet::HasFallback);
        app.pid_shell.batch_convert.search_query = "unmatched".into();
        assert!(says(&app, size, "当前筛选条件下无匹配图纸"));
        app.pid_shell.batch_convert.search_query.clear();
    }
}

#[test]
fn desktop_narrow_review_and_canvas_keep_all_actions_on_one_line() {
    let _guard = crate::headless_ui_lock();
    for width in [854., 910., 1024., 1174., 1280., 1600.] {
        let size = Size::new(width, 480.);
        let mut app = launched(false, size);
        let name = format!("{}-EQUIPMENT-000003.dxf", "合成窄窗测试长图名".repeat(8));
        app.tabs[app.active_tab].current_path = Some(name.into());
        for _ in 0..2 {
            assert!(app.show_pid_screen(PidScreen::Review));
            let at = drawn(&app, size);
            let export = at["PID_REVIEW:export"];
            let edit = at["PID_REVIEW:edit"];
            assert!(export.x + export.width <= edit.x && edit.x + edit.width <= width);
            for b in [export, edit] {
                assert!(
                    b.height >= 24. && b.height <= 34. && b.width >= 44.,
                    "{width} {b:?}"
                );
            }
            assert_eq!(pointer(&mut app, size, &click(edit.center())).len(), 1);
            assert_eq!(app.pid_shell.current(), Some(PidScreen::Editor));
            let at = drawn(&app, size);
            let mut right = chrome::NAV_WIDTH + editor::PALETTE_WIDTH;
            for id in ["Flow", "Isolation", "Revision"] {
                let b = at[&editor::part(&format!("overlay:{id}"))];
                assert!(
                    b.x >= right && b.width >= 30. && b.height >= 22. && b.height < 30.,
                    "{width} {id} {b:?}"
                );
                right = b.x + b.width;
            }
            assert!(right <= width - editor::INSPECTOR_WIDTH);
            for id in ["save", "export_dual", "back_convert"] {
                let b = at[&editor::part(id)];
                assert!(
                    b.width >= 42. && b.height <= 30. && b.x + b.width <= width,
                    "{id} {width} {b:?}"
                );
            }
            let _ = app.update(AppMessage::PidShell(Message::ToggleTheme));
        }
    }
}

#[test]
fn desktop_library_symbols_keep_identity_ports_and_selection_in_both_modes() {
    let _guard = crate::headless_ui_lock();
    let mut app = shell();
    let Some((category, symbol)) = app
        .pid_symbols
        .categories()
        .iter()
        .find_map(|category| category.symbols.first().map(|symbol| (category, symbol)))
    else {
        panic!("expected built-in symbol");
    };
    let block = crate::pid::symbols::block_name(&category.id, &symbol.id);
    let preview = serde_json::to_value((&symbol.geometry, &symbol.ports)).unwrap();
    let id = symbol.id.clone();
    assert!(app.show_pid_screen(PidScreen::AssetSymbols));
    let _ = app.update(AppMessage::PidShell(Message::AssetsStudio(
        assets_studio::Message::QueryChanged(id.clone()),
    )));
    for width in [854., 1280., 1600.] {
        let size = Size::new(width, 576.);
        let _ = app.update(AppMessage::WindowResized(width, size.height));
        let at = drawn(&app, size);
        let item = at[&format!("PID_ASSETS:symbol:{block}")];
        assert_eq!(pointer(&mut app, size, &click(item.center())).len(), 1);
        for _ in 0..2 {
            let at = drawn(&app, size);
            let preview_box = at["PID_ASSETS:preview"];
            let insert = at["PID_ASSETS:insert"];
            assert!(
                insert.x + insert.width <= width && insert.width >= 95. && insert.height <= 34.
            );
            assert!(
                preview_box.y >= insert.y + insert.height
                    && preview_box.width >= 360.
                    && preview_box.height >= 140.
            );
            assert!(says(&app, size, &id));
            let _ = app.update(AppMessage::PidShell(Message::ToggleTheme));
            assert_eq!(
                app.pid_shell.assets_studio.selected_symbol.as_ref(),
                Some(&block)
            );
            let sym = app
                .pid_symbols
                .categories()
                .iter()
                .flat_map(|c| c.symbols.iter())
                .find(|s| s.id == id)
                .unwrap();
            assert_eq!(
                serde_json::to_value((&sym.geometry, &sym.ports)).unwrap(),
                preview
            );
        }
    }
}

#[test]
fn desktop_scaled_layout_snapshots() {
    use iced_test::core::{mouse, renderer, renderer::Headless as _};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    let Some(dir) = std::env::var_os("OCS_PID_SCALE_SNAPSHOT_DIR") else {
        return;
    };
    let _guard = crate::headless_ui_lock();
    let dir = std::path::PathBuf::from(dir).join("scale");
    std::fs::create_dir_all(&dir).unwrap();
    let mut renderer = headless();
    let mut app = shell();
    let current = app.active_tab;
    app.tabs[current].current_path =
        Some("合成设备与公用工程系统-循环冷却水泵组-第0007号图纸-P-1001-A.dxf".into());
    for (w, h) in [(1280u32, 720u32), (1600, 1000), (1920, 1080)] {
        for scale in [1.0_f32, 1.25, 1.5] {
            let size = Size::new(w as f32 / scale, h as f32 / scale);
            let _ = app.update(AppMessage::WindowResized(size.width, size.height));
            for mode in ["gradient", "dark"] {
                for route in [
                    PidScreen::BatchConvert,
                    PidScreen::LegendMapping,
                    PidScreen::Review,
                    PidScreen::SppidFiles,
                    PidScreen::Editor,
                    PidScreen::Properties,
                    PidScreen::Validation,
                    PidScreen::Deliverables,
                    PidScreen::AssetSymbols,
                    PidScreen::AssetFrames,
                    PidScreen::AssetRules,
                ] {
                    assert!(app.show_pid_screen(route));
                    for layer in [false, true] {
                        let name = match (route, layer) {
                            (_, false) => route.id(),
                            (PidScreen::BatchConvert, true) => {
                                let _ = app.update(AppMessage::PidShell(Message::CommandPalette(
                                    command_palette::Message::Open,
                                )));
                                "command-palette"
                            }
                            (PidScreen::AssetSymbols, true) => {
                                let _ = app.update(AppMessage::PidShell(Message::AssetsStudio(
                                    assets_studio::Message::OpenNewSymbol,
                                )));
                                "symbol-editor"
                            }
                            _ => continue,
                        };
                        {
                            crate::ui::wrap_bar::forget_bounds("");
                            let mut ui = UserInterface::build(
                                app.view_main(),
                                size,
                                Cache::default(),
                                &mut renderer,
                            );
                            ui.draw(
                                &mut renderer,
                                &app.active_theme,
                                &renderer::Style {
                                    text_color: app.active_theme.palette().background.base.text,
                                },
                                mouse::Cursor::Unavailable,
                            );
                            let pixels = renderer.screenshot(
                                iced::Size::new(w, h),
                                scale,
                                iced::Color::BLACK,
                            );
                            let file = dir
                                .join(format!("{w}x{h}-{}-{mode}-{name}", (scale * 100.) as u32));
                            image::RgbaImage::from_raw(w, h, pixels)
                                .unwrap()
                                .save(file.with_extension("png"))
                                .unwrap();
                            let bounds: BTreeMap<_, _> = crate::ui::wrap_bar::recorded_bounds()
                                .into_iter()
                                .filter(|(key, _)| key.starts_with("PID_"))
                                .map(|(key, b)| (key, [b.x, b.y, b.width, b.height]))
                                .collect();
                            std::fs::write(
                                file.with_extension("json"),
                                serde_json::to_vec(&bounds).unwrap(),
                            )
                            .unwrap();
                        }
                        if layer {
                            let close = if route == PidScreen::BatchConvert {
                                Message::CommandPalette(command_palette::Message::Close)
                            } else {
                                Message::AssetsStudio(assets_studio::Message::CloseEditor)
                            };
                            let _ = app.update(AppMessage::PidShell(close));
                        }
                    }
                }
                let _ = app.update(AppMessage::PidShell(Message::ToggleTheme));
            }
        }
    }
}

#[test]
fn ui287_view_switches_are_reachable_and_independent() {
    let _guard = crate::headless_ui_lock();
    let mut app = launched(false, WINDOW);
    let mut wide = false;
    let mut paired = false;
    for (w, h) in [
        (854., 480.),
        (1024., 576.),
        (1280., 800.),
        (1536., 864.),
        (1600., 1000.),
    ] {
        let size = Size::new(w, h);
        let _ = app.update(AppMessage::WindowResized(w, h));
        for _ in 0..2 {
            for (screen, id, a, b, state) in [
                (
                    PidScreen::Editor,
                    "PID_EDITOR:",
                    "标准绘图",
                    "宽画布",
                    &mut wide,
                ),
                (
                    PidScreen::Review,
                    "PID_REVIEW:",
                    "清单定位",
                    "并排对照",
                    &mut paired,
                ),
            ] {
                assert!(app.show_pid_screen(screen));
                let before = app.active_tab;
                let theme = app.pid_shell.theme;
                let modified = app.tabs[before].dirty;
                let revision = app.tabs[before].edit_revision;
                let undo = app.tabs[before].history.undo_stack.len();
                for step in 0..2 {
                    crate::ui::wrap_bar::forget_bounds(id);
                    let at = drawn(&app, size);
                    let lookup = |k: &str| {
                        *at.get(&format!("{id}{k}"))
                            .unwrap_or_else(|| panic!("missing {id}{k} at {w}×{h}"))
                    };
                    let first = lookup("view:a");
                    let other = lookup("view:b");
                    let marker = lookup("view:active");
                    assert!(says(&app, size, a) && says(&app, size, b));
                    assert!(
                        first.x >= chrome::NAV_WIDTH
                            && first.x + first.width <= other.x
                            && first.y == other.y
                            && other.x + other.width <= w
                            && other.y + other.height <= chrome::TITLE_BAR_HEIGHT + 44.0,
                        "{screen:?} {w} {first:?} {other:?}"
                    );
                    assert!(
                        first.width >= 50.
                            && other.width >= 50.
                            && first.height >= 22.
                            && other.height >= 22.
                    );
                    assert_eq!(marker, if *state { other } else { first });
                    if step == 0 {
                        let b = if *state { first } else { other };
                        assert_eq!(pointer(&mut app, size, &click(b.center())).len(), 1);
                        *state = !*state;
                    }
                    assert_eq!(app.active_tab, before);
                    assert_eq!(app.pid_shell.current(), Some(screen));
                    assert_eq!(app.pid_shell.theme, theme);
                    assert_eq!(app.tabs[before].dirty, modified);
                    assert_eq!(app.tabs[before].edit_revision, revision);
                    assert_eq!(app.tabs[before].history.undo_stack.len(), undo);
                }
            }
            let _ = app.update(AppMessage::PidShell(Message::ToggleTheme));
        }
    }
}
