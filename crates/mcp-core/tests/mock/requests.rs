//! Calls, reads, prompts and completions, and how each one ends.

use std::collections::BTreeMap;
use std::time::Duration;

use mcp_core::{EventKind, SessionOptions};
use mcp_mockserver::Schema;
use mcp_schema_form::FormModel;
use serde_json::{Value, json};

use crate::harness::{collect_until, connect};

#[tokio::test]
async fn call_every_tool_with_generated_defaults() {
    let session = connect(Schema::V1, SessionOptions::default()).await;
    let snap = session.snapshot().await.unwrap();
    for tool in &snap.tools {
        let model = FormModel::from_schema(&tool.input_schema);
        let args = model.default_json();
        let errors = mcp_schema_form::validate(&tool.input_schema, &args);
        assert!(
            errors.is_empty(),
            "{}: generated args {args} do not validate: {errors:?}",
            tool.name
        );
        let outcome = session
            .call_tool(&tool.name, args.clone())
            .await
            .unwrap_or_else(|error| panic!("{}({args}): {error}", tool.name));
        // `exit` refuses to end a server sharing the test's process.
        assert_eq!(
            outcome.is_error,
            tool.name == "fail" || tool.name == "exit",
            "{}: {:?}",
            tool.name,
            outcome.raw
        );
        assert!(
            !outcome.content.is_empty() || outcome.raw.get("structuredContent").is_some(),
            "{}",
            tool.name
        );
        if tool.name == "add" {
            assert_eq!(outcome.raw["structuredContent"], json!({"value": 0.0}));
        }
    }
}

#[tokio::test]
async fn call_results_and_errors() {
    let session = connect(Schema::V1, SessionOptions::default()).await;
    let echo = session
        .call_tool("echo", json!({"text": "hi"}))
        .await
        .unwrap();
    assert_eq!(echo.content[0]["text"], "hi");
    assert!(!echo.is_error);

    let add = session
        .call_tool("add", json!({"a": 1.5, "b": 2}))
        .await
        .unwrap();
    assert_eq!(add.raw["structuredContent"], json!({"value": 3.5}));

    let fail = session
        .call_tool("fail", json!({"message": "boom"}))
        .await
        .unwrap();
    assert!(fail.is_error);
    assert_eq!(fail.content[0]["text"], "boom");

    let missing = session.call_tool("nope", json!({})).await.unwrap_err();
    assert!(
        matches!(missing, mcp_core::Error::Server { .. }),
        "{missing}"
    );

    let bad_args = session.call_tool("echo", json!([1])).await.unwrap_err();
    assert!(matches!(bad_args, mcp_core::Error::InvalidArguments(_)));

    // rmcp's router reports argument deserialization failures as `isError` results.
    let invalid = session.call_tool("add", json!({"a": "x"})).await.unwrap();
    assert!(invalid.is_error);
    assert!(
        invalid.content[0]["text"]
            .as_str()
            .unwrap()
            .contains("deserialize")
    );
}

