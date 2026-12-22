# Guidelines

Coco MCP debugs MCP (Model Context Protocol) servers in depth, from the
command line or a desktop window drawn by GPUI. It is one binary with two
modes, written in Rust, over a core that has no UI in it.

This page holds every rule. A rule with more to it than its line links to
the page that explains it, and these rules win on any conflict with other
guidance. The crates are described in
[docs/design/architecture.md](docs/design/architecture.md); how to build,
test, submit and release a change is in [CONTRIBUTING.md](CONTRIBUTING.md).

## Rules

### Structure

- **Rust only.** No JavaScript, TypeScript, web view, Node or Electron. The
  one exception is the script inside the page Export Docs writes
  (`crates/mcp-docs/src/page.js`): a string in the output that Coco never
  runs. Checks and tools are Rust tests, never scripts in another language;
  the two shell scripts under `.github/scripts/` are the exception.
  [Architecture](docs/design/architecture.md#rust-only)
- **No web engine.** The UI is GPUI. `wry`, `tao`, `webview2-com` and any
  gpui-kit WebView feature are banned in `deny.toml`.
- **The core is UI-free.** Nothing under `crates/`, nor `apps/cli`, depends
  on `gpui` or `gpui-kit`, and `apps/cli` does not depend on
  `mcp-mockserver`; a test enforces it (`tools/repo-check/tests/layering.rs`).
  Everything the app does is reachable from a test without a window.
  [Architecture](docs/design/architecture.md#the-layers)
- **One binary, plainly built.** `cargo build --release -p coco-mcp` is the
  whole build; the command line is `coco-mcp --cli`.
  [Architecture](docs/design/architecture.md#one-binary)
- **Reuse a crate before writing anything.** Hand-write only what has no
  adequate crate, and say why in a comment at the top of that module.
- **No code from the Zed repository.** Only the published `gpui-pre` crate
  and gpui-kit.
- **Every shared format belongs to `mcp-exchange`**, in both directions, so
  the app and the command line cannot disagree; a copy or export payload is
  a plain function of the model in `views/copy.rs`.
  [App](docs/design/app.md#ways-out)
- **Whether a feature can run is decided in `features::Features`.** Views,
  menus and the palette ask it and never read capabilities themselves.
  [App](docs/design/app.md#features)
- **Every display of structured data is foldable**, drawn by `views::json`;
  there is no non-interactive tree renderer. [App](docs/design/app.md#trees)
- **Overlays are hand-written**, never gpui-component's `ContextMenu`.
  [GPUI](docs/design/gpui.md#overlays)
- **Design values live in code** (`apps/desktop/src/theme.rs` and the view
  constants). Do not invent visual values.
  [Screens](docs/design/screens.md)

### Behaviour

- **A `Session` call never runs on the GPUI thread**: it goes through
  `bridge::Bridge::run`. [GPUI](docs/design/gpui.md#the-bridge)
- **A database or keyring write never runs on the GPUI thread**, and what
  is shown changes only once the write agreed.
  [App](docs/design/app.md#persistence)
- **Nothing claims to be saved without a database.**
  [App](docs/design/app.md#persistence)
- **A long session costs a frame no more than a short one**: nothing a
  frame draws is computed per frame when it can be computed once.
  [App](docs/design/app.md#cost-per-frame)
- **Lists, reads and completions go out through
  `send_cancellable_request`**, never through rmcp's caching helpers.
  [rmcp](docs/design/rmcp.md#requests)
- **What a server sends is bounded before it is kept.**
  [rmcp](docs/design/rmcp.md#bounds)
- **Connecting again never clears a server's log.**
  [App](docs/design/app.md#the-log)
- **Every time, date and duration on screen is read through
  `apps/desktop/src/clock.rs`**, so a render is the same on every machine.
  [Screens](docs/design/screens.md#the-clock)
- **Everything a text filter compares is lowered by `find::lower`**, one
  character at a time, never by `str::to_lowercase`.
  [App](docs/design/app.md#filters)
- **The update notice only tells**: nothing downloads or replaces the
  binary. [Update notice](docs/design/update-notice.md)

### Safety

- **No `unsafe`**: it is forbidden workspace-wide.
- **No `unwrap()` or `expect()` outside tests**; clippy denies them.
- **A bearer token is redacted in everything that leaves the app.** No
  `mcp-exchange` format can carry the real value.
  [App](docs/design/app.md#secrets)
- **Secrets go through `KeyringStore`**, never `keyring::Entry`, and never
  to SQLite or a log. [rmcp](docs/design/rmcp.md#the-keyring)
- **Dependencies are permissive, from crates.io, with no git dependency**,
  and `cargo deny` fails on any other. A dependency change runs
  `just notices` in the same pull request.
  [Architecture](docs/design/architecture.md#dependencies-and-licences)
- **Every glyph drawn exists in the bundled fonts.**
  [Screens](docs/design/screens.md#fonts)

### Tests

- **Every package is in a `just` recipe**, and `just check` runs every
  gate; a test enforces it (`tools/repo-check/tests/gates.rs`). Never build
  with `--workspace`.
- **A test file mirrors the module it tests**: `x.rs` and `x/tests.rs`,
  and past 800 lines `x/tests.rs` is the map and its tests are
  `x/tests/<topic>.rs`; a scenario across modules is `tests/<topic>.rs`.
  A file's own inline test module is 80 lines at most *(ratchet:
  `long-file`; limit: `inline-tests`)*. [Contributing](CONTRIBUTING.md#where-a-test-goes)
- **A test file is named by what it checks**, never by a ticket, an issue
  or a review.
- **A long scenario is a fixture with a method for each part**, not one
  function past the line limit.
- **A change to what the window draws updates its reference renders**
  (`just screenshots`, then `just accept-renders`), and the diff is read
  in review. [Screens](docs/design/screens.md)
- **Every unhappy path has a mock-server fault or tool that reaches it.**
  [Mock server](docs/design/mock-server.md)

### Names

- **One word, one meaning.** A new word that names something already named
  uses that name. [Glossary](docs/glossary.md)
- **A type name and a file name are unique in their package**
  *(ratchet: `duplicate-type-name`, `duplicate-file-name`)*.
- **No history in a name or a comment**: no ticket, review or issue number;
  a comment says what the code guards against *(limit: `ticket-number`,
  `history-word`)*.
- **A name says what the thing is or does**, with no vague verb or suffix
  *(ratchet: `vague-name`)*; a name outside its lists is review's.
- **A name is written in full words** *(clippy: `min_ident_chars`,
  `many_single_char_names`, `disallowed_names`; ratchet: `short-name`)*;
  that a full word is the right one is review's.
- **A `bool` parameter is a named type**: at most one per function, and a
  call passes at most one bare `true` or `false` *(clippy:
  `fn_params_excessive_bools`; ratchet: `bool-literals`)*.

## Code standard

- **What clippy cannot check is a limit**: the `code_standard` test
  (`tools/repo-check/tests/code_standard/`) counts each rule marked
  *(limit)* or *(ratchet)* per file, type or package. A limit fails on any
  count but the rows `ratchet::KEPT` names, each with its reason. A ratchet
  fails when its count differs from `baseline.tsv`, and its rows only go
  down.
- **Decompose by responsibility.** The smell is a giant function, a giant
  file, or one type that owns everything.
- **A function is at most 120 lines** (`clippy::too_many_lines`), with no
  exception *(limit: `expect-too_many_lines`)*. The limit only goes down.
- **A function takes at most 6 parameters**
  (`clippy::too_many_arguments`), with no exception
  *(ratchet: `expect-too_many_arguments`)*: values that travel together
  become a named struct.
- **A function's branching stays under clippy's score of 25**
  (`clippy::cognitive_complexity`).
- **A struct has at most 3 `bool` fields**
  (`clippy::struct_excessive_bools`) and at most 20 named fields
  *(ratchet: `wide-struct`)*: flags that vary together are an enum or a
  smaller struct.
- **No one-letter names but `i`, `j`, `n`, `x` and `y`**, and no short form
  of the list `disallowed-names` in `clippy.toml`. The code keeps its own
  short words: `cx`, `id`, `io`, `fs`, `ui`, `os`, `tx`, `rx`, `rev`,
  `buf`, `env`, `dir`, `args`, `src`, `len`, `fmt`, `url`, `uri`.
- **Imports are named, not globbed** (`clippy::wildcard_imports`)
  *(limit: `glob-import`)*; `use super::*` in a test module is fine, and so
  is a crate's `prelude`.
- **A lint exception is `#[expect(<lint>, reason = "...")]`, never
  `#[allow]`** (`clippy::allow_attributes`,
  `clippy::allow_attributes_without_reason`): an expectation fails once the
  code no longer needs it *(limit: `inner-allow`)*.
- **A file is at most 800 lines, tests included** *(ratchet: `long-file`)*.
- **A view is at most 300 lines, tests aside**: a file under
  `apps/desktop/src/views/` that outgrows it moves a part into a child
  module *(ratchet: `long-view`)*.
- **A crate's root file is a map**: `src/lib.rs` and `src/main.rs` declare
  no `struct`, `enum`, `union` or `impl`; they hold `mod`, `use`, constants
  and the entry functions *(limit: `root-type`)*.
- **A module has at most 20 child modules** *(ratchet: `wide-module`)*.
- **A type's inherent `impl` lives in the file that declares it, or in the
  file that declares one of its parts**: a part is a struct or enum the
  type holds by value in a named field, to any depth
  *(ratchet: `foreign-impl`)*.
- **`dbg!`, `todo!` and `unimplemented!` are `deny`**, and so is
  `mem::forget`.

### Errors

- **An error is never text**: no `Result<_, String>` or `Result<_, &str>`
  in production code. Callers match an error's variants, not its prose
  *(ratchet: `string-error`)*.
- **An error is not made text on its way up**: a `map_err` that only turns
  an error into words is counted; the error keeps its type until the code
  that shows it *(ratchet: `stringified-error`)*.
- **`anyhow` is for a program's edge**: only `apps/` and `mcp-mockserver`
  depend on it outside tests; a test enforces it
  (`tools/repo-check/tests/layering.rs`).

## Comments

- **A doc comment starts with one summary line**: what the item is or does,
  in 15 words at most, ending with a full stop. Details follow after a
  blank comment line *(ratchet: `long-summary`, `run-on-summary`)*.
- **A function's summary opens with a verb in the third person**:
  "Returns", "Reads", "Draws", never "Return", "Read" or "The …". A
  function that returns a `bool` may open with "Whether"
  *(ratchet: `summary-verb`)*.
- **One idea per sentence, 30 words at most**
  *(ratchet: `long-sentence`)*.
- **Three or more parallel cases are a list**, one case per line.
- **Say what and why, not history.** No "used to", no ticket, no review.
- **Keep every fact and every example.** Shortening a comment never drops a
  case it named, nor a link.
- **Plain words.** Prefer the common word. A project term is defined once,
  in the [glossary](docs/glossary.md).
- **A sentence names its subject.** It does not open with "That is" or
  "It is when" *(ratchet: `compressed-sentence`)*.
- **Pages follow the same rules**: 30 words to a sentence and 60 to a table
  cell, on every page of the repository
  *(ratchet: `long-page-sentence`; limit: `long-cell`)*.

## Where to look

- Design pages: [docs/design/](docs/design/).
- Design pages describe what is built. The repository holds no backlog,
  roadmap or list of future work.
- What belongs here: only what the code and `cargo`/`clippy` cannot tell
  you.
- A convention a coding agent gets wrong: add the fix here, as one line,
  with its detail on a design page.
