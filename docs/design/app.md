# The app

How the desktop app keeps its model and draws it.

## Connecting

- On connect the app diffs the fresh snapshot against the last stored one,
  and stores it only when the digest changed. This happens off the GPUI
  thread and before the server shows as connected. A snapshot with a list
  that failed is refused by `Store::add_snapshot`, for the app and `coco
  --db` alike, so a baseline always has every list. The diff skips a failed
  list, so it never decides what is stored.
- A list the server advertises but cannot deliver does not fail the connect.
  The list is left empty by `Session::snapshot`, which names it in
  `Snapshot::list_failures` under one of the `mcp_core::list_method` names.
  Method-not-found is an empty list, not a failure. Once a list times out,
  the lists after it are named without being requested, so a server that
  stopped answering costs one request timeout, not one per list. Each part
  says so in its own way:

  - The diff (`mcp-diff`) skips the list and names it in
    `SnapshotDiff::skipped`, which every diff summary ends with.
  - The app shows it in the list column, the sidebar count and the status
    bar, and in the detail pane of a mode it left with no items.
  - The command line warns, and `coco diff` exits 2 when a list was not
    compared and nothing that was compared is breaking.

## Persistence

- A database that could not be opened, or a database or keyring write that
  failed, sets `AppState.persistence`, which the status bar shows. Nothing
  claims to be saved without a database: adding, editing and importing
  servers are refused. Only a model built without one on purpose (demos,
  tests) keeps servers in memory.
- Adding, editing and importing servers write off the GPUI thread
  (`AppState::in_background`): the row first, then the bearer token, then
  the removal of a token the server no longer uses. The sidebar changes and
  the form closes only once the row is saved, so a save the database
  refuses leaves the keyring as it was.
- Startup reads only what the first frame draws: the server rows and the
  theme. A server's recorded calls are read the first time its History is
  shown, off the GPUI thread (`AppState::show_history`). Until then its
  counts in the sidebar and the filter row are blank, and the list says it
  is reading. No key selects a call, the detail pane shows none, and a
  history export waits for them. Calls recorded meanwhile are merged with
  the stored ones by id (`persistence::merge_history`), so none is lost or
  listed twice.
- The History filter matches a call's whole content. Each row carries
  `Item::text`, which `state::search_text` builds once per call. It holds
  the kind, name, outcome, error, arguments and result, lowercased and cut
  at `SEARCH_TEXT_LIMIT`. The text is kept in `CallHistory::search_text`
  until the call leaves, so a keystroke costs one pass over strings already
  built.
- Keyring reads leave the GPUI thread too. The edit form fills in a stored
  bearer token when it arrives, keeps one typed meanwhile and refuses to
  save an empty one before then. Copy Bearer Token copies once it is read.
- Deleting a server, clearing its history and forgetting its credentials ask
  first, through one dialog (`state::Confirm`). The dialog's index follows
  its server when another is deleted. Deleting one recorded call
  (`AppState::delete_call`) does not ask, since the row names what goes.
  Each writes off the GPUI thread and changes what is shown only once the
  database or the keyring agreed.
- The Server view lists the snapshots stored for a server, read the first
  time it is shown, and compares any two in the change banner's terms. The
  menu's File > Compare with Snapshot File… shows the diff against a file in
  the banner.
- Calls are listed by `julianday(at)`, not by the text of `at`: RFC 3339
  drops trailing zeros from the fraction, so text sorts wrongly within one
  second.

## The log

- Connecting again never clears a server's log: the rows of the session that
  ended may be the only record of why it did. A connect appends a `session`
  note row (`LogRow::session_break`) that every log filter shows and a log
  export writes. The only way to empty the log is `clear_log`, and the row
  cap still bounds it.
- The cap drops rows from the front, so a row's index shifts. Every row
  therefore carries an id its server hands out (`LogRow::row_id`). Folds,
  list measurements, the copy menu and the expanded row key on it, so
  neither the cap nor Clear moves them onto another row.
- The log drawer's level dropdown hides server log messages below the chosen
  level, those already shown included. It also asks a server that declares
  `logging` to send from that level (`logging/setLevel`; every level is
  `debug`), and asks again after a reconnect. A modern session sends no
  `logging/setLevel`: the session keeps the level and puts it in the `_meta`
  of every request, and the server logs only while one runs. Rows without a
  level always pass. A server's `notifications/message` carries its level
  onto the row, and `error` and above are error rows.
- The log drawer opens and closes only by its header buttons, `⌘J` and
  `⌘⇧J`, the View menu and the palette. It never closes by Esc: reading a
  log must not end by accident. Zoomed (`LogView::is_zoomed`), it takes the
  columns' place between the title bar and the status bar; the columns keep
  their sizes. Hiding the drawer drops the zoom, so `⌘J` always brings back
  the drawer at its height. The zoom and show/hide buttons stay in the
  collapsed header; Clear, the filters and the level only show with rows.
  Neither flag is persisted.
