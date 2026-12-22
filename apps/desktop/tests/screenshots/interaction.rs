//! Headless flows for how the window answers the keyboard and says what it
//! cannot show.
//!
//! - Dialogs that take Enter and Esc, and shortcuts a dialog holds back.
//! - Empty lists and logs, and display titles.
//! - The declared-schema tab, and a replay that needs a session.
//! - The log drawer zoomed and restored.

use coco_mcp::calls::ResponseStatus;
use coco_mcp::state::{AppState, Confirm, Dir, LogFilter, Mode, Screen, Status};
use coco_mcp::views::json::{LINE_HEIGHT, MAX_TREE_ROWS};
use gpui_kit::px;
use gpui_kit::test::TestWindowExt as _;
use serde_json::json;

use crate::harness::{item_index, snap, wait_for_request};
use crate::protocol::{Live, live};

/// Drives the dialogs from the keyboard.
///
/// A confirmation takes Esc and Enter, and a server request takes Enter. The
/// window's shortcuts wait while either is open.
pub(crate) fn dialog_keyboard_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.call("echo", json!({"text": "to be cleared"}));
    assert_eq!(live.answered().0, ResponseStatus::Ok);
    live.show(Mode::History);
    live.wait("the call is listed", |state| {
        state.count(Mode::History) == Some(1)
    });
    live.cx
        .update(|cx| live.state.update(cx, AppState::request_clear_history));
    live.ui(|window, _| assert!(window.try_find("confirm-dialog").is_some()));
    // ⌘E would open the edit form behind the dialog.
    live.ui(|window, cx| window.press("cmd-e", cx));
    live.cx.update(|cx| {
        let state = live.state.read(cx);
        assert_ne!(
            state.form.screen,
            Screen::AddServer,
            "held back by the dialog"
        );
        assert_eq!(state.confirm, Some(Confirm::ClearHistory(0)));
    });
    live.ui(|window, cx| window.press("escape", cx));
    live.wait("Esc cancels", |state| state.confirm.is_none());
    assert_eq!(
        live.cx
            .update(|cx| live.state.read(cx).count(Mode::History)),
        Some(1)
    );

    live.cx
        .update(|cx| live.state.update(cx, AppState::request_clear_history));
    live.ui(|window, cx| window.press("enter", cx));
    live.wait("Enter confirms", |state| {
        state.confirm.is_none() && state.count(Mode::History) == Some(0)
    });

    // A server request is answered with Enter.
    live.call("roots", json!({}));
    wait_for_request(&mut live.cx, live.handle, &live.state);
    live.ui(|window, cx| window.press("enter", cx));
    assert_eq!(live.answered().0, ResponseStatus::Ok);
    live.ui(|window, _| assert!(window.try_find("request-dialog").is_none()));

    // With no dialog open, ⌘E edits the selected server and Esc leaves.
    live.ui(|window, cx| window.press("cmd-e", cx));
    live.cx.update(|cx| {
        let state = live.state.read(cx);
        assert_eq!(state.form.screen, Screen::AddServer);
        assert_eq!(state.form.editing, Some(0));
    });
    live.ui(|window, cx| window.press("escape", cx));
    live.wait("the form closes", |state| {
        state.form.screen != Screen::AddServer
    });
}

/// Checks that what is empty says so rather than show a blank.
///
/// It may be an empty list, a filter that hides everything or an empty log.
pub(crate) fn empty_states_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.show(Mode::Tools);
    live.cx.update(|cx| {
        live.state
            .update(cx, |state, cx| state.set_filter("no such tool".into(), cx));
    });
    live.ui(|window, _| {
        assert!(window.try_find("list-empty").is_some(), "filtered out");
    });
    live.cx.update(|cx| {
        let state = live.state.read(cx);
        assert!(state.items().is_empty());
        assert!(state.items_total() > 0, "the tools are still there");
    });
    snap(&mut live.cx, live.handle, "46-nothing-matches");
    live.cx.update(|cx| {
        live.state
            .update(cx, |state, cx| state.set_filter(String::new(), cx));
    });
    live.ui(|window, _| assert!(window.try_find("list-empty").is_none()));

    live.show(Mode::History);
    live.wait("the history is read", |state| {
        state.count(Mode::History) == Some(0)
    });
    live.ui(|window, _| {
        assert!(window.try_find("list-empty").is_some(), "no calls yet");
    });

    live.cx.update(|cx| {
        live.state.update(cx, |state, cx| {
            if !state.log_view.is_open {
                state.toggle_drawer(cx);
            }
            state.set_log_filter(LogFilter::Errors, cx);
        });
    });
    live.ui(|window, _| {
        assert!(window.try_find("log-empty").is_some(), "no errors logged");
    });
    live.cx.update(|cx| {
        live.state.update(cx, |state, cx| {
            state.set_log_filter(LogFilter::All, cx);
        });
    });
    live.ui(|window, _| assert!(window.try_find("log-empty").is_none()));
    live.cx
        .update(|cx| live.state.update(cx, AppState::clear_log));
    live.ui(|window, _| {
        assert!(window.try_find("log-empty").is_some(), "cleared");
    });
}

