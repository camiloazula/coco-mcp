//! What the window draws, a folder per part of it.
//!
//! `elements` holds the drawing helpers they share.

pub mod about;
mod content;
pub mod copy;
pub mod detail;
pub mod dialogs;
mod elements;
pub mod json;
mod lists;
pub mod log;
mod prune;
mod servers;
pub mod sheets;
mod status_bar;
mod update_notice;
mod workspace;

pub use about::About;
pub use detail::call::Selection;
pub use dialogs::request_answers::RequestUi;
pub use elements::{
    BODY_LINE_HEIGHT, accent_button, capitalized, detail_header, disabled_control, fold_icon,
    hairline_top, kbd, labelled, mono, muted, text_tab, tree_section,
};
pub use log::log_list::{LogList, fold_prefix};
pub use servers::add_server::AddServerForm;
pub use workspace::Workspace;