#[tokio::test]
async fn resources_and_prompts() {
    let session = connect(Schema::V1, SessionOptions::default()).await;
    let text = session.read_resource("mock://text/hello").await.unwrap();
    assert_eq!(text.contents[0]["mimeType"], "text/plain");
    assert!(
        text.contents[0]["text"]
            .as_str()
            .unwrap()
            .starts_with("Hello")
    );

    let png = session.read_resource("mock://png/pixel").await.unwrap();
    assert_eq!(png.contents[0]["mimeType"], "image/png");
    assert!(png.contents[0]["blob"].is_string());

    let item = session.read_resource("mock://item/42").await.unwrap();
    assert_eq!(item.contents[0]["text"], "item 42");

    let err = session.read_resource("mock://missing").await.unwrap_err();
    assert!(
        matches!(err, mcp_core::Error::Server { code: -32002, .. }),
        "{err}"
    );

    let mut args = serde_json::Map::new();
    args.insert("name".into(), Value::String("Ada".into()));
    let prompt = session.get_prompt("greet", args).await.unwrap();
    assert_eq!(prompt.raw["messages"].as_array().map(Vec::len), Some(1));
    assert!(
        prompt.raw["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("Ada")
    );
}

#[tokio::test]
async fn request_timeout_is_enforced() {
    let options = SessionOptions {
        request_timeout: Some(Duration::from_millis(100)),
        ..SessionOptions::default()
    };
    let session = connect(Schema::V1, options).await;
    let err = session
        .call_tool("sleep", json!({"millis": 2000}))
        .await
        .unwrap_err();
    assert!(matches!(err, mcp_core::Error::Timeout(_)), "{err}");
}

fn sent_cancellation(events: &[EventKind]) -> Option<Value> {
    events.iter().find_map(|kind| match kind {
        EventKind::Notification {
            direction: mcp_core::Direction::Outbound,
            method,
            params,
        } if method == "notifications/cancelled" => params.clone(),
        _ => None,
    })
}

#[tokio::test]
async fn a_cancelled_call_stops_and_tells_the_server() {
    let session = connect(Schema::V1, SessionOptions::default()).await;
    let mut rx = session.events();
    let control = mcp_core::RequestControl::new();
    let call = {
        let session = session.clone();
        let control = control.clone();
        tokio::spawn(async move {
            session
                .call_tool_with("sleep", json!({"millis": 5000}), &control)
                .await
        })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(control.progress_token().is_some(), "sent with a token");
    let started = std::time::Instant::now();
    control.cancel();
    let result = tokio::time::timeout(Duration::from_secs(2), call)
        .await
        .expect("cancel ends the call at once")
        .unwrap();
    assert!(
        matches!(result, Err(mcp_core::Error::Cancelled)),
        "{result:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(1));
    let events = collect_until(&mut rx, Duration::from_secs(2), |kind| {
        sent_cancellation(std::slice::from_ref(kind)).is_some()
    })
    .await;
    let params = sent_cancellation(&events).expect("notifications/cancelled sent");
    assert!(params.get("requestId").is_some(), "{params}");

    // The session is still usable afterwards.
    let echo = session
        .call_tool("echo", json!({"text": "after"}))
        .await
        .unwrap();
    assert_eq!(echo.content[0]["text"], "after");
}

#[tokio::test]
async fn a_call_past_the_timeout_tells_the_server() {
    let options = SessionOptions {
        request_timeout: Some(Duration::from_millis(200)),
        ..SessionOptions::default()
    };
    let session = connect(Schema::V1, options).await;
    let mut rx = session.events();
    let result = session.call_tool("sleep", json!({"millis": 3000})).await;
    assert!(
        matches!(result, Err(mcp_core::Error::Timeout(_))),
        "{result:?}"
    );
    let events = collect_until(&mut rx, Duration::from_secs(2), |kind| {
        sent_cancellation(std::slice::from_ref(kind)).is_some()
    })
    .await;
    let params = sent_cancellation(&events).expect("notifications/cancelled sent");
    assert_eq!(params["reason"], "request timed out");
}

#[tokio::test]
async fn progress_names_the_call_it_belongs_to() {
    let session = connect(Schema::V1, SessionOptions::default()).await;
    let mut rx = session.events();
    let control = mcp_core::RequestControl::new();
    let out = session
        .call_tool_with("progress", json!({"steps": 3, "delay_ms": 10}), &control)
        .await
        .unwrap();
    assert_eq!(out.content[0]["text"], "done 3 steps");
    let token = control.progress_token().unwrap();
    let events = collect_until(
        &mut rx,
        Duration::from_secs(2),
        |kind| matches!(kind, EventKind::Progress { progress, .. } if *progress >= 3.0),
    )
    .await;
    let progress: Vec<(Value, f64, Option<f64>, Option<String>)> = events
        .into_iter()
        .filter_map(|kind| match kind {
            EventKind::Progress {
                token,
                progress,
                total,
                message,
            } => Some((token, progress, total, message)),
            _ => None,
        })
        .collect();
    assert_eq!(progress.len(), 3, "{progress:?}");
    assert!(
        progress
            .iter()
            .all(|(seen, _, total, _)| *seen == token && *total == Some(3.0))
    );
    assert_eq!(progress[2].3.as_deref(), Some("step 3 of 3"));
}

#[tokio::test]
async fn completions_suggest_prompt_arguments_and_template_variables() {
    let session = connect(Schema::V1, SessionOptions::default()).await;
    let snap = session.snapshot().await.unwrap();
    assert!(snap.has_capability("completions"));
    let none = BTreeMap::new();
    let names = session
        .complete(
            &mcp_core::CompletionTarget::Prompt("greet".into()),
            "name",
            "g",
            &none,
        )
        .await
        .unwrap();
    assert_eq!(names.values, ["Grace", "Guido"]);
    assert!(!names.has_more);
    let filled = BTreeMap::from([("text".to_owned(), "a b".to_owned())]);
    let styles = session
        .complete(
            &mcp_core::CompletionTarget::Prompt("summarize".into()),
            "style",
            "",
            &filled,
        )
        .await
        .unwrap();
    assert_eq!(styles.values, ["brief", "detailed"]);
    let ids = session
        .complete(
            &mcp_core::CompletionTarget::ResourceTemplate("mock://item/{id}".into()),
            "id",
            "4",
            &none,
        )
        .await
        .unwrap();
    assert_eq!(ids.values, ["42"]);
}
