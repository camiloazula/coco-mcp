//! The formats Coco MCP shares with other tools.
//!
//! They are what a copy puts on the clipboard, what an export writes to a file,
//! and what an import reads back.
//!
//! A debugger is only as useful as the data you can move in and out of it, so
//! the formats live here rather than in the views. The app and the CLI produce
//! byte-identical output and read the same files, and one place decides what
//! happens to a credential. Nothing here touches the keyring, and no format
//! here carries a secret: a bearer token is always written as a placeholder.
//!
//! UI-free: must never depend on `gpui` or `gpui-kit`.

#![forbid(unsafe_code)]

mod config;
mod files;
mod request;
mod uri_template;
mod value;

pub use config::{
    ClientConfig, ConfigError, EntryError, GATEWAY_TOKEN_PLACEHOLDER, ImportedConfig,
    ImportedServer, client_config, gateway_config, read_client_config,
};
pub use files::{LogLine, diff_markdown, file_name, history_jsonl, log_jsonl, snapshot_json};
/// A stdio server's command line.
///
/// Implemented in `mcp-core`, whose [`mcp_core::ServerSpec::label`] prints the
/// same quoting.
pub use mcp_core::{UnfinishedCommandLine, command_line, split_command_line};
pub use request::{CURL_TOKEN_VAR, Curl, Frame, curl, json_rpc, wire_message};
pub use uri_template::{TemplateVariable, fill_template, template_variables};
pub use value::{Segment, copy_text, json_head, json_size, path_string, pretty, resolve};
