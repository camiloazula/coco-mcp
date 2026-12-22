//! What the root answers for all its servers at once.

use std::sync::Arc;
use std::time::Duration;

use mcp_gateway::RelayServer;
use mcp_mockserver::Schema;
use serde_json::{Value, json};

use crate::harness::{initialize, messages, session_of, start, wait_for};
use crate::real_servers::MockOverStreams;
use crate::rich_server::{
    Broken, Rich, ask, rich, rich_with_pages, rich_with_prompts, root_of_two,
};

#[tokio::test]
async fn the_root_answers_for_all_the_servers_at_once() {
    let harness = start(vec![
        ("a", rich_with_prompts("a")),
        ("b", rich_with_pages("b")),
    ])
    .await;
    let response = harness.post("", None, &initialize()).await;
    assert_eq!(response.status(), 200);
    let session = session_of(&response);
    let init = messages(response).await;
    let result = &init[0]["result"];
    assert_eq!(init[0]["id"], 1);
    assert_eq!(result["serverInfo"]["name"], "coco-mcp-gateway");
    assert_eq!(result["protocolVersion"], "2025-11-25");
    let capabilities = &result["capabilities"];
    assert_eq!(capabilities["tools"]["listChanged"], true);
    assert!(capabilities.get("resources").is_some() && capabilities.get("logging").is_some());
    assert!(
        capabilities.get("prompts").is_some(),
        "one of them has prompts"
    );

    // Each server was started, told who the agent is, and shaken hands with.
    for ns in ["a", "b"] {
        assert_eq!(
            harness.observer.of(ns),
            [
                format!("opened {ns}"),
                "client test-agent 9.1".to_owned(),
                "-> initialize".to_owned(),
                "<- result \"coco:init\"".to_owned(),
                "-> notifications/initialized".to_owned(),
            ],
            "{ns}"
        );
    }
    // It is its own session, and ping is answered without asking anyone.
    let pong = ask(&harness, &session, 2, "ping", json!({})).await;
    assert_eq!(pong["result"], json!({}));
    harness.gateway.stop().await;
}

#[tokio::test]
async fn the_root_speaks_initialize_and_nothing_else_first() {
    let harness = start(vec![("a", rich("a"))]).await;
    let discover = json!({"jsonrpc": "2.0", "id": 1, "method": "server/discover"});
    let refused = harness.post("", None, &discover).await;
    assert_eq!(refused.status(), 400);
    assert!(refused.text().await.unwrap().contains("-32601"));
    let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    assert_eq!(harness.post("", None, &list).await.status(), 400);
    assert_eq!(harness.gateway.connections(), 0);
    // A second initialize is refused: the handshake was done.
    let response = harness.post("", None, &initialize()).await;
    let session = session_of(&response);
    messages(response).await;
    let again = ask(&harness, &session, 5, "initialize", json!({})).await;
    assert_eq!(again["error"]["code"], -32600);
    harness.gateway.stop().await;
}

#[tokio::test]
async fn tools_and_prompts_are_listed_with_their_server_in_front() {
    let (harness, session) = root_of_two().await;
    let tools = ask(&harness, &session, 2, "tools/list", json!({})).await;
    let mut names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    // b's list came in two pages; both are here.
    assert_eq!(names, ["a__echo", "a__only_a", "b__echo", "b__only_b"]);
    let prompts = ask(&harness, &session, 3, "prompts/list", json!({})).await;
    assert_eq!(
        prompts["result"]["prompts"][0]["name"], "a__brief",
        "only a has any"
    );
    harness.gateway.stop().await;
}