/// Checks that the filter's field empties with the filter, on another list.
pub(crate) fn filter_text_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.show(Mode::Tools);
    live.ui(|window, cx| window.click("filter", cx));
    live.ui(|window, cx| window.input("add", cx));
    live.wait("the tools are filtered", |state| {
        state.listing.filter == "add"
    });
    live.show(Mode::Prompts);
    live.ui(|window, cx| window.click("filter", cx));
    live.ui(|window, cx| window.input("gre", cx));
    live.wait("only what was typed here filters", |state| {
        state.listing.filter == "gre"
    });
}

/// Drives the button after the count, which switches the list to display names.
///
/// A resource is listed by its URI until then. The filter finds it by either,
/// and its declaration is one tab away.
pub(crate) fn titles_and_declaration_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.ui(|window, _| assert!(window.try_find("server-rows").is_some()));
    live.show(Mode::Resources);
    let index = item_index(&mut live.cx, &live.state, "mock://text/hello");
    let label = |live: &mut Live| {
        live.cx
            .update(|cx| live.state.read(cx).items()[index].label.clone())
    };
    assert_eq!(label(&mut live), "mock://text/hello", "the URI by default");
    live.ui(|window, cx| window.click("display-names", cx));
    assert_eq!(label(&mut live), "Hello", "the title once switched");
    snap(&mut live.cx, live.handle, "73-display-names");
    for needle in ["text/hello", "hello"] {
        live.cx.update(|cx| {
            live.state
                .update(cx, |state, cx| state.set_filter(needle.into(), cx));
        });
        assert_eq!(
            live.cx.update(|cx| live.state.read(cx).items().len()),
            1,
            "the filter matches {needle}"
        );
    }
    live.ui(|window, cx| window.click("display-names", cx));
    live.cx.update(|cx| {
        live.state
            .update(cx, |state, cx| state.set_filter(String::new(), cx));
    });
    assert_eq!(label(&mut live), "mock://text/hello", "back to the URI");
    live.cx.update(|cx| {
        live.state
            .update(cx, |state, cx| state.set_filter("text/hello".into(), cx));
    });
    live.select(Mode::Resources, "mock://text/hello");
    live.ui(|window, _| {
        assert!(window.try_find("tab-detail").is_some());
        assert!(window.try_find("tab-schema").is_some());
    });
    live.ui(|window, cx| window.click("tab-schema", cx));
    live.cx.update(|cx| {
        assert!(live.workspace.read(cx).selection.schema_tab);
    });
    snap(&mut live.cx, live.handle, "47-resource-declaration");
    live.ui(|window, cx| window.click("tab-detail", cx));
    live.cx.update(|cx| {
        assert!(!live.workspace.read(cx).selection.schema_tab);
    });
}

