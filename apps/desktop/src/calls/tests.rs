//! Which answer a request's place on screen shows, and what is kept of it.

use super::*;

fn key() -> ResponseKey {
    ("server".into(), Mode::Tools, "sleep".into())
}

fn answer(text: &str) -> Response {
    let raw = serde_json::json!({ "content": [{ "type": "text", "text": text }] });
    outcome(
        "tools/call",
        Some(Ok((raw, Duration::from_millis(1), false))),
        None,
    )
}

fn text(responses: &Responses) -> Option<&str> {
    responses.get(&key())?.raw["content"][0]["text"].as_str()
}

#[test]
fn a_second_request_waits_for_the_first() {
    let mut responses = Responses::default();
    let (first, _) = responses.begin(key(), "tools/call").unwrap();
    assert!(responses.is_pending(&key()));
    assert!(responses.begin(key(), "tools/call").is_none());
    assert!(responses.is_pending(&key()), "still waiting for the first");
    assert_eq!(
        responses
            .get(&key())
            .map(|response| response.status.clone()),
        Some(ResponseStatus::Pending)
    );

    // Another selection is a different request and may run alongside.
    let other: ResponseKey = ("server".into(), Mode::History, "call-1".into());
    assert!(responses.begin(other.clone(), "tools/call").is_some());

    assert!(responses.finish(&key(), first, answer("first")));
    assert!(!responses.is_pending(&key()));
    assert!(responses.is_pending(&other));
    let (second, _) = responses.begin(key(), "tools/call").unwrap();
    assert_ne!(first, second);
}

#[test]
fn a_late_answer_does_not_overwrite_a_newer_one() {
    let mut responses = Responses::default();
    let (first, _) = responses.begin(key(), "tools/call").unwrap();
    assert!(responses.finish(&key(), first, answer("first")));
    assert_eq!(text(&responses), Some("first"));

    let (second, _) = responses.begin(key(), "tools/call").unwrap();
    assert!(!responses.is_current(&key(), first));
    assert!(
        !responses.finish(&key(), first, answer("stale")),
        "an answer to an older request is dropped"
    );
    assert!(responses.is_pending(&key()));
    assert_eq!(
        responses
            .get(&key())
            .map(|response| response.status.clone()),
        Some(ResponseStatus::Pending)
    );

    assert!(responses.finish(&key(), second, answer("second")));
    assert_eq!(text(&responses), Some("second"));
    assert!(
        !responses.finish(&key(), second, answer("again")),
        "a request is answered once"
    );
    assert_eq!(text(&responses), Some("second"));
}

#[test]
fn a_deleted_server_takes_only_its_own_responses() {
    let mut responses = Responses::default();
    let other: ResponseKey = ("kept".into(), Mode::Tools, "sleep".into());
    let (answered, _) = responses.begin(key(), "tools/call").unwrap();
    assert!(responses.finish(&key(), answered, answer("first")));
    let (waiting, stopped) = responses.begin(key(), "tools/call").unwrap();
    let history: ResponseKey = ("server".into(), Mode::History, "call-1".into());
    responses.begin(history.clone(), "tools/call").unwrap();
    let (kept, running) = responses.begin(other.clone(), "tools/call").unwrap();

    responses.forget_server("server");
    assert!(stopped.is_cancelled(), "a forgotten request is stopped");
    assert!(!running.is_cancelled());
    assert!(responses.get(&key()).is_none());
    assert!(!responses.is_pending(&key()) && !responses.is_pending(&history));
    assert!(
        !responses.finish(&key(), waiting, answer("late")),
        "an answer to a forgotten request is refused"
    );
    assert!(responses.get(&key()).is_none(), "and not written");
    assert!(responses.is_pending(&other), "another server keeps its own");
    assert!(responses.finish(&other, kept, answer("kept")));
    assert!(responses.get(&other).is_some());
}