#[tokio::test]
async fn a_call_goes_to_the_server_its_name_says() {
    let (harness, session) = root_of_two().await;
    let call = ask(
        &harness,
        &session,
        2,
        "tools/call",
        json!({"name": "b__echo", "arguments": {"x": 1}}),
    )
    .await;
    assert_eq!(
        call["result"]["content"][0]["text"], "b:\"echo\":{\"x\":1}",
        "stripped for b"
    );
    assert!(
        harness
            .observer
            .of("b")
            .contains(&"-> tools/call".to_owned())
    );
    assert!(
        !harness
            .observer
            .of("a")
            .contains(&"-> tools/call".to_owned())
    );

    let prompt = ask(
        &harness,
        &session,
        3,
        "prompts/get",
        json!({"name": "a__brief"}),
    )
    .await;
    assert_eq!(
        prompt["result"]["messages"][0]["content"]["text"],
        "a prompt \"brief\""
    );
    let unknown = ask(
        &harness,
        &session,
        4,
        "tools/call",
        json!({"name": "nobody__echo"}),
    )
    .await;
    assert_eq!(unknown["error"]["code"], -32602);
    let bare = ask(&harness, &session, 5, "tools/call", json!({"name": "echo"})).await;
    assert_eq!(
        bare["error"]["code"], -32602,
        "a name with no server in front"
    );
    let missing = ask(&harness, &session, 6, "no/such/method", json!({})).await;
    assert_eq!(missing["error"]["code"], -32601);
    harness.gateway.stop().await;
}

#[tokio::test]
async fn resources_keep_their_uris_and_are_read_from_the_server_that_serves_them() {
    let (harness, session) = root_of_two().await;
    let list = ask(&harness, &session, 2, "resources/list", json!({})).await;
    let uris: Vec<&str> = list["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|resource| resource["uri"].as_str().unwrap())
        .collect();
    assert_eq!(
        uris,
        ["shared://both", "own://a/doc", "own://b/doc"],
        "listed once"
    );
    // The server after the first is told it lost the URI.
    assert!(
        harness
            .observer
            .of("b")
            .iter()
            .any(|line| line.contains("shared://both") && line.contains("serves it at the root")),
        "{:?}",
        harness.observer.of("b")
    );
    let templates = ask(&harness, &session, 3, "resources/templates/list", json!({})).await;
    assert_eq!(
        templates["result"]["resourceTemplates"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    let read = |uri: &'static str| json!({"uri": uri});
    let first = ask(
        &harness,
        &session,
        4,
        "resources/read",
        read("shared://both"),
    )
    .await;
    assert_eq!(
        first["result"]["contents"][0]["text"], "a read",
        "the first in order: {first}"
    );
    let own = ask(&harness, &session, 5, "resources/read", read("own://b/doc")).await;
    assert_eq!(own["result"]["contents"][0]["text"], "b read");
    let by_template = ask(&harness, &session, 6, "resources/read", read("tpl://b/7")).await;
    assert_eq!(by_template["result"]["contents"][0]["text"], "b read");
    let nowhere = ask(&harness, &session, 7, "resources/read", read("nowhere://x")).await;
    assert_eq!(nowhere["error"]["code"], -32002);
    assert_eq!(nowhere["error"]["data"]["uri"], "nowhere://x");

    // A URI a tool result linked to is served by the tool's server.
    ask(
        &harness,
        &session,
        8,
        "tools/call",
        json!({"name": "b__echo", "arguments": {}}),
    )
    .await;
    let linked = ask(
        &harness,
        &session,
        9,
        "resources/read",
        read("linked://b/x"),
    )
    .await;
    assert_eq!(linked["result"]["contents"][0]["text"], "b read");
    // Completion and subscription follow the same ways.
    let completion = ask(
        &harness,
        &session,
        10,
        "completion/complete",
        json!({"ref": {"type": "ref/resource", "uri": "own://b/doc"}, "argument": {}}),
    )
    .await;
    assert_eq!(completion["result"]["completion"]["values"][0], "b");
    let prompt = ask(
        &harness,
        &session,
        11,
        "completion/complete",
        json!({"ref": {"type": "ref/prompt", "name": "a__brief"}, "argument": {}}),
    )
    .await;
    assert_eq!(prompt["result"]["completion"]["values"][0], "a");
    harness.gateway.stop().await;
}

#[tokio::test]
async fn a_request_a_server_makes_goes_to_the_agent_and_its_answer_back() {
    let (harness, session) = root_of_two().await;
    let call = json!({"jsonrpc": "2.0", "id": 21, "method": "tools/call",
        "params": {"name": "b__ask", "arguments": {}}});
    let response = harness.post("", Some(&session), &call).await;
    assert_eq!(response.status(), 200);
    use futures::StreamExt as _;
    let mut stream = response.bytes_stream();
    let mut seen = String::new();
    // The server (b, the second) asks the agent something, under an id that
    // says who asked and what it was.
    let asked = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(chunk) = stream.next().await {
            seen.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
            if seen.contains("sampling/createMessage") {
                break;
            }
        }
    })
    .await;
    assert!(asked.is_ok(), "{seen}");
    let line = seen.lines().find(|line| line.contains("sampling")).unwrap();
    let request: Value = serde_json::from_str(line.trim_start_matches("data:").trim()).unwrap();
    assert_eq!(request["id"], "coco-1-0", "server 1, its own id 0");
    assert_eq!(request["params"]["from"], "b");

    let answer = json!({"jsonrpc": "2.0", "id": "coco-1-0", "result": {"text": "yes"}});
    assert_eq!(
        harness.post("", Some(&session), &answer).await.status(),
        202
    );
    let finished = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(chunk) = stream.next().await {
            seen.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
        }
    })
    .await;
    assert!(finished.is_ok(), "{seen}");
    assert!(
        seen.contains("answer:\\\"yes\\\"") || seen.contains("answer:"),
        "{seen}"
    );
    assert!(
        seen.contains("\"id\":21"),
        "the call's own answer, under the agent's id"
    );
    harness.gateway.stop().await;
}