/// Drives the Schema tab of a tool that declares several blocks.
///
/// They are laid out one after another in one scrolling column. A long block is
/// capped at [`MAX_TREE_ROWS`] and scrolls inside. The blocks under it follow
/// right away and are drawn once scrolled to.
pub(crate) fn schema_blocks_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.select(Mode::Tools, "declared");
    live.ui(|window, cx| window.click("tab-schema", cx));
    let id = live
        .cx
        .update(|cx| live.state.read(cx).servers[0].record.id.clone());
    let row = |what: &str, path: &str| {
        gpui_kit::SharedString::from(format!("row{what}:{id}:declared{path}"))
    };
    live.ui(|window, _| {
        let output = window.find(row("outschema", "$")).bounds().origin.y;
        let annotations = window.find(row("annot", "$")).bounds().origin.y;
        let meta = window.find(row("_meta", "$")).bounds().origin.y;
        // The output schema has more rows than the cap, so the annotations
        // start one cap, a label and a gap below it: not a row further.
        let tallest = px(LINE_HEIGHT * MAX_TREE_ROWS as f32);
        assert!(
            annotations > output + tallest && annotations < output + tallest + px(60.),
            "annotations at {annotations:?} follow the output schema at {output:?}"
        );
        assert!(meta > annotations, "_meta at {meta:?} follows annotations");
        assert!(
            !window.find(row("_meta", "$.stable")).visible(),
            "the last row is below the fold"
        );
    });
    snap(&mut live.cx, live.handle, "66-schema-blocks");
    // A wheel over a block's label is the tab's; over its tree it would be
    // the tree's first (`tree_takes_the_wheel_flow`).
    live.ui(|window, cx| {
        let down = gpui_kit::point(px(0.), px(-800.));
        let label = gpui_kit::SharedString::from(format!("outschema:{id}:declared-copy"));
        window.scroll(label, gpui_kit::ScrollDelta::Pixels(down), cx);
    });
    live.ui(|window, _| {
        for (what, path) in [("annot", "$"), ("_meta", "$"), ("_meta", "$.stable")] {
            let found = window.find(row(what, path));
            assert!(found.visible(), "{what}{path} is drawn once scrolled to");
        }
    });
    snap(&mut live.cx, live.handle, "66-schema-blocks-scrolled");
}

/// Drives a wheel over a tree that scrolls inside the tab.
///
/// It moves the tree and not the tab around it, until the tree reaches its end.
/// Then the tab takes the wheel.
pub(crate) fn tree_takes_the_wheel_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.select(Mode::Tools, "declared");
    live.ui(|window, cx| window.click("tab-schema", cx));
    let id = live
        .cx
        .update(|cx| live.state.read(cx).servers[0].record.id.clone());
    let row = |what: &str, path: &str| {
        gpui_kit::SharedString::from(format!("row{what}:{id}:declared{path}"))
    };
    let top = |window: &mut gpui_kit::Window, id: gpui_kit::SharedString| {
        window.find(id).bounds().origin.y
    };
    let (tab, tree) = live.ui(|window, _| {
        (
            top(window, row("schema", "$")),
            top(window, row("outschema", "$.properties.id")),
        )
    });
    let over = |window: &mut gpui_kit::Window,
                target: gpui_kit::SharedString,
                by: f32,
                cx: &mut gpui_kit::App| {
        let delta = gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-by)));
        window.scroll(target, delta, cx);
    };
    // Two rows' worth over the output schema: it moves, the tab does not.
    live.ui(|window, cx| {
        over(
            window,
            row("outschema", "$.properties.id"),
            2. * LINE_HEIGHT,
            cx,
        );
    });
    live.ui(|window, _| {
        assert_eq!(top(window, row("schema", "$")), tab, "the tab stays put");
        let moved = tree - top(window, row("outschema", "$.properties.id"));
        assert!(
            (moved - px(2. * LINE_HEIGHT)).abs() < px(1.),
            "the tree scrolled two rows, not {moved:?}"
        );
    });
    // On to its end in one wheel: still the tree's.
    live.ui(|window, cx| over(window, row("outschema", "$.properties.id"), 3000., cx));
    live.ui(|window, _| {
        assert_eq!(
            top(window, row("schema", "$")),
            tab,
            "the tab stays put at the end"
        );
        assert!(
            window.try_find(row("outschema", "$.required")).is_some(),
            "at its end"
        );
    });
    // The tree has no further to go: the tab takes the next wheel, over a
    // row the tree shows at its end that is above the tab's fold.
    live.ui(|window, cx| over(window, row("outschema", "$.properties.counts"), 100., cx));
    live.ui(|window, _| {
        assert_eq!(
            top(window, row("schema", "$")),
            tab - px(100.),
            "the tab scrolled"
        );
    });
    snap(&mut live.cx, live.handle, "67-tree-took-the-wheel");

    // The same in the log drawer. The `tools/list` answer is a result far past
    // the cap, so it scrolls inside its row, and a wheel over it leaves the
    // rows around it where they are.
    live.ui(|window, cx| window.click("toggle-log", cx));
    live.wait("the drawer opens", |state| state.log_view.is_open);
    let (index, prefix) = live.cx.update(|cx| {
        let entry = &live.state.read(cx).servers[0];
        let index = entry
            .log
            .rows()
            .iter()
            .position(|row| row.method == "tools/list" && row.dir == Dir::In)
            .expect("the tools/list answer is logged");
        let prefix = coco_mcp::views::fold_prefix(&entry.record.id, entry.log.rows()[index].row_id);
        (index, prefix)
    });
    // A row a few down, still built once the tree has scrolled two.
    let tools = gpui_kit::SharedString::from(format!("row{prefix}$.tools[0].inputSchema"));
    live.ui(|window, cx| window.click(("log-row", index), cx));
    let (line, payload) = live.ui(|window, _| {
        (
            window.find(("log-row", index)).bounds().origin.y,
            top(window, tools.clone()),
        )
    });
    live.ui(|window, cx| over(window, tools.clone(), 2. * LINE_HEIGHT, cx));
    live.ui(|window, _| {
        assert_eq!(
            window.find(("log-row", index)).bounds().origin.y,
            line,
            "the log rows stay put"
        );
        let moved = payload - top(window, tools.clone());
        assert!(
            (moved - px(2. * LINE_HEIGHT)).abs() < px(1.),
            "the payload scrolled two rows, not {moved:?}"
        );
    });
    snap(&mut live.cx, live.handle, "67-log-tree-took-the-wheel");
}

