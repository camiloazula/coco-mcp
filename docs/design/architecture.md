# Architecture

What Coco MCP is made of: the layers, the crates, the dependencies and the
licences.

## Rust only

**Rust only.** No JavaScript, TypeScript, web view, Node or Electron.
One exception, outside the app: the page Export Docs writes
(`crates/mcp-docs/src/page.js`) carries a short script of plain
JavaScript for its filter, theme switch, copy buttons and the
sidebar's current-item highlight. It is a string
in the output, runs only in the reader's browser, uses no library and
fetches nothing, and the page reads in full without it. Coco itself runs
none of it.

**No web engine.** The UI is GPUI. `wry`, `tao`, `webview2-com` and any
gpui-kit WebView feature are banned in `deny.toml`.

**No code from the Zed repository.** Only the published `gpui-pre` crate
(Apache-2.0) and gpui-kit (Apache-2.0).

## The layers

**The core is UI-free.** Nothing under `crates/` depends on `gpui` or
`gpui-kit`; everything the app does is reachable from a test without a
window.

The command line is the `coco-cli` library (`apps/cli`), UI-free and with no
dependency on `mcp-mockserver`; the binary hands it the words after `--cli`.
Its end-to-end tests live in `apps/desktop/tests/cli/` and run the one
binary with `--cli`. They find the standalone `mcp-mockserver` binary next
to it in the shared target directory rather than importing the crate. So
`just test-app` (and CI) build the mock server first; `just mock` runs it
directly.

## One binary

**One binary, plainly built.** `cargo build --release` of the package
`coco-mcp` is the whole build. The release workflow runs exactly that on
each platform and attaches the result to the GitHub release. There is no
installer, code signing, notarization or store pipeline. There is no second
binary either: the command line is `coco-mcp --cli`.

## The crates

```
crates/mcp-core          rmcp client wrapper: ServerSpec, Session, Snapshot, events
crates/mcp-schema-form   JSON Schema -> FormModel -> JSON value; no UI
crates/mcp-store         SQLite: servers, snapshots, calls, settings
crates/mcp-auth          keyring SecretStore, rmcp CredentialStore, loopback, OAuth orchestration
crates/mcp-diff          Snapshot -> classified diff (breaking / compatible / cosmetic)
crates/mcp-exchange      shared formats both ways: JSON-RPC, curl, client config, JSONL, Markdown
crates/mcp-docs          Export Docs: a server's documentation as an offline page, Markdown and its JSON spec
crates/mcp-gateway       local gateway between an agent and Coco's servers: a path per server relayed unchanged, a root that merges them, an access token, an observer
crates/mcp-mockserver    hermetic test server: two schemas, faults, both eras, stdio and HTTP
crates/coco-update       update notice: latest release, update.json, install channel and command
apps/cli                 coco-cli library: snapshot, call, read, prompt, history, diff, import/export-config
apps/desktop             the one binary (package coco-mcp): --desktop draws the GPUI views, --cli hands over to coco-cli
```

## Dependencies and licences

**Fully open source stack.** Every dependency is MIT, Apache-2.0, BSD,
MPL-2.0, ISC or Zlib (plus the permissive dedications listed in
`deny.toml`). No GPL/AGPL/LGPL, no source-available. Our code is
MIT OR Apache-2.0. `cargo deny check licenses` enforces this locally and
in CI. Any per-crate exception goes in `deny.toml` with a justification.
The same applies to assets: the two bundled fonts are SIL OFL 1.1 and the
app never asks the OS for a proprietary face.

**Reuse crates before writing anything.** Hand-write only what has no
adequate crate, and say why in a comment at the top of that module.

State the licence of any new dependency in the commit message, and run `just
notices` after any change to `Cargo.lock` or a manifest. It generates
`THIRD-PARTY-NOTICES.md` from them with cargo-about 0.9.2, through
`about.toml` and `about.hbs` (`.github/scripts/notices.sh`). The file names
the digest of what it was generated from, and `just notices-check` fails
when any of it moved.

The notices hold, in this order:

- Every crate the released binary is built from, for the four released
  targets, with its licence expression.