#[tokio::test]
async fn a_server_that_cannot_open_is_left_out_and_a_root_of_none_is_refused() {
    let harness = start(vec![("a", rich("a")), ("broken", Arc::new(Broken))]).await;
    let response = harness.post("", None, &initialize()).await;
    assert_eq!(response.status(), 200);
    let session = session_of(&response);
    messages(response).await;
    let tools = ask(&harness, &session, 2, "tools/list", json!({})).await;
    assert_eq!(
        tools["result"]["tools"].as_array().unwrap().len(),
        2,
        "only a's"
    );
    assert!(
        harness
            .observer
            .of("broken")
            .iter()
            .any(|line| line.contains("could not open") && line.contains("it will not start"))
    );
    harness.gateway.stop().await;

    let none = start(vec![("broken", Arc::new(Broken))]).await;
    let refused = none.post("", None, &initialize()).await;
    assert_eq!(refused.status(), 502);
    assert_eq!(none.gateway.connections(), 0);
    none.gateway.stop().await;
}

#[tokio::test]
async fn changing_a_server_ends_the_root_and_a_new_one_has_the_new_servers() {
    let (harness, session) = root_of_two().await;
    let before = harness.gateway.connections();
    assert_eq!(before, 1);
    harness
        .gateway
        .set_servers(vec![
            RelayServer {
                namespace: "a".into(),
                connector: rich_with_prompts("a"),
            },
            RelayServer {
                namespace: "c".into(),
                connector: rich("c"),
            },
        ])
        .await;
    let ping = json!({"jsonrpc": "2.0", "id": 9, "method": "ping"});
    assert_eq!(harness.post("", Some(&session), &ping).await.status(), 404);
    let response = harness.post("", None, &initialize()).await;
    let fresh = session_of(&response);
    messages(response).await;
    let tools = ask(&harness, &fresh, 2, "tools/list", json!({})).await;
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"c__echo") && !names.iter().any(|n| n.starts_with("b__")),
        "{names:?}"
    );
    harness.gateway.set_servers(vec![]).await;
    assert_eq!(
        harness.post("", None, &initialize()).await.status(),
        404,
        "no servers, no root"
    );
    harness.gateway.stop().await;
}

