# Glossary

What each word means in Coco's docs and code, and the item that carries it. A
new word that names something listed here uses the listed word instead.

**agent**: a program that connects to the gateway to use the servers Coco
knows, such as a coding agent: `Agent`
([traffic.rs](../apps/desktop/src/gateway/traffic.rs)).

**baseline**: the stored snapshot a newer one is compared with. A snapshot
with a list that failed is never one: `Store::add_snapshot`
([store.rs](../crates/mcp-store/src/store.rs)).

**bridge**: the way from the GPUI thread to the tokio runtime and back:
`Bridge` ([bridge.rs](../apps/desktop/src/bridge.rs)).

**call**: one use of a server that History records, a tool call, a resource
read or a prompt: `CallRecord`
([records.rs](../crates/mcp-store/src/records.rs)).

**change**: one difference between two snapshots, with its severity: `Change`
([change.rs](../crates/mcp-diff/src/change.rs)).

**channel**: how this copy of Coco was installed, which decides the command
that upgrades it: `Channel`
([channel.rs](../crates/coco-update/src/channel.rs)).

**digest**: the hash that says whether two snapshots hold the same:
`Snapshot::digest` ([snapshot.rs](../crates/mcp-core/src/snapshot.rs)).

**era**: which form of the protocol a session speaks, legacy or modern
(2026-07-28 and later): `Era`
([lifecycle.rs](../crates/mcp-core/src/lifecycle.rs)).

**failure**: why something the app or the command line was asked for did not
happen, in words for a person. The app's is `Failure`
([failure.rs](../apps/desktop/src/failure.rs)), and a crate under it returns
an error of its own type.

**fault**: a way the mock server misbehaves on purpose, set by a command-line
switch: `Faults` ([faults.rs](../crates/mcp-mockserver/src/faults.rs)).

**feature**: something the app offers that a server or its version may not
support: `Feature` ([features.rs](../apps/desktop/src/features.rs)).

**flow**: one headless run of the real window against the mock server, which
draws some of the renders ([flows](../apps/desktop/tests/screenshots)).

**fold**: a tree node, a section or a log row that is closed. Everything
starts open: `TreeFolds`
([tree_folds.rs](../apps/desktop/src/views/json/tree_folds.rs)).

**form**: the fields drawn for a tool's input schema: `FormModel`
([model.rs](../crates/mcp-schema-form/src/model.rs)). The settings of a server
are its settings form: `ServerForm`
([server_form.rs](../apps/desktop/src/state/server_form.rs)).

**gap**: something a reader of the exported docs would miss, such as a tool
without a description: `Gap`
([readiness.rs](../crates/mcp-docs/src/readiness.rs)).

**gateway**: the local server between an agent and Coco's servers: `Gateway`
([server.rs](../crates/mcp-gateway/src/server.rs)).

**history**: the recorded calls of a server, and the mode that lists them:
`HistoryLoad` ([call_history.rs](../apps/desktop/src/state/call_history.rs)).

**item**: one row of the middle list, a tool, a resource, a template, a prompt
or a recorded call: `Item`
([listing.rs](../apps/desktop/src/state/listing.rs)).

**list failure**: a list the server advertises but could not deliver:
`ListFailure` ([snapshot.rs](../crates/mcp-core/src/snapshot.rs)).

**log row**: one line of a server's log, a message or a note: `LogRow`
([log_row.rs](../apps/desktop/src/state/log_row.rs)).

**mode**: what the middle list shows of a server, one of Tools, Resources,
Prompts, History and Server: `Mode`
([mode.rs](../apps/desktop/src/state/mode.rs)).

**namespace**: the name of a server in the gateway, which is its path and the
prefix of its tools at the root: `RelayServer`
([server.rs](../crates/mcp-gateway/src/server.rs)).

**notice**: what Coco says when a newer release is out: `Notice`
([state.rs](../crates/coco-update/src/state.rs)).

**package manager**: what a JavaScript install came through, one of npm, pnpm,
Yarn and Bun: `PackageManager`
([channel.rs](../crates/coco-update/src/channel.rs)).

**policy**: how a session answers a server's own requests, by asking a person
or by itself: `ServerRequestPolicy`
([handler.rs](../crates/mcp-core/src/handler.rs)).

**protocol mode**: the setting that picks the era, one of Legacy, Auto and
Modern: `ProtocolMode` ([spec.rs](../crates/mcp-core/src/spec.rs)).

**relay**: passing a message between an agent and a server unchanged
([relay.rs](../crates/mcp-gateway/src/relay.rs)).

**render**: a picture a flow draws of the window, compared with its reference
in [screenshots](screenshots).

**request**: a JSON-RPC message that expects an answer. One a server sends to
Coco is a server request: `ServerRequest`
([event.rs](../crates/mcp-core/src/event.rs)).

**response**: what the detail pane shows of the last call of a selection:
`Response` ([calls.rs](../apps/desktop/src/calls.rs)).

**root**: a folder or file the client offers to a server: `Root`
([event.rs](../crates/mcp-core/src/event.rs)).

**screen**: which part of the window is in front, the server or its settings
form: `Screen` ([server_form.rs](../apps/desktop/src/state/server_form.rs)).

**secret**: a bearer token or a set of OAuth credentials, which only the
system's keyring holds: `SecretStore`
([secrets.rs](../crates/mcp-auth/src/secrets.rs)).

**selection**: the item the detail pane shows, with what was typed for it:
`Selection` ([call.rs](../apps/desktop/src/views/detail/call.rs)).

**server**: an MCP server Coco connects to. How to reach it: `ServerSpec`
([spec.rs](../crates/mcp-core/src/spec.rs)). How it is stored: `ServerRecord`
([records.rs](../crates/mcp-store/src/records.rs)). What the window holds of
it: `ServerEntry`
([server_entry.rs](../apps/desktop/src/state/server_entry.rs)).

**session**: one live connection to a server: `Session`
([session.rs](../crates/mcp-core/src/session.rs)).

**severity**: how much a change matters to a client: breaking, compatible or
cosmetic: `Severity` ([change.rs](../crates/mcp-diff/src/change.rs)).

**snapshot**: everything a server listed at one moment, with who it said it
was: `Snapshot` ([snapshot.rs](../crates/mcp-core/src/snapshot.rs)).

**source**: where a command of the command line reads from, a live server, a
file or a saved snapshot: `Source` ([source.rs](../apps/cli/src/source.rs)).

**upstream**: the real server, as the gateway reaches it: `Upstream`
([upstream.rs](../crates/mcp-gateway/src/upstream.rs)).
