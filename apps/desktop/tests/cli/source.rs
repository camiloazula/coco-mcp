//! What every command does with its source: the process, the log, the token.

use std::process::Command;

use crate::harness::{cli, mockserver, run, stderr, stdout_json};

#[test]
fn missing_server_binary_exits_2() {
    let out = cli()
        .args(["snapshot", "stdio:/no/such/binary"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let text = stderr(&out);
    assert!(text.contains("error:"), "{text}");
    assert!(!text.contains('\x1b'), "piped stderr carries no ANSI codes");
}

#[test]
fn events_flag_streams_wire_log_to_stderr() {
    let out = run(
        &[
            "--events",
            "call",
            "stdio",
            "echo",
            "--args",
            r#"{"text": "x"}"#,
        ],
        "v1",
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(err.contains("[wire] → tools/call"), "{err}");
    assert!(err.contains("[state]"), "{err}");
}

/// Spawns the mock over HTTP with a bearer token, then hits it with --bearer-env.
#[test]
fn http_source_with_bearer_env() {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;
    let mut server = Command::new(mockserver())
        .args(["--http", "127.0.0.1:0", "--bearer", "hunter2"])
        .stderr(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    // Read the `listening on <url>` line on a helper thread with a
    // deadline, so a changed message fails the test instead of hanging it.
    let child_err = server.stderr.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(child_err).lines() {
            let Ok(line) = line else { break };
            if let Some(rest) = line
                .trim_start()
                .strip_prefix("mcp-mockserver listening on ")
            {
                let _ = tx.send(rest.trim().to_owned());
                break;
            }
            let _ = tx.send(format!("(ignored) {line}"));
        }
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let mut seen = Vec::new();
    let url = loop {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        match rx.recv_timeout(remaining) {
            Ok(line) if line.starts_with("http://") => break line,
            Ok(other) => seen.push(other),
            Err(_) => {
                let _ = server.kill();
                panic!("mock server never announced its URL; stderr so far: {seen:?}");
            }
        }
    };
    assert!(url.starts_with("http://127.0.0.1:"), "{url}");

    let denied = cli().args(["snapshot", &url]).output().unwrap();
    assert_eq!(denied.status.code(), Some(2));
    assert!(
        stderr(&denied).contains("authorization required"),
        "{}",
        stderr(&denied)
    );

    let ok = cli()
        .args([
            "call",
            &url,
            "echo",
            "--args",
            r#"{"text": "remote"}"#,
            "--bearer-env",
            "COCO_TEST_TOKEN",
        ])
        .env("COCO_TEST_TOKEN", "hunter2")
        .output()
        .unwrap();
    assert!(ok.status.success(), "{}", stderr(&ok));
    assert_eq!(stdout_json(&ok)["content"][0]["text"], "remote");

    let unset = cli()
        .args(["snapshot", &url, "--bearer-env", "COCO_MISSING_VAR"])
        .env_remove("COCO_MISSING_VAR")
        .output()
        .unwrap();
    assert_eq!(unset.status.code(), Some(2));
    assert!(stderr(&unset).contains("COCO_MISSING_VAR"));
    let _ = server.kill();
    let _ = server.wait();
}