- The log drawer's text filter (`⌘F`, the field in its header) shows the
  rows with the text in their method, their agent's name or their payload.
  It matches as typed and whatever the case, like the list's filter: one
  substring, no syntax. It works with the kind filter and the level, and a
  session separator passes it too.
  - A row carries its payload's text lowercased (`LogRow::search`), built on
    the runtime with the row. The text is a string's own, else the compact
    JSON, or the kept head of a cut payload.
  - Which rows match is kept per server and filter (`state::LogHits`),
    because the header counts the passing rows and the drawer lists them on
    every frame. Each row is matched once, as it is logged. A full log, 32
    MB, is matched again in a few milliseconds when the text changes.
  - The match is marked in the row (`find.rs`). A match the preview does not
    reach is shown as an excerpt of the payload around it, printed once per
    row drawn (`log_search::Hits`).
  - The filter, the copies and the marks all lower a text one character at a
    time (`find::lower`). The standard `str::to_lowercase` treats a word's
    last sigma apart, and a copy made with it would disagree with the mark.
  - Esc does in the filter's field what it does in the list's filter, and
    leaves its text and the drawer alone. The field's button empties it.
  - Every text field of gpui-kit binds `⌘F` to a search only a code editor
    has, and a field without one keeps the key. So `⌘F` is bound to the
    filter in a field's context too. Two places are left out: a dialog, and
    the `CodeEditor` context the raw editors are drawn in, which keep their
    search.
  - Another text closes the open rows, as another kind or level does. Below
    `log_search::ROOMY` the level's deprecation note gives way to the field, so
    the header's buttons stay in a window at its smallest. The field takes
    clicks for itself: the header toggles the drawer from anywhere else on
    it.
- The log drawer follows its newest row (`FollowMode::Tail`) until it is
  scrolled up. Rows open independently of each other (`LogView::expanded` is a
  set of row ids), so a request reads beside its response. The row a click
  toggles is scrolled to the top of the drawer, opened or closed
  (`LogList::sync`), within the same server's log only. Several rows closing
  at once (Clear, the cap) scroll nothing. A headless flow addresses rows
  near the end, or filters the log first, rather than a fixed index.

## Cost per frame

A long session must not cost more per frame than a short one.

- **A log row is built on the runtime** (`Bridge::forward_events` with
  `state::incoming`). There a payload over `LOG_PAYLOAD_LIMIT` is replaced
  by a marker holding its head and `originalBytes`. The row, its copy menu
  and a log export therefore all say what was left out.
- **A server's log is drained from the front** past `LOG_BYTE_BUDGET`, which
  counts rows as compact JSON. The parsed values they hold take a few times
  that, still bounded.
- **Reconnecting keeps every log row within that budget.** When the server
  repeats a discovery reply, its row can share the parsed JSON and search
  text with a recent row. Only identical compact JSON qualifies, including
  object key order. Each row retains its own timestamp and request id.
- **The drawer** takes the filtered row indices once per frame, borrows each
  row it draws, and builds a row's copy menu only when it opens.
- **The middle list** is built once per change of what it lists, and shared
  by every read. What it lists depends on the selected server, its snapshot
  or history, the mode and the filter. In `ServerEntry` the snapshot and
  history sit behind setters that bump a revision, so a change cannot skip
  the rebuild. Its rows are drawn by `uniform_list`, which builds only the
  rows in view, and a key that moves the selection scrolls it into view.
- **A burst of wire events** is applied in one update and redraws once: the
  event task files everything already queued when it wakes
  (`bridge::drain_ready`).
- **What the views keep beside the model goes with its subject.** When rows
  leave a log, `AppState` emits `Gone` and the workspace drops their folds.
  Deleting a server drops its responses, the requests it was waiting on, and
  every fold, reveal and measured size kept for it. They are found by the
  server id a server-scoped key embeds between colons (`{what}:{server}:…`).

A selected response is drawn on every frame, so nothing it shows may cost
per frame what it can cost once:

- Copy buttons build their text when pressed.
- What was decoded stays in `Workspace.decoded` until a frame no longer
  draws it. It holds images, text blocks parsed and copied once, and the
  `Rc` a tree's value is cloned into once per answer.
- A tree's line plan is kept in `views::json` until its value or the folds
  change.

## Filters