/// Checks that the response ends where the pane does, above the log bar.
///
/// The last row of a long result can be scrolled to and is drawn inside it. A
/// split as tall as the whole pane would overflow it by the height of the
/// header and toolbar, the last rows with it.
pub(crate) fn response_fits_the_pane_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.call("rows", json!({"count": 200}));
    assert_eq!(live.answered().0, ResponseStatus::Ok);
    // The one JSON text block of the result is its tree, under `c0`.
    let tree = live.cx.update(|cx| {
        let prefix = live.workspace.read(cx).response_prefix(cx);
        format!("{prefix}c0")
    });
    let row = |path: &str| gpui_kit::SharedString::from(format!("row{tree}${path}"));
    live.ui(|window, _| {
        let response = window.find("response").bounds();
        let bar = window.find("log-header").bounds().origin.y;
        assert!(
            response.bottom() <= bar,
            "the response ends at {:?}, below the log bar at {bar:?}",
            response.bottom()
        );
        assert!(window.try_find(row("[199]")).is_none(), "out of view");
    });
    // On to the end of the rows in one wheel.
    live.ui(|window, cx| {
        let down = gpui_kit::point(px(0.), px(-100_000.));
        window.scroll(row("[0]"), gpui_kit::ScrollDelta::Pixels(down), cx);
    });
    live.ui(|window, _| {
        let last = window.find(row("[199]"));
        let body = window.find("response-body").bounds();
        let bar = window.find("log-header").bounds().origin.y;
        assert!(last.visible(), "the last row is drawn once scrolled to");
        let bounds = last.bounds();
        assert!(
            bounds.bottom() <= body.bottom() && bounds.bottom() <= bar,
            "the last row ends at {:?}, past the response body at {:?} or the log bar at {bar:?}",
            bounds.bottom(),
            body.bottom()
        );
    });
    snap(&mut live.cx, live.handle, "70-response-fits-the-pane");
}

/// Checks that a recorded call cannot be replayed without a session.
///
/// The row says why instead of ignoring the press.
pub(crate) fn replay_needs_session_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.call("echo", json!({"text": "again"}));
    assert_eq!(live.answered().0, ResponseStatus::Ok);
    live.show(Mode::History);
    live.wait("the call is listed", |state| {
        state.count(Mode::History) == Some(1)
    });
    live.select(Mode::History, "echo");
    live.ui(|window, _| assert!(window.try_find("replay-why").is_none()));
    live.cx
        .update(|cx| live.state.update(cx, |state, cx| state.disconnect(0, cx)));
    live.wait("the session ends", |state| {
        state.servers[0].status != Status::Connected
    });
    live.ui(|window, cx| {
        assert!(window.try_find("replay-why").is_some(), "says why");
        window.click("replay", cx);
    });
    live.cx.update(|cx| {
        assert!(!live.state.read(cx).response_pending(), "nothing sent");
    });
    // Open in form needs the session too: the form is not drawn without one.
    live.ui(|window, cx| window.click("open-call", cx));
    live.cx.update(|cx| {
        assert_eq!(
            live.state.read(cx).listing.mode,
            Mode::History,
            "History stays"
        );
    });
    snap(&mut live.cx, live.handle, "48-replay-needs-session");
}

