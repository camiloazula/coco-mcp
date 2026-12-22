//! The real binary run against the mock server, and what it printed.

use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;

pub(crate) fn coco() -> &'static str {
    env!("CARGO_BIN_EXE_coco-mcp")
}

/// Returns `coco-mcp --cli`, ready for the command's own words.
pub(crate) fn cli() -> Command {
    let mut command = Command::new(coco());
    command.arg("--cli");
    command
}

/// Returns the standalone mock server binary.
///
/// It is a dev-dependency of these tests only; the CLI itself carries no
/// knowledge of it. Cargo does not export `CARGO_BIN_EXE_mcp-mockserver` across
/// the package boundary, so it is located next to `coco-mcp` in the same target
/// directory. Both `just test-app` and CI build the mock server first.
pub(crate) fn mockserver() -> PathBuf {
    // Same directory and, on every platform, the same file extension as
    // `coco-mcp` itself.
    let coco = PathBuf::from(coco());
    let mut path = coco.with_file_name("mcp-mockserver");
    if let Some(extension) = coco.extension() {
        path.set_extension(extension);
    }
    assert!(
        path.is_file(),
        "{} not built; run `cargo build -p mcp-mockserver` or `just test`",
        path.display()
    );
    path
}

/// Returns `coco-mcp --cli <args...> -- <mcp-mockserver> --schema <v>`
pub(crate) fn run(args: &[&str], schema: &str) -> Output {
    run_with(args, schema, &[])
}

/// Runs as [`run`] does, with more mock server flags after the schema.
///
/// The flags are its faults, for example.
pub(crate) fn run_with(args: &[&str], schema: &str, mock_flags: &[&str]) -> Output {
    cli()
        .args(args)
        .args(["--"])
        .arg(mockserver())
        .args(["--schema", schema])
        .args(mock_flags)
        .output()
        .expect("run coco")
}

pub(crate) fn stdout_json(output: &Output) -> Value {
    let text = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("stdout is not JSON ({error}): {text}"))
}

pub(crate) fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

pub(crate) fn temp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("coco-test-{}-{name}", std::process::id()))
}
