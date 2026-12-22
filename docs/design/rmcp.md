# rmcp

How `mcp-core` and `mcp-auth` use the `rmcp` crate, whose version is in
[the stack](architecture.md#the-stack). Trust the pinned source over memory.

## Starting a session

- `serve_client_with_lifecycle_and_ct(handler, transport, lifecycle, token)`
  starts a session and returns a `RunningService`; `service.peer().clone()`
  is the cloneable `Peer<RoleClient>`. The lifecycle comes from the server's
  `ProtocolMode` (`mcp_core::lifecycle`): `Initialize` for Legacy,
  `Discover` with 2026-07-28 for Modern, `Auto` for Auto. In either era
  `peer_info()` is a `ServerPeerInfo`, so `Session::server_info` and the
  snapshot read one shape. The session's `Era` comes from the agreed
  version.
- Auto discovers with 2026-07-28 alone: a discover lifecycle at a legacy
  version belongs to neither era. When a server does not answer
  `server/discover`, rmcp falls back to the handshake by itself. When it
  answers without that version, rmcp returns `NoCompatibleProtocolVersion`.
  The session then opens a second transport (over stdio, a second process)
  and starts with the handshake. Tests pass the opener to
  `Session::connect_with_transports`.
- Once rmcp's stdio server has seen a first request other than `initialize`,
  it keeps requiring per-request metadata. Refusing discovery in the handler
  would therefore refuse the handshake that follows too. The mock server's
  `--legacy-only` answers `server/discover` in a transport wrapper
  (`mcp_mockserver::legacy::RefuseDiscover`) before the server sees it; over
  HTTP, where every modern request stands alone, its handler refuses it.
- There is no transport observer hook: `mcp_core::transport::TracedTransport`
  wraps any `Transport<RoleClient>` and classifies messages by JSON shape.

## Requests

- The list and read helpers of rmcp answer from a cache kept by `ttlMs`, and
  hand back a stale copy when the server fails. So lists, reads and
  completions go out through `send_cancellable_request` and never through
  them.
- Every call, read and get goes out through `send_cancellable_request`
  with a `mcp_core::RequestControl`. Cancelling it, or running past the
  request timeout, sends `notifications/cancelled`; its progress token names
  the `notifications/progress` that belong to the request. The app keeps one
  per pending response (`calls::Waiting`) and shows the latest progress and a
  running clock under the Cancel button (⌘.). Reads do not use rmcp's
  `Peer::read_resource`, which caches: a subscribed resource must read as it
  is now. A request the server withdraws (`EventKind::RequestCancelled`)
  leaves the dialog queue unanswered.
- Tool argument type errors come back as `CallToolResult { isError: true }`,
  unknown tools and resources as JSON-RPC errors.
- `SessionOptions::keepalive` pings a server that has been quiet for that
  long with nothing of ours in its hands. When the ping goes unanswered as
  long again, the session fails. A slow call is not a silent server. A
  request given up on (timed out or cancelled) is struck from the
  transport's record (`Heard::forget`), or the keepalive would wait on it
  forever. A modern session never pings: 2026-07-28 has no `ping`, and a
  stdio server that exits still ends the session.

## Input rounds

- A 2026-07-28 server answers `input_required` when it needs sampling,
  elicitation or roots. The rmcp helpers that drive the rounds carry no
  `RequestControl`, so `Session::request` runs them:

  - Each input request is read from its JSON into a `ServerRequestKind` and
    answered by `CocoClient::answer`, the same policy and dialog a legacy
    server's own request goes through.
  - The request is then sent again with a new id, the answers and the
    `requestState` echoed as sent.
  - There are at most `MAX_INPUT_ROUNDS` (10). The request timeout applies
    to each round, and cancel and progress follow the latest.

- `ElicitationMode::Url` carries `elicitationId` as optional, which
  2026-07-28 drops. A missing one is an empty text to rmcp, and the session
  reads an empty one as none.
- The client declares both elicitation modes. Accepting a URL elicitation
  opens the URL in the browser, so the headless flows decline one.
- Server requests arrive as `EventKind::ServerRequest` and queue in
  `AppState.pending`; the dialog answers the head via `ServerRequest::respond`.

## Notifications

- Notifications on a `subscriptions/listen` stream go to its `Subscription`
  alone, never to the `ClientHandler`. One stream per modern session is kept
  by `mcp-core`'s private `listen` module. It carries the list changes the
  server announces and the resources subscribed to. Subscribing or
  unsubscribing opens it again with the new set and answers once the server
  acknowledged it. Its notifications become the usual `ListChanged` and
  `ResourceUpdated` events. An abrupt end opens it again after a doubling
  wait; a graceful one waits for the next change. What it does on its own is
  logged as `EventKind::Note` rows.
- A `*/list_changed` notification reads that list again in place
  (`Session::relist`), keeping the session; what it added or altered is
  marked in the list until selected. A `resources/updated` for a subscribed
  resource reads it again under the response already shown, without a
  history row, since nobody asked for that read.

## Bounds

- What a server sends is bounded before it is kept. A list ends after
  `MAX_LIST_PAGES` or when a cursor repeats, and a child's stderr line is
  cut at `STDERR_LINE_LIMIT`. A URL a server asks the client to open must be
  `http` or `https` (`handler::web_url`), and so must the OAuth
  authorization endpoint (`oauth::browser_url`). The loopback listener turns
  away a redirect whose `state` is not the one this flow issued.

## Types and macros

- Most model structs are `#[non_exhaustive]`: use constructors or
  `serde_json::from_value(json!({..}))`. Capability builders only exist with
  the `server`/`macros` features.
- Sampling and roots are `#[deprecated]` (SEP-2577) but still used by
  servers: `#![allow(deprecated)]` where they are touched.
- `Peer<RoleServer>::elicit::<T>` needs `rmcp::elicit_safe!(T)` and reports
  decline/cancel as `Err`.
- `tokio::sync::watch::Sender::send` drops without receivers; use
  `send_replace`.
- The HTTP client of rmcp removes a tool with invalid `x-mcp-header`
  annotations from `tools/list` inside its own transport, before
  `TracedTransport` sees the message. It says so only through `tracing`, so
  the app cannot show a tool dropped that way.

## Authorization

- rmcp's `auth` module covers discovery, RFC 8414 metadata, dynamic client
  registration, PKCE and refresh; `mcp-auth` adds the keyring store, the
  loopback listener and orchestration. `auth_header` takes the bare token.
- A connect the server turns away for want of authorization keeps its
  `WWW-Authenticate` challenge (`ServerEntry::auth_challenge`), and the next
  OAuth attempt starts from it (`AppState::oauth_options`). The server is
  shown as its settings with the failure under the fields, where a token is
  changed. For an OAuth server the form adds Authorize, which drops the
  stored OAuth credentials and runs the flow again.

## The keyring

- The Windows Credential Manager refuses a secret over 2560 bytes, and
  `keyring` writes text there as UTF-16. That leaves 1280 characters, fewer
  than many JWTs and OAuth credential sets. A longer secret is kept by
  `KeyringStore` in several entries (`mcp-auth/src/parts.rs`): the entry
  under the key holds a header naming the parts, `{key}:part:{id}:{n}`. Go
  through `KeyringStore`, never `keyring::Entry`, or long secrets fail on
  Windows alone.
