# Recipes select packages explicitly with -p. Never use --workspace: the GPUI
# app has heavy native dependencies and must not be built by accident.

set shell := ["bash", "-euo", "pipefail", "-c"]

core := "-p mcp-core -p mcp-schema-form -p mcp-store -p mcp-auth -p mcp-diff -p mcp-exchange -p mcp-docs -p mcp-gateway -p mcp-mockserver -p coco-update -p coco-cli -p coco-repo-check"
app  := "-p coco-mcp"

# List every recipe, as `just` alone does.
default:
    @just --list --unsorted

# The app and its headless flows are included, so it is slow. Run it before
# every commit.
# Format, lint, test, document and audit everything.
check: fmt-check clippy test clippy-app test-app doc deny notices-check

# The attribution workflow runs it on a pull request.
# Fail if a commit since main carries attribution to anyone but its writers.
check-attribution range="origin/main..HEAD":
    .github/scripts/check-attribution.sh {{range}}

# Format the whole workspace in place.
fmt:
    cargo fmt --all

# Fail if anything is unformatted.
fmt-check:
    cargo fmt --all -- --check

# Lint the UI-free crates, the CLI and the repository checks, warnings denied.
clippy:
    cargo clippy {{core}} --all-targets -- -D warnings

# Lint the GPUI app, warnings denied.
clippy-app:
    cargo clippy {{app}} --all-targets -- -D warnings

# Run the tests of the UI-free crates, the CLI library and the repository.
test:
    cargo test {{core}}

# It builds the mock server they spawn first, so it is slow.
# Run the binary's unit tests, command-line tests and headless flows.
test-app:
    cargo build -p mcp-mockserver
    cargo test {{app}}

# Private items are read too, in every package.
# Fail on any rustdoc warning, such as a broken or ambiguous link.
doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --document-private-items {{core}} {{app}}

# Build the UI-free crates and the CLI library.
build:
    cargo build {{core}}

# Build the binary.
build-app:
    cargo build {{app}}

# Open the window.
run:
    cargo run {{app}}

# Run the command-line mode, e.g. `just coco snapshot stdio -- some-server --verbose`.
coco *ARGS:
    cargo run {{app}} -- --cli {{ARGS}}

# Run the hermetic mock MCP server, e.g. `just mock --schema v2 --http 127.0.0.1:3555`.
mock *ARGS:
    cargo run -p mcp-mockserver -- {{ARGS}}

# Render the design screens headlessly (macOS) into target/screenshots/, and the README's tour.gif.
screenshots:
    cargo test {{app}} --test screenshots -- --nocapture

# For a change to a screen that is meant. It copies every screen
# docs/screenshots/ holds, and the tour.
# Take the renders of the last `just screenshots` as the references in docs/.
accept-renders:
    for f in docs/screenshots/*.png; do cp "target/screenshots/$(basename "$f")" "$f"; done
    cp target/screenshots/tour.gif docs/tour.gif

# Audit the licences and sources of every dependency, without a build.
deny:
    cargo deny check licenses bans sources

# Audit for vulnerabilities, with the RustSec database from the network.
audit:
    cargo deny check advisories

# It lists every crate the released binary is built from, with its licence and
# notice. It needs cargo-about 0.9.2:
# `cargo install cargo-about --version 0.9.2 --locked --features cli`.
# Write THIRD-PARTY-NOTICES.md from Cargo.lock.
notices:
    .github/scripts/notices.sh

# So a dependency change cannot ship without its notice. It compares digests
# only, with no build and no cargo-about.
# Fail when THIRD-PARTY-NOTICES.md was not generated from the current Cargo.lock and template.
notices-check:
    .github/scripts/notices.sh --check
