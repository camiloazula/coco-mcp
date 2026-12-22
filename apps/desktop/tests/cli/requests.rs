//! The `call`, `read` and `prompt` commands, and what they refuse.

use crate::harness::{run, stderr, stdout_json};

#[test]
fn a_modern_round_trip_is_refused_the_way_a_server_request_is() {
    let out = run(
        &[
            "call",
            "--protocol",
            "modern",
            "stdio",
            "elicit",
            "--args",
            r#"{"question": "anyone?"}"#,
        ],
        "v1",
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout_json(&out)["content"][0]["text"], "declined");
}

#[test]
fn call_prints_result_with_elapsed() {
    let out = run(
        &["call", "stdio", "add", "--args", r#"{"a": 2, "b": 3}"#],
        "v1",
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let result = stdout_json(&out);
    assert_eq!(result["structuredContent"]["value"], 5.0);
    assert!(result["_elapsedMs"].is_u64());
}

#[test]
fn tool_error_exits_2_but_prints_result() {
    let out = run(
        &["call", "stdio", "fail", "--args", r#"{"message": "nope"}"#],
        "v1",
    );
    assert_eq!(out.status.code(), Some(2));
    let result = stdout_json(&out);
    assert_eq!(result["isError"], true);
    assert_eq!(result["content"][0]["text"], "nope");
    assert!(stderr(&out).contains("isError"));
}

#[test]
fn unknown_tool_and_bad_args_exit_2() {
    let out = run(&["call", "stdio", "nope"], "v1");
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("nope"), "{}", stderr(&out));

    let out = run(&["call", "stdio", "echo", "--args", "[1]"], "v1");
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("JSON object"));
}

#[test]
fn read_and_prompt() {
    let out = run(&["read", "stdio", "mock://json/config"], "v1");
    assert!(out.status.success(), "{}", stderr(&out));
    let result = stdout_json(&out);
    assert_eq!(result["contents"][0]["mimeType"], "application/json");

    let out = run(
        &["prompt", "stdio", "greet", "--args", r#"{"name": "Ada"}"#],
        "v1",
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let result = stdout_json(&out);
    assert!(
        result["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("Ada")
    );
}

/// Checks that the CLI refuses a server's requests at once.
///
/// With `--events` something listens to the session, so a policy that asks
/// would wait for an answer nobody can give. The request timeout is shorter
/// than the policy's, so a wait would fail the call.
#[test]
fn server_requests_are_refused_without_a_dialog() {
    let call = |tool: &str, args: &str| {
        let out = run(
            &[
                "--events",
                "--timeout",
                "10",
                "call",
                "stdio",
                tool,
                "--args",
                args,
            ],
            "v1",
        );
        assert!(out.status.success(), "{tool}: {}", stderr(&out));
        stdout_json(&out)["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let sample = call("sample", r#"{"prompt": "p"}"#);
    assert!(sample.contains("sampling error"), "{sample}");
    assert_eq!(call("elicit", r#"{"question": "?"}"#), "declined");
    assert_eq!(call("roots", "{}"), r#"{"roots":[]}"#);
}