- Each licence's text once, as SPDX publishes it at the release the script
  pins, with the crates taken under it. A crate is taken under Apache-2.0
  when it offers that, else under the first licence of `about.toml`'s order
  it offers.
- The two fonts' notices.

The release archives carry the file and the About window links to it.

## The stack

| Concern | Crate | Version | Licence | Notes |
|---|---|---|---|---|
| MCP protocol, transports | `rmcp` | 3.9 | Apache-2.0 | Client (`mcp-core`): `client`, `transport-child-process`, `transport-streamable-http-client-reqwest`, `reqwest`, `auth`, `elicitation`; `mcp-auth` uses `client`, `auth`, `reqwest`, `transport-streamable-http-client-reqwest`. Mock server: `server`, `macros`, `schemars`, `transport-io`, `elicitation`, `transport-streamable-http-server`. |
| UI engine | `gpui` = `gpui-pre` | **=0.3.2** | Apache-2.0 | The revision gpui-kit 0.6.1 resolves. Never float. |
| Widgets | `gpui-kit` | **=0.6.1** | Apache-2.0 | Features `component`, `assets`, `tree-sitter`. `gpui_kit::*` is GPUI; `gpui_kit::component::*` the widget layer. |
| Async runtime | `tokio` | 1.53 | MIT | Multi-thread runtime on a background thread; bridged to GPUI via channels. |
| Serialization | `serde`, `serde_json` | 1 | MIT/Apache-2.0 | `preserve_order` so unknown spec fields survive. |
| JSON Schema | `jsonschema` | 0.56 | MIT | Validation only. `schemars` 1.2 for our own types. |
| Storage | `rusqlite` (`bundled`) | 0.41 | MIT | `rusqlite_migration` 2.7. |
| Secrets | `keyring` | 4.2 | MIT/Apache-2.0 | Never write secrets to SQLite or logs. |
| OAuth 2.1 | via `rmcp` `auth` | | | `axum` 0.8 loopback listener, `open` 5.4 opens the browser. |
| HTTP client | `reqwest` | 0.13 | MIT/Apache-2.0 | rustls only; `openssl-sys`/`native-tls` banned. |
| Paths, config | `directories` 6, `toml` 1.1 | | MIT/Apache-2.0 | |
| Logging | `tracing*` | | MIT | The log drawer is fed from an in-memory broadcast, not `tracing`. |
| CLI | `clap` | 4.6 | MIT/Apache-2.0 | |
| CLI output style | `anstyle`, `anstream` | 1.0 | MIT/Apache-2.0 | Cargo's palette and terminal-aware streams; both arrive with clap. `apps/cli/src/style.rs` holds the palette and the status-line helpers. |
| Command lines | `shlex` | 2.0 | MIT/Apache-2.0 | POSIX quoting for a stdio server's command line (`mcp_core::command_line`, `split_command_line`): the server form, `ServerSpec::label`, and `coco`'s `stdio:` sources and saved-server names; already in the graph through `cc`. |
| URLs | `url` | 2 | MIT/Apache-2.0 | HTTP endpoints and OAuth in `mcp-core`; URL elicitations in the mock server. |
| Errors | `thiserror` 2 / `anyhow` 1 | | MIT/Apache-2.0 | |
| Versions | `semver` | 1.0 | MIT/Apache-2.0 | Release versions in the update notice; already in the graph through `rustc_version`. |
| Time, ids, digest | `time`, `uuid` v7, `sha2`, `hex` | | MIT/Apache-2.0 | |
| Licence audit | `cargo-deny` | any current | | `just deny` locally; `EmbarkStudios/cargo-deny-action@v2` in CI. |
| Third-party notices | `cargo-about` | 0.9.2 | | `just notices` writes `THIRD-PARTY-NOTICES.md` from the lockfile (`cargo install cargo-about --version 0.9.2 --locked --features cli`); `just notices-check` (in `just check`, CI and the release workflow) needs no tool. |
| Fonts | Inter 4.0, Geist Mono 1.5 | | OFL-1.1 | Embedded from `apps/desktop/assets/fonts/`, registered in `theme::install`. |