#[test]
fn a_cancelled_request_is_stopped_through_its_control() {
    let mut responses = Responses::default();
    assert!(!responses.cancel(&key()), "nothing to stop");
    let (stamp, control) = responses.begin(key(), "tools/call").unwrap();
    assert!(responses.cancel(&key()));
    assert!(control.is_cancelled());
    let stopped = outcome("tools/call", Some(Err(mcp_core::Error::Cancelled)), None);
    assert_eq!(stopped.status, ResponseStatus::Cancelled);
    assert!(responses.finish(&key(), stamp, stopped));
    assert!(!responses.is_pending(&key()));
    assert!(
        !responses.cancel(&key()),
        "an answered request is not stopped again"
    );
}

#[test]
fn progress_is_filed_under_the_request_it_names() {
    let mut responses = Responses::default();
    let (_, control) = responses.begin(key(), "tools/call").unwrap();
    let update = |token: Value| Progress {
        token,
        progress: 2.0,
        total: Some(5.0),
        message: Some("copying".into()),
    };
    // The token is known once the session sent the request.
    assert!(!responses.progress(update(serde_json::json!(7))));
    assert!(control.progress_token().is_none());
    assert!(responses.waiting(&key()).unwrap().progress.is_none());
    let label = update(serde_json::json!(7)).label();
    assert_eq!(label, "2 (40%): copying");
}

#[test]
fn a_result_is_checked_against_the_declared_output_schema() {
    let schema = serde_json::json!({
        "type": "object",
        "properties": {"value": {"type": "number"}},
        "required": ["value"],
    });
    let run = |raw: Value| {
        futures::executor::block_on(settled(
            "tools/call",
            false,
            Some(schema.clone()),
            None,
            async move { Ok((raw, Duration::ZERO, false)) },
        ))
        .0
    };
    assert!(
        run(serde_json::json!({"content": [], "structuredContent": {"value": 3}}))
            .issues
            .is_empty()
    );
    let wrong = run(serde_json::json!({"content": [], "structuredContent": {"value": "3"}}));
    assert_eq!(wrong.issues.len(), 1, "{:?}", wrong.issues);
    assert!(wrong.issues[0].starts_with("$.value"), "{:?}", wrong.issues);
    let missing = run(serde_json::json!({"content": [{"type": "text", "text": "3"}]}));
    assert_eq!(
        missing.issues,
        ["no structuredContent, though the tool declares an outputSchema"]
    );
    // A tool error is not held to the schema.
    let error = futures::executor::block_on(settled(
        "tools/call",
        false,
        Some(schema.clone()),
        None,
        async move { Ok((serde_json::json!({"content": []}), Duration::ZERO, true)) },
    ))
    .0;
    assert!(error.issues.is_empty());
}

#[test]
fn a_recorded_result_is_copied_where_it_is_answered() {
    let raw = serde_json::json!({"content": [{"type": "text", "text": "clear"}]});
    let run = |record: bool, answer: Answer| {
        futures::executor::block_on(settled(
            "tools/call",
            record,
            None,
            None,
            async move { answer },
        ))
    };
    let (response, result) = run(true, Ok((raw.clone(), Duration::from_millis(2), false)));
    assert_eq!(response.raw, raw);
    assert_eq!(result, Some(raw.clone()), "the history row's own copy");
    let (_, unrecorded) = run(false, Ok((raw, Duration::ZERO, false)));
    assert_eq!(unrecorded, None, "nothing is copied without a database");
    let (_, empty) = run(true, Ok((serde_json::json!({}), Duration::ZERO, false)));
    assert_eq!(empty, None, "nothing to record");
    let (failed, data) = run(
        true,
        Err(mcp_core::Error::Server {
            code: -32602,
            message: "bad arguments".into(),
            data: Some(serde_json::json!({"field": "city"})),
        }),
    );
    assert!(matches!(failed.status, ResponseStatus::Failed(_)));
    assert_eq!(data, Some(failed.raw), "a failure's error data is recorded");
}