The list's filter, the History filter and the log drawer's filter lower a
text the same way. See [Persistence](#persistence) for what a call's row is
matched on, and [The log](#the-log) for `find::lower`.

## Trees

- **Every display of structured data is foldable.** There is no
  non-interactive tree renderer: do not add one. Every container starts
  open, and only `TreeFolds::collapsed` folds one.
- **A tree node's key** is its tree `prefix` plus its JSON path, and lives
  in `TreeFolds::collapsed`. A prefix must be unique among the trees that
  can be on screen together, and stable across renders. It must include
  `server_scope` when it is only unique within one server (log row ids, tool
  names).
- **The chevron and the summaries** (`{ … N keys }` and `[ … N items ]`)
  belong to `json.rs`. The generated form reuses both through
  `views::fold_icon`.
- **A tree is a list of its lines.** The value is walked once into a plan of
  lines under the folds in force (`json/lines.rs`). The plan has one small
  entry per line, and what a line says is read from the value when it is
  drawn. It is kept until the value or `TreeFolds::revision` changes, and a
  uniform list builds only the lines in view from it.
- **A tree takes its rows** up to `json::MAX_TREE_ROWS` and scrolls inside
  past that (`Fit::Rows`). As the one thing in a panel it takes the panel's
  height instead (`Fit::Fill`): a response that is one tree, the schema tab,
  a recorded call's arguments.
- **Nothing is held back for its size.** A result is drawn as it arrives,
  and a hundred thousand rows are parsed and planned in one frame.

## Responses

- A tool result is checked against the tool's `outputSchema` on the runtime
  when it arrives (`Response.issues`), and the issues are shown above it.
- The detail pane is split once a selection has a response
  (`views/detail/split.rs`). The header, description and toolbar stay put.
  The input (form, arguments or declaration) and the response scroll each on
  their own, with a draggable separator between them. Before the first call
  the input has the whole pane.
- The separator starts where a scrolling input body ends, half the pane at
  most, so a short form leaves the response the rest. The body's height is
  read back from a canvas in the scroll view, and the panel is resized to
  it. A body that fills (the schema tab, the raw editor) starts halfway.
- A resize the fit did not ask for is the user's, and from then on the split
  is theirs. It is remembered per selection, like folds, so the split that
  suits one tool's form is not forced on another's. A deleted server or a
  cleared call takes its splits with it.
- A plain-text block of a response is a read-only text area
  (`views/content/plain.rs`, on gpui-kit's input engine), so it can be
  selected and copied. The text sits in a rope and only the lines in view
  are laid out, so a block of any length costs a frame the same. The text
  area is kept by the block's element id while the block is drawn and its
  text set again only when `kept::Decoded` stamps it as another text. A text
  that is the whole response fills the response panel; beside other blocks
  it takes its own rows, up to `plain::MAX_ROWS`, and scrolls inside. JSON
  text is still a tree.
- Markdown is gpui-kit's text view, which lays out every block of a document
  on every frame unless it scrolls, when it draws the blocks in view through
  a list. So a document scrolls in the whole panel when it is the response.
  Beside other blocks it scrolls in a box of its own once it is longer than
  `SCROLLED_MARKDOWN_BYTES`, and a shorter one stands at its own height. The
  view parses a long document in the background, so it is blank for a moment
  after the answer.

## Ways out

- Everything on screen has a way out, and a client configuration has a way
  in. Every shared format belongs to `mcp-exchange`, in both directions, so
  the app and the CLI cannot disagree.
- A JSON tree line carries a right-click copy menu keyed by *segments*, not
  by the printed path, because a key may contain `.` or `[`.
- A named block of structured data is drawn with `views::tree_section`,
  which puts the copy button in the same place every time.
- New copy or export payloads belong in `views/copy.rs` as plain functions
  of the model. The menu bar, the palette and a button then cannot produce
  different bytes, and a test can build them without a save panel.

## Secrets

- A bearer token is redacted in everything that leaves the app: `$MCP_TOKEN`
  in a shell command, `Bearer <token>` in a config. No `mcp-exchange` format
  can carry the real value; it leaves only through "Copy Bearer Token",
  which reads it from the keyring and copies it alone.

## Features

- Whether a feature can run is decided in one place, `features::Features`,
  from the connection state, the era of the agreed version and the declared
  capabilities. Views, menus and the palette ask it and never read
  capabilities themselves. A control that cannot run stays visible:
  `views::disabled_control` draws it muted, with the reason as its hover
  caption and in the status bar when pressed. What 2026-07-28 deprecates
  (log level, sampling, roots) carries `features::DEPRECATED` where it is
  used on a modern server.
- The menu bar is rebuilt only when what the selected server allows changes
  (`menus::Available`); an item that cannot run is disabled, not hidden.

## Roots and completions

- The roots offered to a server are a setting (`roots.{server id}`) read on
  connect. The roots dialog starts from them and answering keeps them; saving
  them in the Server view (⌘5) also sends `notifications/roots/list_changed`
  to a legacy session. A modern session has no such notice and gets them when
  it asks during a request.
- A prompt argument or template variable asks `completion/complete` on each
  change when the server declares `completions`; an answer to an older
  keystroke is dropped.
