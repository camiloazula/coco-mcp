//! What the binary says when it is not told what to do.

use std::process::Command;

use crate::harness::{cli, coco, stderr, temp_path};

#[test]
fn the_binary_names_an_unknown_mode() {
    // A bare `coco-mcp` opens the window, which a test cannot run headless;
    // the other answers are checked here.
    // An unknown mode is named.
    let out = Command::new(coco()).arg("--gui").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("`--gui`"), "{}", stderr(&out));

    // The binary's own version and help, without a mode.
    let out = Command::new(coco()).arg("--version").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("Coco MCP "));
    let out = Command::new(coco()).arg("--help").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).contains("coco-mcp --cli <COMMAND>"));

    // `--cli --version` is the command line's own, same version.
    let out = cli().arg("--version").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn the_stdio_example_puts_the_tool_before_the_server_command() {
    for args in [vec!["--help"], vec!["call", "--help"]] {
        let out = cli().args(args).output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        let help = String::from_utf8_lossy(&out.stdout);
        assert!(
            help.contains(r#"call stdio add --args '{"a":2,"b":3}' -- mcp-mockserver"#),
            "{help}"
        );
    }
}

#[test]
fn bare_invocation_prints_help_and_exits_0() {
    let out = cli().output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("Usage: coco-mcp --cli [OPTIONS] [COMMAND]"),
        "{text}"
    );
    for command in [
        "snapshot",
        "call",
        "read",
        "prompt",
        "diff",
        "export-config",
        "import-config",
        "history",
    ] {
        assert!(text.contains(command), "help lists {command}: {text}");
    }
    assert!(stderr(&out).is_empty(), "help goes to stdout");

    // A bare run must not touch the database given with --db.
    let db = temp_path("bare.db");
    let out = cli().args(["--db", db.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(!db.exists(), "no database is created just to print help");

    // An unknown command is still an error.
    let bad = cli().args(["nope"]).output().unwrap();
    assert_ne!(bad.status.code(), Some(0));
}