/// Drives the drawer's level dropdown.
///
/// It hides server log messages below the chosen level, those already shown
/// included, and keeps rows without a level. It asks the server to send from
/// that level.
pub(crate) fn log_level_filter_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.call("log", json!({"level": "info", "message": "chatty"}));
    assert_eq!(live.text(), "logged=true");
    live.call("log", json!({"level": "error", "message": "disk full"}));
    assert_eq!(live.text(), "logged=true");
    // A log message the server sent: the call that asked for it carries the
    // same text but has no level.
    let shown = |state: &AppState, text: &str| {
        let log = state.servers[0].log.rows();
        state
            .visible_log()
            .iter()
            .any(|&index| log[index].level.is_some() && log[index].body.contains(text))
    };
    live.wait("both messages are logged", move |state| {
        shown(state, "chatty") && shown(state, "disk full")
    });
    live.ui(|window, cx| window.click("toggle-log", cx));
    live.cx.update(|cx| {
        live.state
            .update(cx, |state, cx| state.choose_log_level(Some("error"), cx));
    });
    live.wait("the server is asked", |state| {
        state.servers[0].log_level.as_deref() == Some("error")
    });
    live.cx.update(|cx| {
        let state = live.state.read(cx);
        assert!(shown(state, "disk full"), "at the level");
        assert!(!shown(state, "chatty"), "below it, although already logged");
        let log = state.servers[0].log.rows();
        assert!(
            state
                .visible_log()
                .iter()
                .any(|&index| log[index].method == "tools/call"),
            "rows without a level stay"
        );
    });
    assert!(live.logged("logging/setLevel"));
    snap(&mut live.cx, live.handle, "53-log-level-filter");
    live.cx.update(|cx| {
        live.state
            .update(cx, |state, cx| state.choose_log_level(None, cx));
    });
    live.wait("every level again", |state| {
        state.log_view.min_level.is_none() && state.servers[0].log_level.as_deref() == Some("debug")
    });
    live.cx
        .update(|cx| assert!(shown(live.state.read(cx), "chatty")));

    // The dropdown opens from the drawer header and closes again.
    live.ui(|window, cx| window.click("log-level", cx));
    // Past the menu's fade-in, so the picture shows it as it settles.
    std::thread::sleep(std::time::Duration::from_millis(300));
    live.ui(|_, _| {});
    snap(&mut live.cx, live.handle, "55-log-level-menu");
    live.ui(|window, cx| window.click("log-level", cx));
}

/// Checks that a plain-text result is a read-only text area.
///
/// It is one whatever its length, and on its own it fills the response panel.
pub(crate) fn plain_text_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.call("text", json!({"kilobytes": 8}));
    assert_eq!(live.answered().0, ResponseStatus::Ok);
    let lines = live.text().lines().count();
    assert!(
        lines > 40,
        "{lines} lines, enough to need a scroll of its own"
    );
    let area = live.cx.update(|cx| {
        let (server, mode, name) = live.state.read(cx).response_key().unwrap();
        format!("resp:{server}:{mode:?}:{name}c0txt")
    });
    live.ui(|window, _| {
        assert!(window.try_find(area.clone()).is_some(), "the text area");
        assert!(
            window.try_find("response-body").is_some(),
            "under the response header"
        );
    });
    snap(&mut live.cx, live.handle, "63-text-result");
}

/// Checks that a long Markdown result is a document that scrolls.
///
/// It fills the response panel, and is drawn a block at a time as it comes into
/// view.
pub(crate) fn markdown_result_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.call("markdown", json!({"kilobytes": 64}));
    assert_eq!(live.answered().0, ResponseStatus::Ok);
    let doc = live.cx.update(|cx| {
        let (server, mode, name) = live.state.read(cx).response_key().unwrap();
        format!("resp:{server}:{mode:?}:{name}c0mdbox")
    });
    // A document this long is parsed in the background; give it a moment.
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        live.cx.run_until_parked();
        live.ui(gpui_kit::test::TestWindowExt::render_frame);
    }
    live.ui(|window, _| {
        assert!(window.try_find(doc.clone()).is_some(), "the document box");
        assert!(window.try_find("response-body").is_some());
    });
    snap(&mut live.cx, live.handle, "64-markdown-result");
}

