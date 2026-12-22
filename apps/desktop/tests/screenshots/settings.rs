//! The settings sheet, the About window and the update notice.

use coco_mcp::actions::{
    Call, CommandPalette, OpenSettings, ShowResources, ToggleDisplayNames, ToggleResponse,
    ToggleTheme,
};
use coco_mcp::state::{AppState, Mode, Screen};
use coco_mcp::update::Update;
use coco_mcp::views::Workspace;
use coco_update::{Channel, State};
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Action, AppContext as _, Entity, HeadlessAppContext, WindowHandle, px, size};

use crate::demo::demo_state;
use crate::harness::{context, out_dir, press_in, snap};

/// Draws the About window, opened through the same call the ⌘K entry makes.
pub(crate) fn about_window(dark: bool, name: &str) {
    let mut cx = context();
    if !dark {
        cx.update(|cx| coco_mcp::theme::set_dark(false, None, cx));
    }
    let handle = cx
        .update(|cx| coco_mcp::views::about::open(None, cx))
        .expect("About window opens");
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("about").is_some());
        assert!(window.try_find("source-code").is_some());
        assert!(window.try_find("report-issue").is_some());
    })
    .unwrap();
    let image = cx
        .capture_screenshot(handle.into())
        .expect("Metal rendering");
    let path = out_dir().join(format!("{name}.png"));
    image.save(&path).unwrap();
    eprintln!("wrote {}", path.display());
}

/// Returns the main window over `state`, for the Settings sheet to open in.
fn settings_main(cx: &mut HeadlessAppContext, state: &Entity<AppState>) -> WindowHandle<Root> {
    cx.open_window(size(px(1200.), px(760.)), |window, cx| {
        let workspace = cx.new(|cx| Workspace::new(state.clone(), window, cx));
        cx.new(|cx| Root::new(workspace, window, cx))
    })
    .unwrap()
}

/// Opens the sheet from the title bar's button.
fn open_settings_sheet(cx: &mut HeadlessAppContext, main: WindowHandle<Root>) {
    cx.update_window(main.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("open-settings").is_some(), "the button");
        window.click("open-settings", cx);
        window.render_frame(cx);
        assert!(window.try_find("settings").is_some(), "the sheet is open");
    })
    .unwrap();
    cx.run_until_parked();
}

/// Whether the Settings sheet is drawn in `main`.
fn sheet_open(cx: &mut HeadlessAppContext, main: WindowHandle<Root>) -> bool {
    cx.update_window(main.into(), |_, window, cx| {
        window.render_frame(cx);
        window.try_find("settings").is_some()
    })
    .unwrap()
}

/// Returns the theme, the list names, the drawn theme and the update checks.
fn choices(cx: &mut HeadlessAppContext, state: &Entity<AppState>) -> (bool, bool, bool, bool) {
    cx.update(|cx| {
        let preferences = &state.read(cx).preferences;
        (
            preferences.dark,
            preferences.display_names,
            coco_mcp::theme::tokens(cx).dark,
            coco_mcp::update::checks(cx).0,
        )
    })
}

/// Drives the Settings sheet.
///
/// - It opens over the main window rather than as a window of its own, and a
///   second request keeps the one sheet.
/// - Each choice changes the model the window reads, and what was chosen is
///   drawn as chosen.
/// - The window's shortcuts are inert while it is open, and the View menu's two
///   choices still work.
/// - Esc or its × closes it and gives the keyboard back.
/// - ⌘, and the menu reach it from a window with no servers and from About.
/// - The palette asked for over it takes its place.
pub(crate) fn settings_flow() {
    let mut cx = context();
    let bridge = coco_mcp::bridge::Bridge::new().unwrap();
    let store = mcp_store::Store::open_in_memory().unwrap();
    // Checks the environment leaves to the person, and not due: turning
    // them back on must not reach for the network.
    let checks = State {
        checked_at: Some(coco_update::now()),
        ..State::default()
    };
    cx.update(|cx| {
        cx.set_global(Update::fixed(bridge.clone(), Channel::Homebrew, checks).with_env_off(false));
        coco_mcp::menus::install(cx);
    });
    let state = cx.update(|cx| cx.new(|_| AppState::new(Some(bridge), Some(store))));
    let main = settings_main(&mut cx, &state);
    one_sheet_opens(&mut cx, main);
    choices_change_the_model(&mut cx, main, &state);
    view_menu_still_answers(&mut cx, main, &state);
    shortcuts_wait_for_the_sheet(&mut cx, main, &state);
    about_opens_the_sheet(&mut cx, main, &state);
    palette_takes_its_place(&mut cx, main);
    cx.update(|cx| {
        state.update(cx, |state, cx| {
            state.set_dark(true, cx);
            state.set_display_names(true, cx);
            state.set_mode(Mode::Tools, cx);
        });
        coco_mcp::theme::set_dark(true, None, cx);
    });
    open_settings_sheet(&mut cx, main);
    snap(&mut cx, main, "74-settings");
}

