# The gateway

The gateway stands between a coding agent and the servers Coco knows, so
that Coco sees and records what the agent asks. The relay is `mcp-gateway`,
and `apps/desktop/src/gateway.rs` runs it for the window.

## A path per server

- The agent connects to `http://127.0.0.1:<port>/<namespace>` as it would to
  the server itself.
- The gateway opens the real server behind that path: a process for a stdio
  server, an HTTP session for an HTTP one.
- Every JSON-RPC message passes through in both directions, unchanged. The
  gateway tells an `Observer` what went by.
- On a path the gateway does not interpret the protocol. It negotiates no
  version, answers no request and rewrites no name, so the agent sees what the
  server sent.

## The root

The root merges every included server into one, for an agent that connects
once (`crates/mcp-gateway/src/aggregate.rs`). It answers the agent as a server
of its own and speaks to each real server as a client.

- Tools and prompts are listed as `namespace__name` and routed by that prefix.
- Resources keep the URIs their server sent. One is routed to the server that
  listed it, linked it in a tool result, or has a template for it.
- A request goes to one server under the agent's own id. What a server asks of
  the agent carries an id that says which server asked.
- A list is asked of every server and put together. A server that fails is
  left out of the answer.
- Only the `initialize` handshake is spoken. An agent that asks
  `server/discover` is told the method is not there, and falls back.

## Sessions

- The agent speaks streamable HTTP. A request is answered on a
  `text/event-stream` and anything else with `202`. A `GET` opens the stream
  for what the server says on its own.
- Each agent connection has its own upstream session, opened when the agent
  first posts.
- The session closes on `DELETE`, when the server ends, when the agent is idle
  for too long, or when the gateway stops.

## Who may connect

The gateway calls servers with the user's stored credentials. So it answers:

- only on `127.0.0.1`;
- only with the access token it was started with;
- only for the `Host` and `Origin` of this machine.

## In the window

- Settings > Gateway turns it on, sets its port, shows the access token and
  says which servers it answers for, under which paths.
- The credentials of each server come from the keyring and are never typed
  there.
- What an agent does lands in the log of the server it went to, under the
  agent's name.
- A tool call, a prompt or a resource read is kept in History, up to
  `MAX_AGENT_CALLS` for each server.
