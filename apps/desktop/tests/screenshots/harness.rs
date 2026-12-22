//! A window with no screen: opened, waited for, clicked and rendered.

use std::path::PathBuf;

use coco_mcp::state::{AppState, LogRow, Status};
use coco_mcp::views::Workspace;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, HeadlessAppContext, point, px, size};

/// Returns the row the app files for `event`, from a borrowed event.
pub(crate) fn log_row(event: &mcp_core::Event) -> Option<LogRow> {
    coco_mcp::state::incoming(event.clone()).row
}

/// Returns the address of the `n`th HTTP mock the flows start.
///
/// Its port is fixed, since the URL is on screen and a render must read the
/// same on every run. There is one per server, so none waits for another to let
/// go.
pub(crate) fn http_addr(n: u16) -> String {
    format!("127.0.0.1:{}", 47_800 + n)
}

pub(crate) fn context() -> HeadlessAppContext {
    // Every render reads the same time and timings on every run, so it
    // can be compared with its reference in docs/screenshots/.
    coco_mcp::clock::hold_still();
    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        std::sync::Arc::new(coco_mcp::assets::AppAssets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_kit::init(cx);
        coco_mcp::theme::install(cx).unwrap();
        coco_mcp::actions::bind(cx);
    });
    cx
}

pub(crate) fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub(crate) fn capture(name: &str, state: AppState, dark: bool) {
    let mut cx = context();
    if !dark {
        cx.update(|cx| coco_mcp::theme::set_dark(false, None, cx));
    }
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let state = cx.new(|_| state);
            let workspace = cx.new(|cx| Workspace::new(state, window, cx));
            cx.new(|cx| Root::new(workspace, window, cx))
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("workspace").is_some());
    })
    .unwrap();
    let image = cx
        .capture_screenshot(handle.into())
        .expect("Metal rendering");
    let path = out_dir().join(format!("{name}.png"));
    image.save(&path).unwrap();
    eprintln!("wrote {}", path.display());
}

/// Returns the mock server binary the live flows spawn.
///
/// A flow that needs it fails when it was not built rather than passing without
/// running.
///
/// The command is on screen, so the flows reach the binary through a link at
/// [`MOCK_LINK`]. A render must read the same in every checkout and on every
/// machine, whatever the path to the workspace.
pub(crate) fn mock_binary() -> PathBuf {
    static LINK: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    LINK.get_or_init(|| {
        let mock = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/debug/mcp-mockserver")
            .canonicalize()
            .expect(
                "target/debug/mcp-mockserver is missing: run `cargo build -p mcp-mockserver` first",
            );
        let link = PathBuf::from(MOCK_LINK);
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        if std::fs::read_link(&link).ok().as_ref() != Some(&mock) {
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(&mock, &link).unwrap();
        }
        link
    })
    .clone()
}

/// Where [`mock_binary`] links the mock server from.
const MOCK_LINK: &str = "/tmp/coco-mcp-flows/mcp-mockserver";

/// Returns the index of the list row whose label is `name` in the current mode.
pub(crate) fn item_index(
    cx: &mut HeadlessAppContext,
    state: &gpui_kit::Entity<AppState>,
    name: &str,
) -> usize {
    cx.update(|cx| {
        state
            .read(cx)
            .items()
            .iter()
            .position(|i| i.label == name || i.name == name)
            .unwrap_or_else(|| panic!("no row named {name}"))
    })
}

/// Clicks row `index` of the item list, scrolled to it first.
///
/// A list drawn above the log drawer shows fewer rows than the mock server
/// lists, and a row out of view is not built.
pub(crate) fn click_item(window: &mut gpui_kit::Window, index: usize, cx: &mut gpui_kit::App) {
    if window.try_find(("item", index)).is_none() {
        let down = point(px(0.), px(-28. * index as f32));
        window.scroll("item-rows", gpui_kit::ScrollDelta::Pixels(down), cx);
        window.render_frame(cx);
    }
    window.click(("item", index), cx);
}

/// Waits until the server has asked something (a dialog is open).
pub(crate) fn wait_for_request(
    cx: &mut HeadlessAppContext,
    handle: gpui_kit::WindowHandle<Root>,
    state: &gpui_kit::Entity<AppState>,
) {
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        cx.run_until_parked();
        let pending = cx
            .update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                state.read(cx).current_request().is_some()
            })
            .unwrap();
        if pending {
            return;
        }
    }
    panic!("server request did not arrive");
}

pub(crate) fn response_text(
    cx: &mut HeadlessAppContext,
    state: &gpui_kit::Entity<AppState>,
) -> String {
    cx.update(|cx| {
        state.read(cx).response().unwrap().raw["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    })
}

/// Waits until server 0 has failed to start and the log says so.
///
/// From row `from` on, the log holds both its failure and the reason it wrote
/// to stderr.
pub(crate) fn wait_for_failed_start(
    cx: &mut HeadlessAppContext,
    state: &gpui_kit::Entity<AppState>,
    from: usize,
) -> Vec<LogRow> {
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        cx.run_until_parked();
        let (failed, log) = cx.update(|cx| {
            let entry = &state.read(cx).servers[0];
            (
                matches!(entry.status, Status::Error(_)),
                entry.log.rows().to_vec(),
            )
        });
        let rows = log.get(from..).unwrap_or_default();
        let explained = rows
            .iter()
            .any(|row| row.method == "stderr" && row.body.contains("unknown argument"));
        if failed && explained && rows.iter().any(|row| row.method == "failed") {
            return log;
        }
    }
    panic!("the server did not fail with its reason in the log");
}

/// Returns what identifies a log row across renders: its clock, method and body.
pub(crate) fn log_lines(log: &[LogRow]) -> Vec<(String, String, String)> {
    log.iter()
        .map(|row| (row.time.clone(), row.method.clone(), row.body.clone()))
        .collect()
}

/// Waits until the current selection has a finished response.
pub(crate) fn wait_for_response(
    cx: &mut HeadlessAppContext,
    handle: gpui_kit::WindowHandle<Root>,
    state: &gpui_kit::Entity<AppState>,
) -> coco_mcp::calls::ResponseStatus {
    use coco_mcp::calls::ResponseStatus;
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        cx.run_until_parked();
        let status = cx
            .update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                state
                    .read(cx)
                    .response()
                    .map(|response| response.status.clone())
            })
            .unwrap();
        match status {
            Some(ResponseStatus::Pending) | None => continue,
            Some(done) => return done,
        }
    }
    panic!("response did not arrive");
}

pub(crate) fn snap(cx: &mut HeadlessAppContext, handle: gpui_kit::WindowHandle<Root>, name: &str) {
    cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx))
        .unwrap();
    cx.capture_screenshot(handle.into())
        .unwrap()
        .save(out_dir().join(format!("{name}.png")))
        .unwrap();
}

/// Returns what is on the clipboard right now.
pub(crate) fn clipboard(cx: &mut HeadlessAppContext) -> Option<String> {
    cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()))
}

/// Presses `keys` in `main`, then lets what it started run.
pub(crate) fn press_in(
    cx: &mut HeadlessAppContext,
    main: gpui_kit::WindowHandle<Root>,
    keys: &str,
) {
    cx.update_window(main.into(), |_, window, cx| {
        window.press(keys, cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}
