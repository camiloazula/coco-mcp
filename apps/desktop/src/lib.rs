//! GPUI desktop app.
//!
//! Thin views over the `mcp-*` crates.
//!
//! The crate is a library so the headless screenshot tests can drive the
//! same views the binary shows; `main.rs` only calls [`run`].

#![forbid(unsafe_code)]
#![recursion_limit = "256"]

pub mod actions;
pub mod assets;
pub mod bridge;
pub mod calls;
pub mod clip;
pub mod clock;
pub mod explain;
pub mod failure;
pub mod features;
pub mod find;
pub mod gateway;
pub mod menus;
pub mod persistence;
pub mod state;
pub mod theme;
pub mod update;
pub mod views;

use gpui_kit::component::{Root, TitleBar};
use gpui_kit::{AppContext as _, Bounds, Entity, WindowBounds, WindowOptions, px, size};

use crate::bridge::Bridge;
use crate::failure::NoDatabase;
use crate::state::AppState;
use crate::views::Workspace;

/// The product name, as shown in the menu bar and window titles.
pub const APP_NAME: &str = "Coco MCP";

/// Window size from the design.
pub const WINDOW_SIZE: (f32, f32) = (1200., 760.);

/// Returns the window options: a transparent OS title bar.
///
/// The app draws its own 36px bar.
pub fn window_options(cx: &gpui_kit::App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)),
            cx,
        ))),
        window_min_size: Some(size(px(800.), px(500.))),
        ..TitleBar::window_options()
    }
}

/// Returns the database at the default path, or why there is none.
fn open_store() -> Result<mcp_store::Store, NoDatabase> {
    match mcp_store::Store::default_path() {
        Some(path) => {
            mcp_store::Store::open(&path).map_err(|source| NoDatabase::Unopened { path, source })
        }
        None => Err(NoDatabase::NoDirectory),
    }
}

/// Returns the app's model over `store`.
///
/// Without a database the app still runs, but says so from the first frame and
/// refuses changes it could not keep. It never falls back to a model that keeps
/// servers in memory.
fn model(bridge: Option<Bridge>, store: Result<mcp_store::Store, NoDatabase>) -> AppState {
    match store {
        Ok(store) => AppState::new(bridge, Some(store)),
        Err(reason) => {
            tracing::warn!("{reason}; running without persistence");
            AppState::without_database(bridge, reason.to_string())
        }
    }
}

/// Starts the desktop app.
///
/// The database is opened, and its server rows and theme read, before the
/// window opens: the first frame draws the sidebar in that theme. Nothing
/// else is read up front. A server's recorded calls are read the first time
/// its History is shown, and the keyring only when a token is needed, both
/// off the GPUI thread.
pub fn run() -> anyhow::Result<()> {
    let bridge = Bridge::new()?;
    let store = open_store();
    let runtime = bridge.clone();
    gpui_kit::application()
        .with_assets(assets::AppAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            if let Err(error) = theme::install(cx) {
                tracing::error!("theme: {error}");
            }
            actions::bind(cx);
            menus::install(cx);
            update::start(runtime, cx);
            let state: Entity<AppState> = cx.new(|_| {
                let mut state = model(Some(bridge), store);
                state.secrets = std::sync::Arc::new(mcp_auth::KeyringStore::default());
                state
            });
            // The gateway runs while the app is open, when it was left on.
            state.update(cx, |state, cx| {
                if state.gateway_wanted() {
                    state.gateway_start(cx);
                }
            });
            let options = window_options(cx);
            let opened = cx.open_window(options, |window, cx| {
                let workspace = cx.new(|cx| Workspace::new(state, window, cx));
                cx.new(|cx| Root::new(workspace, window, cx))
            });
            match opened {
                // Closing the window ends the app, so a later launch never
                // finds an earlier session still running behind it.
                Ok(window) => {
                    let main = window.window_id();
                    cx.on_window_closed(move |cx, closed| {
                        if closed == main {
                            cx.quit();
                        }
                    })
                    .detach();
                }
                Err(error) => {
                    tracing::error!("open window: {error}");
                    cx.quit();
                    return;
                }
            }
            cx.activate(true);
        });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::Persistence;

    #[test]
    fn a_database_that_cannot_be_opened_is_not_replaced_by_memory() {
        let reason = "no data directory for this user";
        let state = model(None, Err(NoDatabase::NoDirectory));
        assert_eq!(state.persistence, Persistence::Unavailable(reason.into()));
        assert!(state.writable_store().is_err(), "changes are refused");

        let state = model(None, Ok(mcp_store::Store::open_in_memory().unwrap()));
        assert_eq!(state.persistence, Persistence::Saved);
    }

    #[gpui_kit::test]
    fn the_first_frame_uses_the_saved_theme(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::component::ActiveTheme as _;
        use gpui_kit::test::TestWindowExt as _;

        cx.update(|cx| {
            gpui_kit::init(cx);
            theme::install(cx).unwrap();
        });
        for dark in [false, true] {
            let store = mcp_store::Store::open_in_memory().unwrap();
            store.set_setting("theme.dark", &dark).unwrap();
            let state = cx.new(|_| model(None, Ok(store)));
            let handle = cx.add_window(|window, cx| {
                let workspace = cx.new(|cx| Workspace::new(state, window, cx));
                Root::new(workspace, window, cx)
            });
            cx.update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                assert_eq!(theme::tokens(cx).dark, dark);
                assert_eq!(cx.theme().is_dark(), dark);
            })
            .unwrap();
        }
    }
}