/// Opens the one sheet over the main window, by key, button and menu.
fn one_sheet_opens(cx: &mut HeadlessAppContext, main: WindowHandle<Root>) {
    let before = cx.update(|cx| cx.windows().len());
    // ⌘, before there is a server, so before there is a list to hold
    // the keyboard.
    press_in(cx, main, "cmd-,");
    assert!(sheet_open(cx, main), "⌘, opened it");
    press_in(cx, main, "escape");
    assert!(!sheet_open(cx, main), "Esc closed it");
    open_settings_sheet(cx, main);
    // The menu's way in, from wherever, keeps the one sheet.
    cx.update(coco_mcp::menus::open_settings);
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| cx.windows().len()),
        before,
        "no window opened"
    );
    cx.update_window(main.into(), |_, window, cx| {
        window.render_frame(cx);
        for id in [
            "settings",
            "settings-overlay",
            "close-settings",
            "section-general",
            "section-gateway",
            "theme-dark",
            "theme-light",
            "names-identifiers",
            "names-display",
            "update-checks",
        ] {
            assert!(window.try_find(id).is_some(), "{id} is drawn");
        }
    })
    .unwrap();
}

/// Changes the model with each choice.
fn choices_change_the_model(
    cx: &mut HeadlessAppContext,
    main: WindowHandle<Root>,
    state: &Entity<AppState>,
) {
    assert_eq!(
        choices(cx, state),
        (true, false, true, true),
        "the defaults"
    );
    // (dark, names, tokens, checks) after each click.
    for (id, want) in [
        ("theme-light", (false, false, false, true)),
        ("names-display", (false, true, false, true)),
        ("theme-dark", (true, true, true, true)),
        ("names-identifiers", (true, false, true, true)),
        ("update-checks", (true, false, true, false)),
        ("update-checks", (true, false, true, true)),
    ] {
        cx.update_window(main.into(), |_, window, cx| {
            window.click(id, cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert_eq!(choices(cx, state), want, "after {id}");
    }
    // The word beside the switch asks for the same, and the switch has a
    // name a screen reader announces.
    for want in [false, true] {
        cx.update_window(main.into(), |_, window, cx| {
            window.click((gpui_kit::ElementId::from("update-checks"), "word"), cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert_eq!(choices(cx, state).3, want, "after the word");
    }
    cx.update_window(main.into(), |_, window, _| {
        let switch = window.find("update-checks");
        assert_eq!(switch.label(), Some("Update checks"));
    })
    .unwrap();
}

/// Answers the View menu while it is open.
fn view_menu_still_answers(
    cx: &mut HeadlessAppContext,
    main: WindowHandle<Root>,
    state: &Entity<AppState>,
) {
    // The View menu's choices, while the sheet is open.
    for (action, want) in [
        (
            Box::new(ToggleTheme) as Box<dyn Action>,
            (false, false, false, true),
        ),
        (Box::new(ToggleDisplayNames), (false, true, false, true)),
    ] {
        cx.update_window(main.into(), |_, window, cx| {
            window.dispatch_action(action, cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(choices(cx, state), want);
    }
}

/// Keeps the window's shortcuts from running until it is closed.
fn shortcuts_wait_for_the_sheet(
    cx: &mut HeadlessAppContext,
    main: WindowHandle<Root>,
    state: &Entity<AppState>,
) {
    let mode = |cx: &mut HeadlessAppContext| cx.update(|cx| state.read(cx).listing.mode);
    let was = mode(cx);
    // The window's shortcuts do nothing while the sheet is open: no action of
    // theirs is what a key resolves to. The sheet has nothing to accept, so
    // ⌘⏎, a dialog's accept, does nothing either.
    let resolved = std::rc::Rc::new(std::cell::RefCell::new(Vec::<&str>::new()));
    let _watch = cx.update(|cx| {
        let resolved = resolved.clone();
        cx.observe_keystrokes(move |event, _, _| {
            if let Some(action) = &event.action {
                resolved.borrow_mut().push(action.name());
            }
        })
    });
    let response = |cx: &mut HeadlessAppContext| cx.update(|cx| state.read(cx).response_open);
    let response_was = response(cx);
    for keys in ["cmd-2", "cmd-enter", "cmd-shift-a"] {
        press_in(cx, main, keys);
    }
    assert_eq!(mode(cx), was, "inert under the sheet");
    assert_eq!(response(cx), response_was, "⌘⇧A inert too");
    for name in [ShowResources.name(), Call.name(), ToggleResponse.name()] {
        assert!(
            !resolved.borrow().contains(&name),
            "{name} ran under the sheet: {:?}",
            resolved.borrow()
        );
    }
    // Esc closes it, and the same shortcut works again.
    press_in(cx, main, "escape");
    assert!(!sheet_open(cx, main), "Esc closed it");
    press_in(cx, main, "cmd-2");
    assert_eq!(mode(cx), Mode::Resources, "the keyboard is back");
    // The × closes it too.
    open_settings_sheet(cx, main);
    cx.update_window(main.into(), |_, window, cx| {
        window.click("close-settings", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(main.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("settings").is_none(), "the × closed it");
    })
    .unwrap();
}

/// Opens over the main window when About is in front.
fn about_opens_the_sheet(
    cx: &mut HeadlessAppContext,
    main: WindowHandle<Root>,
    state: &Entity<AppState>,
) {
    // From About in front, Settings opens over the main window, and the
    // View menu's theme still answers.
    cx.update(coco_mcp::menus::open_about);
    let about = cx
        .update(|cx| {
            cx.windows()
                .into_iter()
                .filter_map(|window| window.downcast::<Root>())
                .find(|window| window.window_id() != main.window_id())
        })
        .expect("the About window");
    let dark = choices(cx, state).0;
    for action in [
        Box::new(ToggleTheme) as Box<dyn Action>,
        Box::new(OpenSettings),
    ] {
        cx.update_window(about.into(), |_, window, cx| {
            window.dispatch_action(action, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    assert_eq!(choices(cx, state).0, !dark, "the theme, from About");
    assert!(sheet_open(cx, main), "Settings, from About");
}

/// Closes when the palette is asked for.
fn palette_takes_its_place(cx: &mut HeadlessAppContext, main: WindowHandle<Root>) {
    // The palette asked for over the sheet takes its place.
    cx.update_window(main.into(), |_, window, cx| {
        window.dispatch_action(Box::new(CommandPalette), cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!sheet_open(cx, main), "the palette closed it");
    cx.update_window(main.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("command-palette").is_some(), "the palette");
    })
    .unwrap();
    press_in(cx, main, "escape");
}

/// Draws the Gateway section, with the gateway off, over the demo's servers.
pub(crate) fn settings_gateway_sheet() {
    let mut cx = context();
    let state = cx.update(|cx| cx.new(|_| demo_state(true)));
    let main = settings_main(&mut cx, &state);
    open_settings_sheet(&mut cx, main);
    let ids: Vec<String> = cx.update(|cx| {
        let state = state.read(cx);
        state
            .servers
            .iter()
            .map(|server| server.record.id.clone())
            .collect()
    });
    assert!(!ids.is_empty(), "the demo has servers");
    let included = |cx: &mut HeadlessAppContext, id: &str| {
        cx.update(|cx| {
            let state = state.read(cx);
            let records = state.server_records();
            state
                .gateway
                .settings
                .plan(&records)
                .into_iter()
                .find(|(server_id, _)| server_id == id)
                .map(|(_, included)| included.on)
        })
    };
    cx.update_window(main.into(), |_, window, cx| {
        window.click("section-gateway", cx);
        window.render_frame(cx);
        for id in ["gateway", "gateway-port"] {
            assert!(window.try_find(id).is_some(), "{id} is drawn");
        }
        for id in &ids {
            let switch = format!("included-{id}");
            assert!(
                window
                    .try_find(gpui_kit::SharedString::from(switch.clone()))
                    .is_some(),
                "{switch} is drawn"
            );
        }
    })
    .unwrap();
    // A server's switch asks for the opposite of what it shows, and is
    // put back, so the render shows the defaults.
    let first = ids[0].clone();
    let was = included(&mut cx, &first).expect("the server is planned");
    let others: Vec<_> = ids[1..].iter().map(|id| included(&mut cx, id)).collect();
    for want in [!was, was] {
        cx.update_window(main.into(), |_, window, cx| {
            window.click(
                gpui_kit::SharedString::from(format!("included-{first}")),
                cx,
            );
            window.render_frame(cx);
        })
        .unwrap();
        assert_eq!(included(&mut cx, &first), Some(want), "after the click");
        let now: Vec<_> = ids[1..].iter().map(|id| included(&mut cx, id)).collect();
        assert_eq!(now, others, "no other server's switch moved");
    }
    snap(&mut cx, main, "75-settings-gateway");
    // Closed, the keyboard goes back to the list.
    press_in(&mut cx, main, "escape");
    press_in(&mut cx, main, "cmd-2");
    let mode = cx.update(|cx| state.read(cx).listing.mode);
    assert_eq!(mode, Mode::Resources, "the list has it");
    // With the log zoomed over the columns there is no list: the
    // window takes the keyboard, and ⌘⇧J still answers.
    cx.update(|cx| {
        state.update(cx, |state, cx| {
            state.log_view.is_open = true;
            state.log_view.is_zoomed = true;
            cx.notify();
        });
    });
    open_settings_sheet(&mut cx, main);
    press_in(&mut cx, main, "escape");
    press_in(&mut cx, main, "cmd-shift-j");
    assert!(
        !cx.update(|cx| state.read(cx).log_view.is_zoomed),
        "⌘⇧J answered"
    );
}

/// Draws update checks that the environment turned off.
///
/// Neither the switch nor the word beside it changes anything. The switch does
/// not report a disabled flag to the test support, so that is the proof.
pub(crate) fn settings_env_off_sheet() {
    use coco_mcp::update::Update;
    use coco_update::{Channel, State};

    let mut cx = context();
    let bridge = coco_mcp::bridge::Bridge::new().unwrap();
    cx.update(|cx| {
        cx.set_global(
            Update::fixed(bridge.clone(), Channel::Homebrew, State::default()).with_env_off(true),
        );
    });
    let state = cx.update(|cx| cx.new(|_| AppState::new(Some(bridge), None)));
    let main = settings_main(&mut cx, &state);
    open_settings_sheet(&mut cx, main);
    let checks = |cx: &mut HeadlessAppContext| cx.update(|cx| coco_mcp::update::checks(cx));
    let (was, env_off) = checks(&mut cx);
    assert!(env_off, "the environment turned them off");
    cx.update_window(main.into(), |_, window, cx| {
        window.click("update-checks", cx);
        window.click((gpui_kit::ElementId::from("update-checks"), "word"), cx);
        window.render_frame(cx);
    })
    .unwrap();
    assert_eq!(checks(&mut cx), (was, true), "nothing changed");
}

/// Drives the notice of a newer release, installed through Homebrew.
///
/// The note in the status bar opens the popover with the command, and the About
/// window names the release. Skipping it takes the note away.
pub(crate) fn update_notice_flow() {
    use coco_mcp::update::Update;
    use coco_update::{Channel, Release, State};

    let current = semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
    let latest = format!("{}.{}.0", current.major, current.minor + 1);
    let state = State {
        // Long past, so the packages' two hours never depend on the
        // clock the flow runs at.
        checked_at: Some(1_760_100_000),
        latest: Some(Release {
            url: format!("https://github.com/camiloazula/coco-mcp/releases/tag/v{latest}"),
            version: latest.clone(),
            published_at: 1_760_097_600,
        }),
        ..State::default()
    };
    let mut cx = context();
    cx.update(|cx| {
        let bridge = coco_mcp::bridge::Bridge::new().unwrap();
        cx.set_global(Update::fixed(bridge, Channel::Homebrew, state));
    });
    let mut state = demo_state(true);
    state.form.screen = Screen::Detail;
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let state = cx.new(|_| state);
            let workspace = cx.new(|cx| Workspace::new(state, window, cx));
            cx.new(|cx| Root::new(workspace, window, cx))
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("update-popover").is_none(),
            "closed at first"
        );
        window.click("update-note", cx);
        window.render_frame(cx);
        assert!(
            window.try_find("update-popover").is_some(),
            "the note opens it"
        );
        assert!(
            window.try_find("update-copy").is_some(),
            "Homebrew has a command"
        );
    })
    .unwrap();
    snap(&mut cx, handle, "71-update-available");

    let about = cx
        .update(|cx| coco_mcp::views::about::open(None, cx))
        .expect("About window opens");
    cx.update_window(about.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("about-update").is_some());
    })
    .unwrap();
    snap(&mut cx, about, "72-about-update");

    cx.update_window(handle.into(), |_, window, cx| {
        window.click("update-skip", cx);
        window.render_frame(cx);
        assert!(
            window.try_find("update-popover").is_none(),
            "skipping closes it"
        );
        assert!(
            window.try_find("update-note").is_none(),
            "and the note goes"
        );
    })
    .unwrap();
    let (line, _) = cx.update(|cx| cx.global::<Update>().about_line()).unwrap();
    assert_eq!(
        line,
        format!("{latest} is available"),
        "About still says so"
    );
}
