//! Renders the design screens headlessly (macOS/Metal) and writes PNGs to
//! `target/screenshots/` for design review.
//!
//! Also asserts the frame renders and that key elements exist. Skipped on other
//! platforms.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    reason = "a flow fails loudly, and a skipped one says so"
)]

mod calls;
mod connecting;
mod copying;
mod demo;
mod eras;
mod gateway;
mod harness;
mod interaction;
mod large_answers;
mod lists;
mod log_rows;
mod protocol;
mod references;
mod saving;
mod server_form;
mod settings;
mod stored;
mod timing;
mod tour;
mod unhappy;

use coco_mcp::state::Screen;

use crate::demo::demo_state;
use crate::harness::capture;

/// Runs every flow in the order the tour and the references need.
fn run() {
    if std::env::var_os("COCO_TIMING").is_some() {
        timing::timing_flow();
        return;
    }
    copying::copy_and_export_flow();
    connecting::http_bearer_flow();
    server_form::add_server_flow();
    lists::diff_banner_flow();
    saving::persistence_unavailable_flow();
    saving::failed_write_flow();
    connecting::tolerant_connect_flow();
    connecting::failed_list_beside_items_flow();
    lists::long_list_flow();
    server_form::edit_form_round_trip_flow();
    server_form::pane_form_follows_its_server_flow();
    server_form::form_follows_its_target_flow();
    server_form::refused_edit_keeps_its_token_flow();
    saving::stored_token_read_later_flow();
    lists::lazy_history_flow();
    connecting::failed_connect_keeps_its_log_flow();
    log_rows::chatty_server_flow();
    large_answers::large_result_flow();
    large_answers::live_large_result_flow();
    protocol::cancel_and_progress_flow();
    protocol::output_schema_flow();
    protocol::list_changed_flow();
    protocol::subscription_flow();
    protocol::log_level_flow();
    protocol::completion_flow();
    protocol::keepalive_flow();
    protocol::server_view_flow();
    protocol::withdrawn_request_flow();
    protocol::authorize_flow();
    eras::modern_session_flow();
    eras::auto_fallback_flow();
    eras::protocol_select_flow();
    eras::disabled_control_flow();
    stored::clear_history_flow();
    stored::forget_credentials_flow();
    stored::snapshot_history_flow();
    stored::compare_file_flow();
    interaction::dialog_keyboard_flow();
    interaction::empty_states_flow();
    interaction::filter_text_flow();
    interaction::titles_and_declaration_flow();
    interaction::schema_blocks_flow();
    interaction::tree_takes_the_wheel_flow();
    interaction::response_fits_the_pane_flow();
    interaction::replay_needs_session_flow();
    interaction::log_level_filter_flow();
    interaction::double_click_server_flow();
    interaction::log_zoom_flow();
    interaction::log_text_filter_flow();
    log_rows::narrow_log_header_flow();
    interaction::plain_text_flow();
    interaction::markdown_result_flow();
    unhappy::failed_call_flow();
    gateway::gateway_flow();
    unhappy::crash_mid_session_flow();
    unhappy::edit_form_follows_the_session_flow();
    unhappy::request_outcomes_flow();
    unhappy::replay_reads_and_prompts_flow();
    unhappy::refused_token_flow();
    unhappy::expired_token_flow();
    unhappy::unreachable_server_flow();
    unhappy::form_stays_until_connected_flow();
    capture("03-empty", demo_state(false), true);
    let mut state = demo_state(true);
    state.form.screen = Screen::Detail;
    capture("01-connected", state, true);
    let mut state = demo_state(true);
    state.log_view.is_open = true;
    state.log_view.expanded.clear();
    capture("02-log-open", state, true);
    let mut state = demo_state(true);
    state.form.screen = Screen::AddServer;
    capture("04-add-server-placeholder", state, true);
    let state = demo_state(true);
    capture("05-light", state, false);
    settings::about_window(true, "24-about");
    settings::about_window(false, "25-about-light");
    settings::settings_flow();
    settings::settings_gateway_sheet();
    settings::settings_env_off_sheet();
    log_rows::log_agent_rows();
    lists::history_agent_calls();
    settings::update_notice_flow();
    tour::assemble_tour();
    references::compare_with_references();
}

fn main() {
    // Compiled everywhere, so every platform's gate checks the flows.
    if cfg!(target_os = "macos") {
        run();
    } else {
        eprintln!("screenshots: skipped; no headless renderer on this platform");
    }
}
