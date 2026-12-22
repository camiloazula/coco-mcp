//! A request as a JSON-RPC message and as a `curl` command.

use super::*;

fn body() -> Value {
    json_rpc("tools/call", &json!({"name": "get_weather"}))
}

#[test]
fn frames_round_trip_what_the_log_kept() {
    let params = json!({"name": "get_weather"});
    assert_eq!(
        wire_message(Frame::Request, Some(&json!(7)), "tools/call", &params),
        json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": params})
    );
    assert_eq!(
        wire_message(
            Frame::Notification,
            None,
            "notifications/initialized",
            &Value::Null
        ),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        "no id, and no params key when there were none"
    );
    assert_eq!(
        wire_message(
            Frame::Response,
            Some(&json!("a")),
            "tools/call",
            &json!({"ok": true})
        ),
        json!({"jsonrpc": "2.0", "id": "a", "result": {"ok": true}})
    );
    let error = json!({"code": -32601, "message": "no such tool"});
    assert_eq!(
        wire_message(Frame::Error, None, "tools/call", &error),
        json!({"jsonrpc": "2.0", "id": null, "error": error})
    );
}

#[test]
fn json_rpc_is_a_standalone_request() {
    assert_eq!(
        body(),
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {"name": "get_weather"},
        })
    );
}

#[test]
fn curl_writes_the_token_as_a_placeholder() {
    let headers = BTreeMap::from([("X-Tenant".to_owned(), "acme".to_owned())]);
    let auth = AuthRef::Bearer {
        keyring_id: "srv".to_owned(),
    };
    let text = curl(Curl {
        url: "https://api.example.com/mcp",
        headers: &headers,
        auth: &auth,
        body: &body(),
    });
    assert!(!text.contains("s3cret"), "{text}");
    assert!(
        text.contains("\"Authorization: Bearer $MCP_TOKEN\""),
        "{text}"
    );
    assert!(text.contains("-H 'Accept: application/json, text/event-stream'"));
    assert!(text.contains("-H 'X-Tenant: acme'"));
    assert!(text.contains(r#"-d '{"jsonrpc":"2.0","id":1,"method":"tools/call""#));
}

#[test]
fn an_oauth_server_gets_the_placeholder_too() {
    let auth = AuthRef::OAuth {
        keyring_id: "srv".to_owned(),
    };
    let text = curl(Curl {
        url: "https://api.example.com/mcp",
        headers: &BTreeMap::new(),
        auth: &auth,
        body: &body(),
    });
    assert!(text.contains("$MCP_TOKEN"), "{text}");
}

#[test]
fn no_authorization_header_without_auth() {
    let text = curl(Curl {
        url: "https://api.example.com/mcp",
        headers: &BTreeMap::new(),
        auth: &AuthRef::None,
        body: &body(),
    });
    assert!(!text.contains("Authorization"), "{text}");
}

#[test]
fn quotes_survive_the_shell() {
    let text = curl(Curl {
        url: "https://example.com/it's",
        headers: &BTreeMap::new(),
        auth: &AuthRef::None,
        body: &json!({"q": "it's"}),
    });
    assert!(text.contains(r"'https://example.com/it'\''s'"), "{text}");
    assert!(text.contains(r#"'{"q":"it'\''s"}'"#), "{text}");
}
