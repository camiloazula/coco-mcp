//! What the server asks of the client, and who answers.

use std::time::Duration;

use mcp_core::{
    ElicitationAction, ElicitationPolicy, EventCategory, EventKind, RootsPolicy, SamplingPolicy,
    ServerRequestKind, ServerRequestPolicy, ServerResponse, Session, SessionOptions,
};
use mcp_mockserver::Schema;
use serde_json::{Value, json};

use crate::harness::{collect_until, connect};

/// Returns the texts of the three tools that send server requests.
///
/// In order: elicitation, sampling, roots.
async fn server_request_texts(session: &Session) -> [String; 3] {
    let text =
        |outcome: mcp_core::CallOutcome| outcome.content[0]["text"].as_str().unwrap().to_owned();
    let elicit = session
        .call_tool("elicit", json!({"question": "?"}))
        .await
        .unwrap();
    let sample = session
        .call_tool("sample", json!({"prompt": "p"}))
        .await
        .unwrap();
    let roots = session.call_tool("roots", json!({})).await.unwrap();
    [text(elicit), text(sample), text(roots)]
}

#[tokio::test]
async fn a_refusing_policy_answers_without_asking() {
    let options = SessionOptions {
        policy: ServerRequestPolicy {
            sampling: SamplingPolicy::Reject,
            elicitation: ElicitationPolicy::Decline,
            roots: RootsPolicy::Fixed { roots: Vec::new() },
            ..ServerRequestPolicy::default()
        },
        ..SessionOptions::default()
    };
    let session = connect(Schema::V1, options).await;
    // A listener that never answers: the refusing policy does not ask it.
    let _events = session.events();
    let [elicit, sample, roots] =
        tokio::time::timeout(Duration::from_secs(10), server_request_texts(&session))
            .await
            .expect("a refusing policy never waits");
    assert_eq!(elicit, "declined");
    assert!(sample.contains("sampling error"), "{sample}");
    assert!(sample.contains("rejected by client policy"), "{sample}");
    assert_eq!(roots, r#"{"roots":[]}"#);
}

#[tokio::test]
async fn the_default_policy_falls_back_when_nobody_listens() {
    let session = connect(Schema::V1, SessionOptions::default()).await;
    let [elicit, sample, roots] =
        tokio::time::timeout(Duration::from_secs(10), server_request_texts(&session))
            .await
            .expect("with no listener the default does not wait for an answer");
    assert_eq!(elicit, "declined");
    assert!(sample.contains("sampling error"), "{sample}");
    assert!(sample.contains("unanswered"), "{sample}");
    assert_eq!(roots, r#"{"roots":[]}"#);
}

#[tokio::test]
async fn server_requests_can_be_answered_by_a_listener() {
    let options = SessionOptions {
        policy: ServerRequestPolicy {
            sampling: SamplingPolicy::Prompt,
            elicitation: ElicitationPolicy::Prompt,
            roots: RootsPolicy::Prompt,
            prompt_timeout: Duration::from_secs(5),
        },
        ..SessionOptions::default()
    };
    let session = connect(Schema::V1, options).await;
    let mut events = session.events();
    let answerer = tokio::spawn(async move {
        let mut answered = 0;
        while answered < 3 {
            let Ok(event) = events.recv().await else {
                break;
            };
            assert_eq!(
                matches!(event.kind, EventKind::ServerRequest(_)),
                event.kind.category() == EventCategory::ServerRequest
            );
            if let EventKind::ServerRequest(request) = event.kind {
                let response = match &request.kind {
                    ServerRequestKind::Elicitation { message, mode } => {
                        assert_eq!(message, "favourite colour?");
                        assert!(
                            matches!(mode, mcp_core::ElicitationMode::Form { schema } if schema["properties"]["answer"].is_object())
                        );
                        ServerResponse::Elicitation {
                            action: ElicitationAction::Accept,
                            content: Some(json!({"answer": "teal"})),
                        }
                    }
                    ServerRequestKind::Sampling(params) => {
                        assert_eq!(params["messages"][0]["content"]["text"], "p");
                        ServerResponse::Sampling(json!({
                            "model": "test-model",
                            "role": "assistant",
                            "content": {"type": "text", "text": "hello"},
                            "stopReason": "endTurn"
                        }))
                    }
                    ServerRequestKind::ListRoots => ServerResponse::Roots(vec![mcp_core::Root {
                        uri: "file:///work".into(),
                        name: Some("work".into()),
                    }]),
                };
                assert!(request.respond(response));
                answered += 1;
            }
        }
        answered
    });

    let elicit = session
        .call_tool("elicit", json!({"question": "favourite colour?"}))
        .await
        .unwrap();
    assert_eq!(elicit.content[0]["text"], "answer=teal");
    let sample = session
        .call_tool("sample", json!({"prompt": "p"}))
        .await
        .unwrap();
    let result: Value = serde_json::from_str(sample.content[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["model"], "test-model");
    assert_eq!(result["content"]["text"], "hello");
    let roots = session.call_tool("roots", json!({})).await.unwrap();
    assert!(
        roots.content[0]["text"]
            .as_str()
            .unwrap()
            .contains("file:///work")
    );
    assert_eq!(answerer.await.unwrap(), 3);
}

#[tokio::test]
async fn auto_sampling_policy_answers_without_listener() {
    let options = SessionOptions {
        policy: ServerRequestPolicy {
            sampling: SamplingPolicy::Auto {
                model: "canned".into(),
                text: "canned reply".into(),
            },
            ..ServerRequestPolicy::default()
        },
        ..SessionOptions::default()
    };
    let session = connect(Schema::V1, options).await;
    let sample = session
        .call_tool("sample", json!({"prompt": "p"}))
        .await
        .unwrap();
    let result: Value = serde_json::from_str(sample.content[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["model"], "canned");
    assert_eq!(result["content"]["text"], "canned reply");
}

#[tokio::test]
async fn a_request_the_server_withdraws_is_announced() {
    let session = connect(Schema::V1, SessionOptions::default()).await;
    let mut rx = session.events();
    let call = {
        let session = session.clone();
        tokio::spawn(async move {
            session
                .call_tool(
                    "elicit",
                    json!({"question": "still there?", "timeout_ms": 200}),
                )
                .await
        })
    };
    let events = collect_until(&mut rx, Duration::from_secs(3), |kind| {
        matches!(kind, EventKind::RequestCancelled { .. })
    })
    .await;
    let asked = events.iter().find_map(|kind| match kind {
        EventKind::ServerRequest(request) => Some(request.id.clone()),
        _ => None,
    });
    let withdrawn = events.iter().find_map(|kind| match kind {
        EventKind::RequestCancelled { id, .. } => Some(id.clone()),
        _ => None,
    });
    assert!(asked.is_some(), "the server asked: {events:?}");
    assert_eq!(withdrawn, asked, "and withdrew that same request");
    let out = tokio::time::timeout(Duration::from_secs(2), call)
        .await
        .expect("the tool gives up")
        .unwrap()
        .unwrap();
    assert_eq!(out.content[0]["text"], "withdrawn");
}
