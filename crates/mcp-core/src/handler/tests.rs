//! How the client answers what a server asks of it.

use super::*;
use crate::event::ElicitationAction;

#[test]
fn policy_round_trips_through_json() {
    let policy = ServerRequestPolicy {
        sampling: SamplingPolicy::Auto {
            model: "m".into(),
            text: "t".into(),
        },
        elicitation: ElicitationPolicy::Prompt,
        roots: RootsPolicy::Fixed {
            roots: vec![Root {
                uri: "file:///tmp".into(),
                name: None,
            }],
        },
        prompt_timeout: Duration::from_secs(5),
    };
    let json = serde_json::to_value(&policy).unwrap();
    assert_eq!(json["sampling"]["mode"], "auto");
    assert_eq!(json["prompt_timeout"], 5);
    let back: ServerRequestPolicy = serde_json::from_value(json).unwrap();
    assert_eq!(back, policy);
}

#[test]
fn the_default_policy_asks_a_person() {
    let policy = ServerRequestPolicy::default();
    assert_eq!(policy.sampling, SamplingPolicy::Prompt);
    assert_eq!(policy.elicitation, ElicitationPolicy::Prompt);
    assert_eq!(policy.roots, RootsPolicy::Prompt);
    assert_eq!(policy.prompt_timeout, Duration::from_secs(120));
}

#[test]
fn input_requests_read_as_the_requests_a_legacy_server_sends() {
    let kind = |value: Value| input_request_kind(&value);
    assert_eq!(
        kind(json!({"method": "roots/list"})).unwrap(),
        ServerRequestKind::ListRoots
    );
    let sampling = json!({"messages": [], "maxTokens": 8});
    assert_eq!(
        kind(json!({"method": "sampling/createMessage", "params": sampling})).unwrap(),
        ServerRequestKind::Sampling(sampling)
    );
    let schema = json!({"type": "object", "properties": {}});
    assert_eq!(
        kind(json!({"method": "elicitation/create", "params": {
            "message": "name?", "requestedSchema": schema
        }}))
        .unwrap(),
        ServerRequestKind::Elicitation {
            message: "name?".into(),
            mode: ElicitationMode::Form { schema },
        }
    );
    assert_eq!(
        kind(json!({"method": "elicitation/create", "params": {
            "mode": "url", "message": "verify", "url": "https://example.com"
        }}))
        .unwrap(),
        ServerRequestKind::Elicitation {
            message: "verify".into(),
            mode: ElicitationMode::Url {
                url: "https://example.com".into(),
                elicitation_id: None,
            },
        },
        "no elicitationId is needed"
    );
    assert!(kind(json!({"method": "ping"})).is_err());
    assert!(kind(json!({"method": "elicitation/create", "params": {"mode": "url"}})).is_err());
    for url in [
        "file:///etc/passwd",
        "x-apple.systempreferences:",
        "javascript:alert(1)",
        "not a url",
    ] {
        let err =
            kind(json!({"method": "elicitation/create", "params": {"mode": "url", "url": url}}))
                .unwrap_err();
        assert!(err.to_string().contains("open"), "{url}: {err}");
    }
}

#[tokio::test]
async fn answers_follow_the_policy_without_a_listener() {
    let client =
        |policy| CocoClient::new(EventSink::new(16), policy, Implementation::new("t", "0"));
    let never = CancellationToken::new();
    let refusing = client(ServerRequestPolicy {
        sampling: SamplingPolicy::Reject,
        elicitation: ElicitationPolicy::Decline,
        roots: RootsPolicy::Fixed {
            roots: vec![Root {
                uri: "file:///work".into(),
                name: None,
            }],
        },
        ..ServerRequestPolicy::default()
    });
    let sampled = refusing
        .answer(Value::Null, ServerRequestKind::Sampling(json!({})), &never)
        .await;
    assert!(sampled.is_err());
    let elicited = ServerRequestKind::Elicitation {
        message: "m".into(),
        mode: ElicitationMode::Form { schema: json!({}) },
    };
    assert_eq!(
        refusing.answer(Value::Null, elicited.clone(), &never).await,
        Ok(json!({"action": "decline"}))
    );
    assert_eq!(
        refusing
            .answer(Value::Null, ServerRequestKind::ListRoots, &never)
            .await,
        Ok(json!({"roots": [{"uri": "file:///work"}]}))
    );

    // Asking with nobody listening falls back at once.
    let asking = client(ServerRequestPolicy::default());
    assert_eq!(
        asking.answer(Value::Null, elicited, &never).await,
        Ok(json!({"action": "decline"}))
    );
    assert_eq!(
        asking
            .answer(Value::Null, ServerRequestKind::ListRoots, &never)
            .await,
        Ok(json!({"roots": []}))
    );
    assert_eq!(
        serde_json::to_value(ElicitationAction::Accept).unwrap(),
        json!("accept")
    );
}
