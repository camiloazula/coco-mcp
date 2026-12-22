//! When a connection starts, how many there may be, and what ends one.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use mcp_gateway::{
    Connector, Gateway, Limits, NoAuth, Opened, RelayServer, StderrSink, UpstreamError,
    stdio_over_streams,
};
use mcp_mockserver::http::HttpAuth;
use serde_json::json;

use crate::fake_server::{Fake, fake};
use crate::harness::{TOKEN, initialize, messages, session_of, start, start_with, wait_for};
use crate::real_servers::{connector, http_mock};

#[tokio::test]
async fn an_agent_ends_its_session_and_the_server_behind_it() {
    let connector = fake();
    let closes = connector.closes.clone();
    let harness = start(vec![("fake", connector)]).await;
    let response = harness.post("fake", None, &initialize()).await;
    let session = session_of(&response);
    messages(response).await;
    assert_eq!(harness.gateway.connections(), 1);

    let ended = harness
        .request(reqwest::Method::DELETE, "fake")
        .header("mcp-session-id", &session)
        .send()
        .await
        .unwrap();
    assert_eq!(ended.status(), 204);
    assert_eq!(*closes.lock().unwrap(), 1, "the server was closed");
    assert_eq!(harness.gateway.connections(), 0);
    let ping = json!({"jsonrpc": "2.0", "id": 3, "method": "ping"});
    assert_eq!(
        harness.post("fake", Some(&session), &ping).await.status(),
        404
    );
    assert!(
        harness
            .observer
            .log()
            .contains(&"closed the agent ended the session".to_owned())
    );
    harness.gateway.stop().await;
}

#[tokio::test]
async fn a_server_that_goes_away_ends_the_connection() {
    // A server whose output ends, as a process that exited does.
    struct Exits;
    #[async_trait]
    impl Connector for Exits {
        async fn open(&self, _: StderrSink) -> Result<Opened, UpstreamError> {
            let (reader, _kept) = tokio::io::duplex(64);
            let (_, writer) = tokio::io::duplex(64);
            Ok(stdio_over_streams(reader, writer, None))
        }
    }
    let harness = start(vec![("gone", Arc::new(Exits))]).await;
    let _ = harness.post("gone", None, &initialize()).await;
    wait_for("the connection to end", || {
        harness.gateway.connections() == 0
    })
    .await;
    harness.gateway.stop().await;
}

#[tokio::test]
async fn changing_the_servers_ends_the_connections_to_one_that_changed() {
    let first = fake();
    let harness = start(vec![("a", first.clone()), ("b", fake())]).await;
    let ping = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"});
    let on_a = session_of(&harness.post("a", None, &initialize()).await);
    let on_b = session_of(&harness.post("b", None, &initialize()).await);
    assert_eq!(harness.gateway.connections(), 2);

    // `a` stays as it is, `b` is replaced, `c` is new.
    let servers = vec![
        RelayServer {
            namespace: "a".into(),
            connector: first,
        },
        RelayServer {
            namespace: "b".into(),
            connector: fake(),
        },
        RelayServer {
            namespace: "c".into(),
            connector: fake(),
        },
    ];
    harness.gateway.set_servers(servers).await;
    assert_eq!(harness.post("a", Some(&on_a), &ping).await.status(), 200);
    assert_eq!(harness.post("b", Some(&on_b), &ping).await.status(), 404);
    assert_eq!(harness.post("c", None, &initialize()).await.status(), 200);

    harness.gateway.set_servers(vec![]).await;
    assert_eq!(harness.post("a", Some(&on_a), &ping).await.status(), 404);
    assert_eq!(
        harness.post("a", None, &initialize()).await.status(),
        404,
        "no such path now"
    );
    harness.gateway.stop().await;
}

#[tokio::test]
async fn stopping_ends_every_connection() {
    let connector = fake();
    let closes = connector.closes.clone();
    let harness = start(vec![("fake", connector)]).await;
    for _ in 0..3 {
        harness.post("fake", None, &initialize()).await;
    }
    assert_eq!(harness.gateway.connections(), 3);
    let observer = harness.observer.clone();
    harness.gateway.stop().await;
    assert_eq!(*closes.lock().unwrap(), 3);
    assert_eq!(
        observer
            .log()
            .iter()
            .filter(|line| line.starts_with("closed"))
            .count(),
        3
    );
}

