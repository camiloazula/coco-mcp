//! What the request reads out of GitHub's answers.

use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const BODY: &str = r#"{
        "tag_name": "v0.5.0",
        "html_url": "https://github.com/camiloazula/coco-mcp/releases/tag/v0.5.0",
        "published_at": "2026-10-10T12:00:00Z",
        "draft": false,
        "prerelease": false,
        "assets": []
    }"#;

/// Answers each connection with the next of `responses`.
///
/// The handle gives back the requests as they came.
async fn serve(responses: Vec<String>) -> (String, tokio::task::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/latest", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let mut seen = Vec::new();
        for response in responses {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0; 8192];
            let n = socket.read(&mut buf).await.unwrap();
            seen.push(String::from_utf8_lossy(&buf[..n]).into_owned());
            socket.write_all(response.as_bytes()).await.unwrap();
            socket.shutdown().await.unwrap();
        }
        seen
    });
    (url, task)
}

fn ok(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\netag: \"abc\"\r\n\
         content-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn status(line: &str) -> String {
    format!("HTTP/1.1 {line}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
}

/// Returns a state file in a directory of the test's own.
///
/// Tests run in parallel, and each removes its directory when done.
fn temp_state(test: &str) -> std::path::PathBuf {
    std::env::temp_dir()
        .join(format!("coco-update-{test}-{}", std::process::id()))
        .join("update.json")
}

#[tokio::test]
async fn an_answer_is_recorded_and_its_etag_sent_back() {
    let (url, server) = serve(vec![ok(BODY), status("304 Not Modified")]).await;
    let path = temp_state("answer");
    let client = client("0.4.0").unwrap();

    let state = check(&client, &url, &path).await.unwrap();
    let latest = state.latest.clone().unwrap();
    assert_eq!(latest.version, "0.5.0");
    assert_eq!(latest.published_at, 1_791_633_600);
    assert_eq!(state.etag.as_deref(), Some("\"abc\""));
    assert!(state.checked_at.is_some());

    let again = check(&client, &url, &path).await.unwrap();
    assert_eq!(again.latest, Some(latest), "a 304 keeps the release");

    let requests = server.await.unwrap();
    let first = requests[0].to_ascii_lowercase();
    assert!(first.contains("user-agent: coco-mcp/0.4.0"), "{first}");
    assert!(!first.contains("if-none-match"), "{first}");
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("if-none-match: \"abc\""),
        "{}",
        requests[1]
    );
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[tokio::test]
async fn a_failed_check_counts_as_made_and_keeps_what_was_known() {
    let (url, server) = serve(vec![ok(BODY), status("403 Forbidden")]).await;
    let path = temp_state("failed");
    let client = client("0.4.0").unwrap();
    check(&client, &url, &path).await.unwrap();

    let error = check(&client, &url, &path).await.unwrap_err();
    assert!(
        matches!(error, Error::Status(StatusCode::FORBIDDEN)),
        "{error}"
    );
    let state = State::load(&path);
    assert_eq!(state.latest.as_ref().unwrap().version, "0.5.0");
    assert!(!state.due(crate::now()), "not asked again today");
    server.await.unwrap();
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[tokio::test]
async fn an_answer_with_no_stable_release_sends_no_etag_next_time() {
    let prerelease = BODY.replace("\"prerelease\": false", "\"prerelease\": true");
    let (url, server) = serve(vec![ok(&prerelease), ok(BODY)]).await;
    let path = temp_state("no-stable");
    let client = client("0.4.0").unwrap();
    let first = check(&client, &url, &path).await.unwrap();
    assert_eq!(first.latest, None);
    let second = check(&client, &url, &path).await.unwrap();
    assert_eq!(second.latest.unwrap().version, "0.5.0");
    let requests = server.await.unwrap();
    assert!(
        !requests[1].to_ascii_lowercase().contains("if-none-match"),
        "{}",
        requests[1]
    );
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn drafts_prereleases_and_odd_tags_are_not_releases() {
    let answer = |tag: &str, prerelease: bool| Answer {
        tag_name: tag.into(),
        html_url: String::new(),
        published_at: Some("2026-10-10T12:00:00Z".into()),
        draft: false,
        prerelease,
    };
    assert_eq!(release(answer("v0.6.0-rc.1", true)).unwrap(), None);
    assert!(release(answer("nightly", false)).is_err());
    assert_eq!(
        release(answer("0.5.0", false)).unwrap().unwrap().version,
        "0.5.0",
        "a tag without the v"
    );
}
