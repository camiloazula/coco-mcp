//! A refusal of the server, as the agent hears it.

use std::sync::Arc;

use mcp_gateway::UpstreamError;

use crate::fake_server::{Fake, script};
use crate::harness::{initialize, start, wait_for};

#[tokio::test]
async fn an_http_error_from_the_server_reaches_the_agent_as_it_was() {
    let refusing = Arc::new(Fake {
        script: script(),
        fail: Some(|| UpstreamError::Http {
            status: 406,
            headers: vec![("content-type".into(), "application/json".into())],
            body: br#"{"error":"not acceptable"}"#.to_vec(),
        }),
        closes: Arc::default(),
    });
    let harness = start(vec![("fake", refusing)]).await;
    let response = harness.post("fake", None, &initialize()).await;
    assert_eq!(response.status(), 406);
    assert_eq!(response.headers()["content-type"], "application/json");
    assert_eq!(
        response.text().await.unwrap(),
        r#"{"error":"not acceptable"}"#
    );
    // The connection that could not start is not left behind.
    wait_for("it to end", || harness.gateway.connections() == 0).await;
    harness.gateway.stop().await;
}

#[tokio::test]
async fn a_servers_refusal_of_the_gateway_is_not_taken_for_the_agents_own() {
    let refusing = Arc::new(Fake {
        script: script(),
        fail: Some(|| UpstreamError::Http {
            status: 401,
            headers: vec![(
                "www-authenticate".into(),
                "Bearer realm=\"upstream\"".into(),
            )],
            body: br#"{"error":"bad token"}"#.to_vec(),
        }),
        closes: Arc::default(),
    });
    let harness = start(vec![("fake", refusing)]).await;
    let response = harness.post("fake", None, &initialize()).await;
    assert_eq!(response.status(), 502, "not the 401 the agent would act on");
    assert!(!response.headers().contains_key("www-authenticate"));
    let text = response.text().await.unwrap();
    assert!(
        text.contains("HTTP 401") && text.contains("bad token"),
        "{text}"
    );
    harness.gateway.stop().await;
}
