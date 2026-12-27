//! The command line: its options, its sources and its commands.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use crate::failure::Failure;
use crate::style;

#[derive(Debug, Parser)]
#[command(
    name = "coco-mcp",
    bin_name = "coco-mcp --cli",
    version,
    about = "Coco MCP: debug MCP servers in depth from the command line",
    long_about = "Coco MCP: debug MCP servers in depth from the command line. Every command here follows `coco-mcp --cli`; `coco-mcp --desktop` opens the window instead.",
    propagate_version = true,
    after_help = "Examples with mcp-mockserver on PATH:\n  \
                  coco-mcp --cli snapshot stdio -- mcp-mockserver\n  \
                  coco-mcp --cli call stdio add --args '{\"a\":2,\"b\":3}' -- mcp-mockserver",
    styles = style::CLAP
)]
pub(crate) struct Cli {
    /// Record snapshots and calls in this SQLite database (created if missing).
    #[arg(long, global = true, value_name = "PATH")]
    pub(crate) db: Option<PathBuf>,
    /// Per-request timeout in seconds.
    #[arg(long, global = true, default_value_t = 60, value_name = "SECS")]
    pub(crate) timeout: u64,
    /// Print the event log (wire traffic, notifications, stderr) to stderr.
    #[arg(long, global = true)]
    pub(crate) events: bool,
    /// Single-line JSON output.
    #[arg(long, global = true)]
    pub(crate) compact: bool,
    /// When to colour the output.
    #[arg(long, global = true, value_name = "WHEN", default_value = "auto",
          value_parser = ["auto", "always", "never"])]
    color: String,
    /// The command, or `None` when invoked bare.
    ///
    /// A bare `coco` prints the help and exits 0 rather than failing, so it is
    /// a usable way to discover the commands.
    #[command(subcommand)]
    pub(crate) command: Option<Command>,
}

#[derive(Debug, Args)]
pub(crate) struct SourceArgs {
    /// The server to connect to, or what stands for one.
    #[arg(
        help = "`stdio:<command>`, `stdio` (put `-- <command> [args]` last) or an http(s) URL; \
                `snapshot` also takes a snapshot file or `saved:<name>[~N]` (needs --db)"
    )]
    pub(crate) source: String,
    /// Extra HTTP header (`Name: value`); repeatable.
    #[arg(long = "header", short = 'H', value_name = "HEADER")]
    pub(crate) headers: Vec<String>,
    /// Send `Authorization: Bearer <token>` with the token read from this environment variable.
    #[arg(long, value_name = "VAR")]
    pub(crate) bearer_env: Option<String>,
    /// Authorize with OAuth 2.1 (opens the browser once; tokens are kept in the OS keyring).
    #[arg(long)]
    pub(crate) oauth: bool,
    /// The protocol era to connect in.
    #[arg(
        long, value_name = "MODE", value_parser = ["legacy", "auto", "modern"],
        help = "Protocol era: `legacy` (the initialize handshake), `auto` (2026-07-28 when \
                the server has it, else the handshake) or `modern` (2026-07-28 only). A \
                server saved with --db uses the mode it was saved with unless this is given"
    )]
    pub(crate) protocol: Option<String>,
}