#[tokio::test]
async fn the_mock_servers_merged_at_the_root() {
    let harness = start(vec![
        ("one", Arc::new(MockOverStreams(Schema::V1))),
        ("two", Arc::new(MockOverStreams(Schema::V2))),
    ])
    .await;
    let response = harness.post("", None, &initialize()).await;
    assert_eq!(response.status(), 200);
    let session = session_of(&response);
    messages(response).await;
    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert_eq!(harness.post("", Some(&session), &note).await.status(), 202);

    let tools = ask(&harness, &session, 2, "tools/list", json!({})).await;
    let names: Vec<String> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect();
    assert!(names.contains(&"one__echo".to_owned()), "{names:?}");
    assert!(names.contains(&"two__add".to_owned()), "{names:?}");
    assert!(
        names
            .iter()
            .all(|n| n.starts_with("one__") || n.starts_with("two__"))
    );

    let echoed = ask(
        &harness,
        &session,
        3,
        "tools/call",
        json!({"name": "one__echo", "arguments": {"text": "merged"}}),
    )
    .await;
    assert_eq!(echoed["result"]["content"][0]["text"], "merged");
    assert!(
        harness
            .observer
            .of("one")
            .contains(&"-> tools/call".to_owned())
    );
    assert!(
        !harness
            .observer
            .of("two")
            .contains(&"-> tools/call".to_owned())
    );

    // Both list `mock://text/hello`: it is listed once, and read from one.
    let list = ask(&harness, &session, 4, "resources/list", json!({})).await;
    let hello = list["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|resource| resource["uri"] == "mock://text/hello")
        .count();
    assert_eq!(hello, 1);
    let read = ask(
        &harness,
        &session,
        5,
        "resources/read",
        json!({"uri": "mock://text/hello"}),
    )
    .await;
    assert!(
        read["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("Hello")
    );
    harness.gateway.stop().await;
}

#[tokio::test]
async fn the_root_speaks_the_oldest_version_every_server_agreed_to() {
    let old = Arc::new(Rich {
        namespace: "old",
        prompts: false,
        pages: false,
        version: "2025-06-18",
        fail_lists: false,
    });
    let harness = start(vec![("a", rich("a")), ("old", old)]).await;
    let response = harness.post("", None, &initialize()).await;
    let init = messages(response).await;
    assert_eq!(init[0]["result"]["protocolVersion"], "2025-06-18");
    harness.gateway.stop().await;

    let same = start(vec![("a", rich("a"))]).await;
    let init = messages(same.post("", None, &initialize()).await).await;
    assert_eq!(
        init[0]["result"]["protocolVersion"], "2025-11-25",
        "as asked"
    );
    same.gateway.stop().await;
}

#[tokio::test]
async fn subscriptions_levels_and_cancellations_are_routed() {
    let (harness, session) = root_of_two().await;
    let sub = ask(
        &harness,
        &session,
        2,
        "resources/subscribe",
        json!({"uri": "own://b/doc"}),
    )
    .await;
    assert_eq!(sub["result"], json!({}));
    assert!(
        harness
            .observer
            .of("b")
            .contains(&"-> resources/subscribe".to_owned())
    );
    assert!(
        !harness
            .observer
            .of("a")
            .contains(&"-> resources/subscribe".to_owned())
    );

    // A level is set on every server that logs.
    let level = ask(
        &harness,
        &session,
        3,
        "logging/setLevel",
        json!({"level": "debug"}),
    )
    .await;
    assert_eq!(level["result"], json!({}));
    for ns in ["a", "b"] {
        assert!(
            harness
                .observer
                .of(ns)
                .contains(&"-> logging/setLevel".to_owned()),
            "{ns}"
        );
    }

    // A request in flight is cancelled at the server that has it.
    let hang = json!({"jsonrpc": "2.0", "id": 40, "method": "tools/call",
        "params": {"name": "b__hang", "arguments": {}}});
    let _waiting = harness.post("", Some(&session), &hang).await;
    let cancel = json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
        "params": {"requestId": 40}});
    assert_eq!(
        harness.post("", Some(&session), &cancel).await.status(),
        202
    );
    wait_for("the cancellation at b", || {
        harness
            .observer
            .of("b")
            .contains(&"-> notifications/cancelled".to_owned())
    })
    .await;
    assert!(
        !harness
            .observer
            .of("a")
            .contains(&"-> notifications/cancelled".to_owned())
    );
    harness.gateway.stop().await;
}

#[tokio::test]
async fn only_the_servers_after_the_first_to_list_a_uri_are_told_it_is_not_theirs() {
    let harness = start(vec![("a", rich("a")), ("b", rich("b")), ("c", rich("c"))]).await;
    let response = harness.post("", None, &initialize()).await;
    let session = session_of(&response);
    messages(response).await;
    ask(&harness, &session, 2, "resources/list", json!({})).await;
    let told =
        |ns: &str| {
            harness.observer.of(ns).iter().any(|line| {
                line.contains("shared://both") && line.contains("serves it at the root")
            })
        };
    assert!(!told("a"), "the first lists it and serves it");
    assert!(told("b") && told("c"));
    harness.gateway.stop().await;
}
