# AGENTS.md

This file orients a coding agent in this repository. It states no rule: the
rules are all in [GUIDELINES.md](GUIDELINES.md).

## The workspace

Coco MCP debugs MCP servers from the command line or a desktop window. Its
Cargo workspace has three folders:

- `crates/`: the core, with no UI in it.

  - `mcp-core`: the rmcp client (`ServerSpec`, `Session`, `Snapshot`,
    events).
  - `mcp-store`: the SQLite store.
  - `mcp-auth`: the keyring and OAuth.
  - `mcp-schema-form`: JSON Schema to a form model.
  - `mcp-diff`: the classified diff of two snapshots.
  - `mcp-exchange`: every shared format.
  - `mcp-docs`: Export Docs.
  - `mcp-gateway`: the local gateway between an agent and Coco's servers.
  - `coco-update`: the update notice.
  - `mcp-mockserver`: the hermetic test server.

- `apps/`: `cli` is the `coco-cli` library behind `coco-mcp --cli`, and
  `desktop` is the one binary (package `coco-mcp`) with the GPUI views.
- `tools/`: `repo-check`, the tests that hold the repository to
  `GUIDELINES.md`. Never shipped.

[docs/design/architecture.md](docs/design/architecture.md) says what each
crate owns.

## Before you change code

- Read [GUIDELINES.md](GUIDELINES.md): every rule, with a link to its
  detail where it has more.
- Read [docs/glossary.md](docs/glossary.md): what each word means.
- Before writing GPUI code, read the gpui-kit example or test in the pinned
  crate source (`~/.cargo/registry/src/*/gpui-kit-0.6.1`,
  `gpui-component-0.6.1`); trust the pinned source over memory.

## Commands

Plain `just` lists every recipe. Never build with `--workspace`.

- `just check` is the gate: format, clippy and tests for every package, the
  dependency audit and the notices check.
- `just test` runs the tests of the UI-free crates; `just test-app` those
  of the app, with the mock server built first.
- `just clippy` and `just clippy-app` run clippy; `just fmt` applies
  rustfmt.
- `just run` opens the window; `just coco <args>` runs the command line.
- `just notices` rewrites the third-party notices after a dependency or
  manifest change.

## Where things live

- [README.md](README.md): what Coco is, and how to install and use it.
- [CONTRIBUTING.md](CONTRIBUTING.md): building, the gates, where a test
  goes, submitting a change, releasing.
- [docs/design/](docs/design/): one page per area.
- [SECURITY.md](SECURITY.md): how to report a vulnerability.