/// Drives the zoomed drawer, which takes the columns' place until restored.
///
/// Hiding it drops the zoom, and Esc leaves the drawer as it is.
pub(crate) fn log_zoom_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.call("echo", json!({"text": "read me in full"}));
    assert_eq!(live.answered().0, ResponseStatus::Ok);

    // ⌘⇧J on a hidden drawer shows it zoomed in one step.
    live.ui(|window, cx| window.press("cmd-shift-j", cx));
    live.wait("zoomed", |state| {
        state.log_view.is_open && state.log_view.is_zoomed
    });
    live.ui(|window, _| {
        assert!(window.try_find("log-zoomed").is_some());
        assert!(
            window.try_find("add-server").is_none(),
            "the columns are gone"
        );
    });
    snap(&mut live.cx, live.handle, "61-log-zoomed");

    // Esc closes nothing here.
    live.ui(|window, cx| window.press("escape", cx));
    live.ui(|window, _| assert!(window.try_find("log-zoomed").is_some()));
    live.cx.update(|cx| {
        let state = live.state.read(cx);
        assert!(
            state.log_view.is_open && state.log_view.is_zoomed,
            "Esc leaves the drawer"
        );
    });

    // The header's button restores the columns and keeps the drawer open.
    live.ui(|window, cx| window.click("zoom-log", cx));
    live.wait("restored", |state| {
        state.log_view.is_open && !state.log_view.is_zoomed
    });
    live.ui(|window, _| {
        assert!(window.try_find("add-server").is_some());
        assert!(window.try_find("clear-log").is_some(), "still open");
    });

    // Zoomed again, hiding the drawer drops the zoom, so ⌘J brings back the
    // drawer at its height, not the whole window.
    live.ui(|window, cx| window.click("zoom-log", cx));
    live.wait("zoomed again", |state| state.log_view.is_zoomed);
    live.ui(|window, cx| window.click("toggle-log", cx));
    live.wait("hidden", |state| {
        !state.log_view.is_open && !state.log_view.is_zoomed
    });
    // Collapsed, the header keeps its two buttons: the toggle shows the
    // drawer again at its height.
    live.ui(|window, _| {
        assert!(window.try_find("zoom-log").is_some());
        assert!(window.try_find("toggle-log").is_some());
        assert!(window.try_find("clear-log").is_none(), "Clear needs rows");
    });
    live.ui(|window, cx| window.click("toggle-log", cx));
    live.wait("shown at its height", |state| {
        state.log_view.is_open && !state.log_view.is_zoomed
    });
    live.ui(|window, _| assert!(window.try_find("add-server").is_some()));
}