impl SourceArgs {
    /// Returns the transport auth for an HTTP source.
    pub(crate) async fn transport(
        &self,
        url: &str,
    ) -> Result<mcp_core::transport::TransportOptions, Failure> {
        if (self.bearer_env.is_some() || self.oauth) && plain_http(url) {
            style::warn(format!(
                "{url} is plain http: the token is sent unencrypted"
            ));
        }
        if let Some(var) = &self.bearer_env {
            let token = std::env::var(var).map_err(|_| Failure::NoToken(var.clone()))?;
            return Ok(mcp_core::transport::TransportOptions {
                bearer_token: Some(token.trim().to_owned()),
                oauth: None,
            });
        }
        if self.oauth {
            let secrets: std::sync::Arc<dyn mcp_auth::SecretStore> =
                std::sync::Arc::new(mcp_auth::KeyringStore::default());
            let options = mcp_auth::OAuthOptions {
                client_name: "coco-mcp".into(),
                ..mcp_auth::OAuthOptions::default()
            };
            style::status("Authorizing", format!("{url} (a browser window may open)"));
            let auth = mcp_core::AuthRef::OAuth {
                keyring_id: format!("oauth:{url}"),
            };
            return Ok(mcp_auth::resolve(&auth, url, secrets, &options).await?);
        }
        Ok(mcp_core::transport::TransportOptions::default())
    }
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Connect, list tools/resources/prompts and print the snapshot as JSON.
    Snapshot {
        #[command(flatten)]
        source: SourceArgs,
        /// Write the snapshot to this file instead of stdout.
        #[arg(long, value_name = "FILE")]
        out: Option<PathBuf>,
        /// Command and arguments for a `stdio` source (after `--`).
        #[arg(last = true)]
        trailing: Vec<String>,
    },
    /// Write static documentation of a server into a folder.
    #[command(
        about = "Write static documentation of a server into a folder: a self-contained \
                 `index.html` that opens anywhere offline, and `spec.json`, the snapshot \
                 it was rendered from. Takes the same sources as `snapshot`"
    )]
    Docs {
        #[command(flatten)]
        source: SourceArgs,
        /// The folder to write into.
        #[arg(
            long,
            value_name = "DIR",
            default_value = "mcp-docs",
            help = "The folder to write into, created when missing. Only the files written \
                    are touched"
        )]
        out: PathBuf,
        /// The files to write, comma-separated: `html` (index.html), `md`
        /// (README.md) and `json` (spec.json).
        #[arg(long, value_name = "LIST", value_delimiter = ',',
              default_value = "html,md,json", value_parser = ["html", "md", "json"])]
        format: Vec<String>,
        /// Command and arguments for a `stdio` source (after `--`).
        #[arg(last = true)]
        trailing: Vec<String>,
    },
    /// Call a tool and print the result as JSON.
    #[command(
        after_help = "Put the tool and its options before -- and the server command after it.\n  \
                            coco-mcp --cli call stdio add --args '{\"a\":2,\"b\":3}' -- mcp-mockserver"
    )]
    Call {
        #[command(flatten)]
        source: SourceArgs,
        /// Tool name.
        tool: String,
        /// Arguments as a JSON object.
        #[arg(long, default_value = "{}", value_name = "JSON")]
        args: String,
        /// Command and arguments for a `stdio` source (after `--`).
        #[arg(last = true)]
        trailing: Vec<String>,
    },
    /// Read a resource and print the result as JSON.
    Read {
        #[command(flatten)]
        source: SourceArgs,
        /// Resource URI.
        uri: String,
        /// Command and arguments for a `stdio` source (after `--`).
        #[arg(last = true)]
        trailing: Vec<String>,
    },
    /// Get a prompt and print the result as JSON.
    Prompt {
        #[command(flatten)]
        source: SourceArgs,
        /// Prompt name.
        name: String,
        /// Arguments as a JSON object of strings.
        #[arg(long, default_value = "{}", value_name = "JSON")]
        args: String,
        /// Command and arguments for a `stdio` source (after `--`).
        #[arg(last = true)]
        trailing: Vec<String>,
    },
    /// Compare two snapshots and classify every change.
    #[command(
        about = "Compare two snapshots and classify every change (exit 1 when any is \
                 breaking, 2 when a list could not be compared)"
    )]
    Diff {
        /// Earlier side: a snapshot file, `stdio:<command>`, an http(s) URL, or `saved:<name>[~N]` (needs --db).
        #[arg(value_name = "A")]
        before: String,
        /// Later side, same forms.
        #[arg(value_name = "B")]
        after: String,
        /// Extra HTTP header for live http(s) sides (`Name: value`); repeatable.
        #[arg(long = "header", short = 'H', value_name = "HEADER")]
        headers: Vec<String>,
        /// Bearer token from this environment variable for live http(s) sides.
        #[arg(long, value_name = "VAR")]
        bearer_env: Option<String>,
        /// Authorize live http(s) sides with OAuth 2.1.
        #[arg(long)]
        oauth: bool,
        /// Protocol era for live sides: `legacy`, `auto` or `modern`.
        #[arg(long, value_name = "MODE", value_parser = ["legacy", "auto", "modern"])]
        protocol: Option<String>,
        /// Human-readable listing instead of JSON.
        #[arg(long)]
        text: bool,
    },
    /// Print the servers saved with --db as an `mcpServers` block for MCP clients.
    #[command(
        about = "Print the servers saved with --db as an `mcpServers` block for MCP clients. \
                 Secrets are never exported: bearer tokens become placeholders"
    )]
    ExportConfig {
        /// Only the server saved under this name.
        #[arg(long)]
        server: Option<String>,
    },
    /// Add servers to the database given with --db from an `mcpServers` file.
    #[command(
        about = "Add servers to the database given with --db from an `mcpServers` file \
                 written by another MCP client or by `export-config`. A bearer token in the \
                 file is moved into the keyring"
    )]
    ImportConfig {
        /// The configuration file to read.
        path: PathBuf,
    },
    /// List recorded calls from the database given with --db.
    History {
        /// Only calls to the server saved under this name.
        #[arg(long)]
        server: Option<String>,
        /// Maximum rows.
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
}

/// Whether `url` is `http://` to a host other than this machine.
///
/// A token would travel there in clear text.
fn plain_http(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or(authority);
    !(host.starts_with("127.") || host.starts_with("localhost") || host.starts_with("[::1]"))
}