#[tokio::test]
async fn one_server_takes_only_so_many_agents() {
    let harness = start(vec![("fake", fake())]).await;
    for _ in 0..16 {
        assert_eq!(
            harness.post("fake", None, &initialize()).await.status(),
            200
        );
    }
    assert_eq!(
        harness.post("fake", None, &initialize()).await.status(),
        429
    );
    harness.gateway.stop().await;
}

#[tokio::test]
async fn a_message_that_does_not_start_a_connection_makes_none() {
    let harness = start(vec![("fake", fake())]).await;
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {}});
    assert_eq!(harness.post("fake", None, &call).await.status(), 400);
    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert_eq!(harness.post("fake", None, &note).await.status(), 400);
    assert_eq!(harness.gateway.connections(), 0);
    assert!(harness.observer.log().is_empty(), "nothing was opened");
    harness.gateway.stop().await;
}

#[tokio::test]
async fn a_request_the_agent_gave_up_on_does_not_keep_its_connection() {
    let limits = Limits {
        idle: Duration::from_millis(150),
        sweep: Duration::from_millis(50),
        ..Limits::default()
    };
    let harness = start_with(vec![("fake", fake())], limits).await;
    let response = harness.post("fake", None, &initialize()).await;
    let session = session_of(&response);
    messages(response).await;
    // A request the server never answers, whose stream the agent drops.
    let hang = json!({"jsonrpc": "2.0", "id": 9, "method": "hang_up"});
    let abandoned = harness.post("fake", Some(&session), &hang).await;
    assert_eq!(harness.gateway.connections(), 1);
    drop(abandoned);
    wait_for("the sweep to end it", || harness.gateway.connections() == 0).await;
    assert!(
        harness
            .observer
            .log()
            .iter()
            .any(|line| line.contains("idle"))
    );
    harness.gateway.stop().await;
}

#[tokio::test]
async fn stopping_frees_the_port_for_the_next_start_at_once() {
    let server = http_mock(HttpAuth::None).await;
    let harness = start(vec![("web", connector(&server.url, Arc::new(NoAuth)))]).await;
    let response = harness.post("web", None, &initialize()).await;
    messages(response).await;
    assert_eq!(harness.gateway.connections(), 1);
    let port = harness.gateway.addr().port();
    harness.gateway.stop().await;
    let again = Gateway::start(port, TOKEN.into(), vec![], Arc::new(mcp_gateway::Silent))
        .await
        .expect("the port is free after stop");
    again.stop().await;
    server.shutdown();
}

#[tokio::test]
async fn agents_that_arrive_together_cannot_pass_the_cap() {
    // A server slow to open, so every request is in the middle of it at once.
    struct Slow(Arc<Fake>);
    #[async_trait]
    impl Connector for Slow {
        async fn open(&self, stderr: StderrSink) -> Result<Opened, UpstreamError> {
            tokio::time::sleep(Duration::from_millis(150)).await;
            self.0.open(stderr).await
        }
    }
    let limits = Limits {
        connections: 4,
        ..Limits::default()
    };
    let harness = Arc::new(start_with(vec![("slow", Arc::new(Slow(fake())))], limits).await);
    let mut tasks = Vec::new();
    for _ in 0..12 {
        let harness = harness.clone();
        tasks.push(tokio::spawn(async move {
            harness
                .post("slow", None, &initialize())
                .await
                .status()
                .as_u16()
        }));
    }
    let mut statuses = Vec::new();
    for task in tasks {
        statuses.push(task.await.unwrap());
    }
    assert_eq!(
        statuses.iter().filter(|status| **status == 200).count(),
        4,
        "{statuses:?}"
    );
    assert_eq!(
        statuses.iter().filter(|status| **status == 429).count(),
        8,
        "{statuses:?}"
    );
    assert_eq!(harness.gateway.connections(), 4);
    harness.gateway.stop().await;
}