/// Drives the drawer's text filter.
///
/// - ⌘F shows the drawer and takes the keyboard to the field.
/// - Typing hides the rows without the text and marks it in the ones left.
/// - The field's button shows every row again.
/// - Esc neither empties the field nor hides the drawer.
/// - A narrow window keeps the header's buttons.
pub(crate) fn log_text_filter_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.call("echo", json!({"text": "Find Me in the log"}));
    assert_eq!(live.answered().0, ResponseStatus::Ok);
    let total = live.cx.update(|cx| live.state.read(cx).visible_log().len());

    // ⌘F on a hidden drawer shows it and puts the keyboard in the field.
    live.ui(|window, cx| window.press("cmd-f", cx));
    live.wait("shown", |state| state.log_view.is_open);
    live.ui(|window, cx| window.input("find me", cx));
    live.wait("filtered", |state| state.log_query() == "find me");
    live.cx.update(|cx| {
        let state = live.state.read(cx);
        let log = state.servers[0].log.rows();
        let shown = state.visible_log();
        assert!(!shown.is_empty() && shown.len() < total, "{shown:?}");
        assert!(
            shown.iter().all(|&index| log[index].method == "tools/call"),
            "the call and its answer carry the text"
        );
        assert_eq!(state.log_counts(), (shown.len(), total));
    });
    snap(&mut live.cx, live.handle, "78-log-text-filter");

    // Esc leaves the text and the drawer.
    live.ui(|window, cx| window.press("escape", cx));
    live.cx.update(|cx| {
        let state = live.state.read(cx);
        assert!(state.log_view.is_open, "Esc leaves the drawer");
        assert_eq!(state.log_query(), "find me", "and the filter");
    });

    // ⌘F takes the keyboard from another field, which would keep the key for a
    // search it does not have. A text no row has empties the drawer, which says
    // what it looked for.
    live.ui(|window, cx| window.click("filter", cx));
    live.ui(|window, cx| window.press("cmd-f", cx));
    live.ui(|window, cx| window.input(" nowhere", cx));
    live.wait("nothing matches", |state| {
        state.log_query() == "find me nowhere"
    });
    live.cx.update(|cx| {
        assert_eq!(
            live.state.read(cx).listing.filter,
            "",
            "the list's filter is left"
        );
    });
    live.ui(|window, _| assert!(window.try_find("log-empty").is_some()));

    // The field's button empties it, and every row is back.
    live.ui(|window, cx| window.within("log-filter").click("clean", cx));
    live.wait("emptied", |state| state.log_query().is_empty());
    live.cx.update(|cx| {
        let state = live.state.read(cx);
        assert!(state.visible_log().len() >= total);
        assert!(!state.log_is_filtered());
    });

    // A click on the header beside the field still hides the drawer, and one
    // in the field does not.
    live.ui(|window, cx| window.click("log-filter", cx));
    live.cx.update(|cx| {
        assert!(
            live.state.read(cx).log_view.is_open,
            "the field is not the toggle"
        );
    });
    live.ui(|window, cx| window.click_at("log-header", gpui_kit::point(px(60.), px(14.)), cx));
    live.wait("hidden", |state| !state.log_view.is_open);
    live.ui(|window, _| assert!(window.try_find("log-filter").is_none()));
    // Hidden, the header has no field, and a click anywhere on it shows the
    // drawer, the filter as it was left.
    live.ui(|window, cx| window.click("log-header", cx));
    live.wait("shown again", |state| state.log_view.is_open);
    live.ui(|window, _| assert!(window.try_find("log-filter").is_some()));

    // The raw editor has a search of its own on ⌘F and keeps it.
    live.ui(|window, cx| window.click("toggle-log", cx));
    live.wait("hidden", |state| !state.log_view.is_open);
    live.ui(|window, cx| window.click("tab-raw", cx));
    live.ui(|window, cx| window.click("raw-editor", cx));
    live.ui(|window, cx| window.press("cmd-f", cx));
    live.cx.update(|cx| {
        assert!(
            !live.state.read(cx).log_view.is_open,
            "the editor's own search"
        );
    });
    live.ui(|window, cx| window.press("escape", cx));
    live.ui(|window, cx| window.click("tab-form", cx));

    // A dialog holds the key back, from its fields too.
    live.call("roots", json!({}));
    wait_for_request(&mut live.cx, live.handle, &live.state);
    live.ui(|window, cx| window.click("req-roots", cx));
    live.ui(|window, cx| window.press("cmd-f", cx));
    live.cx.update(|cx| {
        assert!(
            !live.state.read(cx).log_view.is_open,
            "held back by the dialog"
        );
    });
    live.ui(|window, cx| window.click("req-accept", cx));
    assert_eq!(live.answered().0, ResponseStatus::Ok);
}

/// Checks that double-clicking a server disconnects it when connected.
///
/// When it is off, the same connects it again.
pub(crate) fn double_click_server_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.ui(|window, cx| window.double_click(("server", 0usize), cx));
    live.wait("it disconnects", |state| {
        state.servers[0].status == Status::Off
    });
    live.cx.update(|cx| {
        assert_eq!(
            live.state.read(cx).selected_server,
            Some(0),
            "and stays selected"
        );
    });
    live.ui(|window, cx| window.double_click(("server", 0usize), cx));
    live.wait("it connects again", |state| {
        state.servers[0].status == Status::Connected
    });
    // A single click only selects.
    live.ui(|window, cx| window.click(("server", 0usize), cx));
    live.cx.update(|cx| {
        assert_eq!(live.state.read(cx).servers[0].status, Status::Connected);
    });
}
