//! Which log rows the text and kind filters show.

use super::*;
use crate::state::{Dir, LOG_PAYLOAD_LIMIT, LogFilter};

#[test]
fn visible_log_names_rows_without_copying_them() {
    let mut state = demo();
    let sink = EventSink::new(8);
    let request = sink.emit(EventKind::Request {
        direction: Direction::Outbound,
        id: json!(1),
        method: "tools/list".into(),
        params: None,
    });
    let note = sink.emit(EventKind::Notification {
        direction: Direction::Inbound,
        method: "notifications/message".into(),
        params: None,
    });
    let entry = &mut state.servers[0];
    entry.log.push(stderr_row("booting"));
    entry.log.push(log_row(&request).unwrap());
    entry
        .log
        .push(LogRow::session_break(time::OffsetDateTime::UNIX_EPOCH));
    entry.log.push(log_row(&note).unwrap());
    let shown = [
        (LogFilter::All, vec![0, 1, 2, 3]),
        (LogFilter::Requests, vec![1, 2]),
        (LogFilter::Notifications, vec![2, 3]),
        (LogFilter::Errors, vec![2]),
        (LogFilter::Stderr, vec![0, 2]),
    ];
    for (filter, rows) in shown {
        state.log_view.filter = filter;
        assert_eq!(state.visible_log(), rows, "{filter:?}");
    }
    state.selected_server = None;
    assert!(state.visible_log().is_empty());
}

/// Returns a response to `tools/call` carrying `result`.
fn result_row(result: Value) -> LogRow {
    let sink = EventSink::new(8);
    log_row(&sink.emit(EventKind::Response {
        direction: Direction::Inbound,
        id: json!(7),
        method: Some("tools/call".into()),
        result,
        elapsed: None,
    }))
    .unwrap()
}

#[test]
fn the_text_filter_shows_the_rows_with_the_text_in_them() {
    let mut state = demo();
    let entry = &mut state.servers[0];
    entry.log.push(stderr_row("Booting the weather server"));
    entry
        .log
        .push(result_row(json!({ "uri": "mock://text/Hello.txt" })));
    entry
        .log
        .push(LogRow::session_break(time::OffsetDateTime::UNIX_EPOCH));
    let mut agent = result_row(json!({ "ok": true }));
    agent.agent = Some("Desk Agent".into());
    entry.log.push(agent);
    let shown = [
        ("", vec![0, 1, 2, 3]),
        // In the payload, whatever the case on either side.
        ("HELLO.TXT", vec![1, 2]),
        ("booting the", vec![0, 2]),
        // In the method and in the agent's name.
        ("Tools/Call", vec![1, 2, 3]),
        ("desk ag", vec![2, 3]),
        // As typed, spaces and quotes included: one text, not words.
        ("\"uri\":\"mock", vec![1, 2]),
        ("server weather", vec![2]),
        ("nowhere", vec![2]),
    ];
    // A capital sigma is the same letter at the end of a word and inside
    // one, in the method as in the payload.
    let mut greek = result_row(json!({ "street": "ΟΔΟΣ" }));
    greek.method = "ΟΣΑ".into();
    assert!(greek.matches(&crate::find::lower("ΟΔΟΣ")));
    assert!(greek.matches(&crate::find::lower("ΟΣ")));
    assert!(greek.matches(&crate::find::lower("οσα")));
    for (query, rows) in shown {
        state.query_log(query.into());
        assert_eq!(state.visible_log(), rows, "{query:?}");
        let passing = rows.iter().filter(|&&index| index != 2).count();
        assert_eq!(state.log_counts(), (passing, 3), "{query:?}");
        assert_eq!(state.log_is_filtered(), !query.is_empty());
    }
    // With the kind filter, a row passes both or is hidden.
    state.query_log("o".into());
    state.log_view.filter = LogFilter::Stderr;
    assert_eq!(state.visible_log(), [0, 2]);
    assert_eq!(state.log_counts(), (1, 3));
}

