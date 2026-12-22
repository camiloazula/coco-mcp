# The mock server

`mcp-mockserver` is the hermetic MCP server the tests and the headless flows
run against. Nothing shipped links it.

## Faults and tools

- The mock server's faults (`--no-templates`, `--broken-resources`,
  `--stalled-resources`, `--ignore-pings`, `--paged-resources`) and tools
  (`progress`, `stderr`, `exit`, `elicit` with a `url`) give each unhappy
  path a test. `exit` only ends a server serving its own process over stdio.
  `rows`, `text` and `markdown` return results as large as asked, the
  `long` prompt one message of `json`, `text` or `markdown`, and the
  resources under `mock://big/` (three listed at 256 KB, and the template
  `mock://big/{kind}/{kilobytes}` for any size) the same three kinds, for
  trying the window against a long answer of every kind from every mode.

## Both eras

- The mock server speaks both eras from one binary, over stdio and HTTP. On
  a 2026-07-28 request `elicit`, `sample` and `roots` answer `input_required`
  (`elicit` with `repeat` keeps asking, to reach the round limit), `bump` and
  `add_resource` notify the open `subscriptions/listen` streams, and `log`
  reads the level from the request. The era faults: `--legacy-only` (no
  discovery, no 2026-07-28), `--modern-only` (2026-07-28 only, no handshake)
  and `--legacy-versions` (discovery that offers only older versions, which
  sends Auto to a second transport). Its HTTP mode keeps one server behind
  every session, since a modern request has none.
  The headless flows fail when `target/debug/mcp-mockserver` is missing;
  `just test-app` builds it first.
