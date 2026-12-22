//! The sentence each failure is told in.

use std::collections::BTreeMap;

use super::*;

fn http(auth: AuthRef) -> ServerSpec {
    ServerSpec::Http {
        url: "http://127.0.0.1:9/mcp".into(),
        headers: BTreeMap::default(),
        auth,
    }
}

#[test]
fn credentials_that_could_not_be_had_are_not_an_unreachable_server() {
    let timed_out = Error::Credentials("authorization timed out after 300s".into());
    let oauth = http(AuthRef::OAuth {
        keyring_id: "k".into(),
    });
    assert_eq!(
        explain(&timed_out, Some(&oauth)),
        "The sign-in did not complete: authorization timed out after 300s."
    );
    let missing = Error::Credentials("no secret stored for `k`".into());
    let bearer = http(AuthRef::Bearer {
        keyring_id: "k".into(),
    });
    assert_eq!(
        explain(&missing, Some(&bearer)),
        "The credentials could not be read: no secret stored for `k`."
    );
}

#[test]
fn a_refused_token_names_the_setting() {
    let refused = Error::AuthRequired {
        challenge: Some("Bearer".into()),
    };
    let bearer = http(AuthRef::Bearer {
        keyring_id: "k".into(),
    });
    assert_eq!(
        explain(&refused, Some(&bearer)),
        "The server refused the token. Update it in the server settings."
    );
    let oauth = http(AuthRef::OAuth {
        keyring_id: "k".into(),
    });
    assert_eq!(
        explain(&refused, Some(&oauth)),
        "The server refused the login."
    );
    assert!(explain(&refused, None).starts_with("The server needs credentials"));
}

#[test]
fn a_transport_failure_names_the_address_without_type_paths() {
    let failed = Error::Transport(
        "Send message error Transport [mcp_core::transport::TracedTransport<mcp_core::transport::HttpTransport>] error: connection refused, when send initialize request".into(),
    );
    assert_eq!(
        explain(&failed, Some(&http(AuthRef::None))),
        "Could not reach the server at http://127.0.0.1:9/mcp: connection refused, when send initialize request."
    );
    let spawn = Error::Transport("failed to spawn `nope`: No such file or directory.".into());
    let stdio = ServerSpec::Stdio {
        command: "nope".into(),
        args: Vec::new(),
        env: BTreeMap::default(),
        cwd: None,
    };
    assert_eq!(
        explain(&spawn, Some(&stdio)),
        "The server process `nope` did not answer: failed to spawn `nope`: No such file or directory."
    );
}

#[test]
fn a_session_failure_reads_as_a_sentence_and_keeps_an_ipv6_host() {
    assert_eq!(
        detail("the server stopped answering: no reply to ping within 30s"),
        "The server stopped answering: no reply to ping within 30s."
    );
    let login = Error::Credentials(
        "oauth: OAuth metadata discovery failed for http://[::1]:8080/.well-known/x".into(),
    );
    assert_eq!(
        explain(&login, Some(&http(AuthRef::None))),
        "The credentials could not be read: oauth: OAuth metadata discovery failed for http://[::1]:8080/.well-known/x."
    );
}

#[test]
fn the_rest_read_as_sentences() {
    let server = Error::Server {
        code: -32601,
        message: "Method not found".into(),
        data: None,
    };
    assert_eq!(
        explain(&server, None),
        "Method not found (server error -32601)."
    );
    assert_eq!(
        explain(&Error::Timeout(std::time::Duration::from_secs(30)), None),
        "The server did not answer within 30s."
    );
    assert_eq!(explain(&Error::Closed, None), "The connection was closed.");
    assert_eq!(
        explain(
            &Error::Initialize("the server supports protocol 1, not 2".into()),
            None
        ),
        "The server did not complete the handshake: the server supports protocol 1, not 2."
    );
}
