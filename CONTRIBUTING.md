# Contributing

How to build, test, submit and release a change to Coco MCP. Every rule the
code follows is in [GUIDELINES.md](GUIDELINES.md), and how each part works is
in [docs/design/](docs/design/).

## Building

One Rust builds everything: rustup installs the version
[rust-toolchain.toml](rust-toolchain.toml) names. On Linux, GPUI and the
keyring also link against the system libraries that the `verify` job of
[ci.yml](.github/workflows/ci.yml) installs.

```bash
just              # list every recipe
just check        # the gate: every check below, for every package
just test-app     # app unit tests + headless flows, mock server built first
just clippy-app   # clippy for the GPUI app (slow)
just run          # the window
just coco <args>  # the command-line mode
just screenshots  # headless UI flows + PNGs (macOS)
just accept-renders  # take the last renders as the references in docs/
just notices      # regenerate THIRD-PARTY-NOTICES.md after a dependency change
```

Never build with `--workspace`: the GPUI app has heavy native dependencies, so
the recipes select packages with `-p`.

## The gate

`just check` is the gate, and CI runs the same checks on every pull request.
It runs, for every package:

- `just fmt-check`: rustfmt;
- `just clippy` and `just clippy-app`: clippy, with warnings denied;
- `just test` and `just test-app`: the tests;
- `just doc`: rustdoc, with warnings denied;
- `just deny`: the licences, bans and sources of the dependencies;
- `just notices-check`: `THIRD-PARTY-NOTICES.md` matches the dependencies.

CI also runs the app's checks on macOS, the one platform the headless flows
draw on. It fails when a render differs from its reference in
`docs/screenshots/` ([Screens](docs/design/screens.md)).

## Where a test goes

- Every crate has unit tests; `mcp-core` also has integration tests against
  `mcp-mockserver`, and `mcp-schema-form` against real-world schema fixtures
  in `tests/fixtures/`.
- A test file mirrors the module it tests: the tests of `x.rs` are in
  `x/tests.rs`. A module of 80 lines or less may stay inline.
- Past 800 lines, `x/tests.rs` is the map, and its tests are
  `x/tests/<topic>.rs`.
- A scenario across modules is `tests/<topic>.rs`.
- The command line's end-to-end tests are in `apps/desktop/tests/`, since they
  run the one binary ([the layers](docs/design/architecture.md#the-layers)).
- A fix comes with a test that fails without it.

## Submitting a change

- `main` takes pull requests only. Each gets one label, `enhancement`, `bug`,
  `documentation` or `skip-changelog`, and a title that reads as a line of the
  release notes ([Releasing](#releasing)).
- Commits, titles and descriptions say what changed and carry no attribution
  to a tool. There is no co-author trailer except for a person's GitHub
  account, and no "Generated with" line. The author is the person who made
  the change. The `attribution` workflow fails a pull request that breaks
  this; `just check-attribution` runs it locally.
- A dependency change states the crate's licence in its commit message, and
  runs `just notices`
  ([Dependencies](docs/design/architecture.md#dependencies-and-licences)).

## Releasing

A release is a tag `vX.Y.Z` on `main` and the GitHub release that carries
it. Tags never move: a wrong release gets the next patch version.

1. Merge a PR that sets `version` in the workspace `Cargo.toml`. The About
   window shows the version, so the PR also carries its renders: run
   `just screenshots` and `just accept-renders` after the bump.
2. Check that every PR merged since the last tag carries one label:
   `enhancement`, `bug` or `documentation`. The generated notes list the
   merged PRs by title under a section per label, in the order
   `.github/release.yml` gives; an unlabelled PR lands under "Other", and
   `skip-changelog` leaves one out. There is no changelog file: the
   Releases page is the changelog, one line per PR, so a PR title says
   what changed for a user.
3. From an up-to-date `main`, push the tag, and only the tag:

   ```bash
   git tag -a vX.Y.Z -m "Coco MCP X.Y.Z"
   ```

   ```bash
   git push origin vX.Y.Z
   ```

   Never `git push --tags`, and never `gh release create` for a version. A
   release is immutable once published: nothing can be added to it after,
   and a tag name an immutable release has used cannot be released again.
   The workflow makes the release.
4. The tag starts `.github/workflows/release.yml`, which refuses a tag that
   does not match `Cargo.toml`. It builds the binary for macOS (arm64 and
   x86_64), Linux (x86_64) and Windows (x86_64). Then it creates the release
   as a draft with the generated notes, attaches the archives and a
   `SHA256SUMS` file, and publishes it. Each archive holds the binary,
   `README.md`, the two licence files and `THIRD-PARTY-NOTICES.md`, and the
   workflow refuses a tag whose notices are behind its lockfile. The notes
   can still be edited on the site afterwards; the files and the tag cannot.
5. The Homebrew formula and the npm packages follow on their own. Once the
   release is published, the workflow sends a `release` dispatch with the
   version to two repositories:

   - `camiloazula/homebrew-coco`, whose `bump` workflow points the formula
     at the new archives and merges that through a pull request.
   - `camiloazula/coco-mcp-npm`, whose `publish` workflow publishes the five
     packages through npm trusted publishing.

   Nothing is published from a machine. The dispatch uses the secret
   `RELEASE_DISPATCH_TOKEN`: a fine-grained token with Contents read and
   write on those two repositories. Without it, or if a dispatch is refused, both workflows still take the release
   on their hourly run. Either can also be run by hand from its Actions tab
   with a version.

To rehearse the matrix without a tag, run the workflow by hand from the
Actions tab: it builds every target and keeps the archives as workflow
artifacts, publishing nothing.