#[test]
fn the_text_filter_follows_the_log_as_rows_come_and_go() {
    let mut state = demo();
    let other = state.add_demo_server("other", stdio("other"), Status::Off);
    state.query_log("needle".into());
    state.servers[0].log.push(stderr_row("a needle"));
    state.servers[0].log.push(stderr_row("hay"));
    assert_eq!(state.visible_log(), [0]);
    // Rows logged after the last frame are matched on the next.
    state.servers[0].log.push(stderr_row("another Needle"));
    assert_eq!(state.visible_log(), [0, 2]);
    assert_eq!(state.log_view.hits.borrow().hits, [true, false, true]);
    // The oldest row left: the hits are of the rows that stayed.
    state.servers[0].log.rows.remove(0);
    state.servers[0].log.push(stderr_row("hay again"));
    assert_eq!(state.visible_log(), [1]);
    assert_eq!(state.log_view.hits.borrow().hits, [false, true, false]);
    // Cleared, and filled again under ids that carry on.
    state.servers[0].log.clear();
    assert!(state.visible_log().is_empty());
    state.servers[0].log.push(stderr_row("needle once more"));
    assert_eq!(state.visible_log(), [0]);
    assert_eq!(state.log_counts(), (1, 1));
    // Another server's rows share ids and are matched for themselves.
    state.servers[other].log.push(stderr_row("hay"));
    state.servers[other].log.push(stderr_row("needle"));
    state.selected_server = Some(other);
    assert_eq!(state.visible_log(), [1]);
    // Another text is matched against every row again.
    state.query_log("hay".into());
    assert_eq!(state.visible_log(), [0]);
    // A row the hits do not hold is worked out, not taken as hidden.
    let mut stray = stderr_row("hay");
    stray.row_id = 99;
    let held = state
        .log_view
        .hits
        .borrow()
        .get(&state.servers[other].record.id, "hay", 99);
    assert_eq!(held, None);
    assert!(state.log_row_passes(&stray));
    stray = stderr_row("straw");
    stray.row_id = 99;
    assert!(!state.log_row_passes(&stray));
}

#[test]
fn the_text_filter_reads_a_string_as_text_and_a_cut_payload_by_its_head() {
    let line = stderr_row("panic: \"Bad\" input");
    assert_eq!(line.text(), "panic: \"Bad\" input");
    assert!(line.matches("\"bad\" input"), "not as escaped JSON");

    let big = result_row(json!({
        "content": [{ "type": "text", "text": "x".repeat(LOG_PAYLOAD_LIMIT * 2) }],
        "tail": "Needle",
    }));
    assert!(big.truncated.is_some());
    assert!(
        big.matches("{\"content\":[{\"type\""),
        "the head, unescaped"
    );
    assert!(big.text().starts_with("{\"content\""));
    assert!(!big.matches("needle"), "what was cut is not kept to match");
    assert!(big.search.len() <= LOG_PAYLOAD_LIMIT);

    let small = result_row(json!({ "Name": "Add" }));
    assert_eq!(small.text(), "{\"Name\":\"Add\"}");
    assert_eq!(small.search.as_ref(), "{\"name\":\"add\"}");
    let empty = LogRow::new(small.at, Dir::Note, "ping".into(), Value::Null, false);
    assert_eq!((empty.text().as_ref(), empty.search.as_ref()), ("", ""));
    assert!(empty.matches("pin") && !empty.matches("null"));
}

#[test]
fn another_text_filter_closes_the_open_rows() {
    let mut state = demo();
    state.servers[0].log.push(stderr_row("one"));
    state.log_view.expanded = [0].into();
    assert!(
        !state.query_log(String::new()),
        "the same text is no change"
    );
    assert_eq!(state.log_view.expanded, [0].into());
    assert!(state.query_log("One".into()));
    assert!(state.log_view.expanded.is_empty());
    assert_eq!((state.log_query(), state.log_needle()), ("One", "one"));
}
