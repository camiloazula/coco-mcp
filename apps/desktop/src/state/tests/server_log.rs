//! The rows events leave in a server's log, and which are dropped first.

use super::*;
use crate::state::Gone;
use crate::state::connection::Applied;
use crate::state::server_log::MAX_LOG_ROWS;
use crate::state::{
    Dir, Incoming, LOG_BYTE_BUDGET, LOG_PAYLOAD_LIMIT, LogFilter, incoming, size_label,
};

#[test]
fn log_rows_from_events() {
    let sink = EventSink::new(8);
    let event = sink.emit(EventKind::Request {
        direction: Direction::Outbound,
        id: json!(1),
        method: "tools/list".into(),
        params: Some(json!({})),
    });
    let row = log_row(&event).unwrap();
    assert_eq!(row.dir, Dir::Out);
    assert_eq!(row.method, "tools/list");
    assert_eq!(row.body, "{}");
    assert_eq!(row.size, "2 B");
    assert_eq!(row.time.len(), 12);
    assert!(!row.session_break, "a wire row is not a separator");
    let skipped = sink.emit(EventKind::ListChanged(ListKind::Tools));
    assert!(log_row(&skipped).is_none());
    assert_eq!(size_label(2150), "2.1 KB");
}

#[test]
fn repeated_lists_share_storage_but_keep_ids_and_key_order() {
    use std::sync::Arc;

    let mut state = demo();
    let log = &mut state.servers[0].log;
    let at = time::OffsetDateTime::UNIX_EPOCH;
    for (id, payload) in [
        (1, json!({"tools": [], "nextCursor": "a"})),
        (2, json!({"tools": [], "nextCursor": "a"})),
        (3, json!({"nextCursor": "a", "tools": []})),
        (4, json!({"tools": [], "nextCursor": "b"})),
    ] {
        log.start_session(at);
        let mut row = LogRow::new(at, Dir::In, "tools/list".into(), payload, false);
        row.frame = Some(mcp_exchange::Frame::Response);
        row.id = Some(json!(id));
        log.push(row);
    }
    let rows = log.rows();
    assert_eq!(rows.len(), 7);
    assert!(Arc::ptr_eq(&rows[0].payload, &rows[2].payload));
    assert!(Arc::ptr_eq(&rows[0].search, &rows[2].search));
    assert_eq!(rows[2].message().unwrap()["id"], 2);
    assert!(!Arc::ptr_eq(&rows[0].payload, &rows[4].payload));
    assert!(!Arc::ptr_eq(&rows[0].payload, &rows[6].payload));
    let reply = Arc::downgrade(&rows[0].payload);
    log.clear();
    assert!(reply.upgrade().is_none());
}

#[test]
fn a_session_break_is_a_note_every_filter_shows() {
    let row = LogRow::session_break(time::OffsetDateTime::UNIX_EPOCH);
    assert_eq!(row.dir, Dir::Note);
    assert_eq!(row.method, "session");
    assert!(!row.is_error);
    assert!(row.message().is_none(), "it was never on the wire");
    for filter in LogFilter::ALL {
        assert!(filter.accepts(&row), "{filter:?} hides the separator");
    }
}

#[test]
fn a_new_session_keeps_the_rows_of_the_last() {
    let mut state = demo();
    let entry = &mut state.servers[0];
    let at = time::OffsetDateTime::UNIX_EPOCH;
    entry.log.start_session(at);
    assert!(entry.log.rows().is_empty(), "nothing to separate from");
    entry.log.push(stderr_row("unknown argument `--bogus`"));
    entry.log.start_session(at);
    entry.log.start_session(at);
    assert_eq!(
        entry.log.rows().len(),
        2,
        "one separator per session that logged"
    );
    assert_eq!(entry.log.rows()[0].body, "unknown argument `--bogus`");
    assert!(entry.log.rows()[1].session_break);
    entry.log.push(stderr_row("again"));
    entry.log.start_session(at);
    assert_eq!(entry.log.rows().len(), 4);
    assert!(entry.log.rows()[3].session_break);
}

#[test]
fn the_log_cap_drops_the_oldest_rows_first() {
    let mut state = demo();
    let entry = &mut state.servers[0];
    let row = stderr_row("");
    for i in 0..MAX_LOG_ROWS {
        let mut row = row.clone();
        row.body = i.to_string();
        entry.log.push(row);
    }
    assert_eq!(entry.log.first_id(), 0);
    assert_eq!(entry.log.start_session(time::OffsetDateTime::UNIX_EPOCH), 1);
    assert_eq!(entry.log.rows().len(), MAX_LOG_ROWS);
    assert_eq!(entry.log.rows()[0].body, "1", "the oldest row made room");
    assert_eq!(entry.log.rows()[0].row_id, 1, "ids do not shift");
    assert_eq!(entry.log.first_id(), 1);
    assert!(entry.log.rows()[MAX_LOG_ROWS - 1].session_break);
}

#[test]
fn a_row_is_found_by_its_id_on_its_own_server_while_kept() {
    let mut state = demo();
    let other = state.add_demo_server("other", stdio("other"), Status::Off);
    for entry in &mut state.servers {
        entry.log.push(stderr_row("first"));
        entry.log.push(stderr_row("second"));
    }
    let id = state.servers[0].record.id.clone();
    state.servers[0].log.clear();
    state.servers[0].log.push(stderr_row("third"));
    let (row, spec) = state.log_row_by_id(&id, 2).unwrap();
    assert_eq!((row.body.as_str(), spec), ("third", &stdio("weather")));
    assert!(state.log_row_by_id(&id, 1).is_none(), "cleared");
    assert!(state.log_row_by_id(&id, 3).is_none(), "not logged yet");
    let other_id = state.servers[other].record.id.clone();
    let (row, _) = state.log_row_by_id(&other_id, 1).unwrap();
    assert_eq!(row.body, "second", "ids are per server");
    assert!(state.log_row_by_id("gone", 0).is_none());
}

#[test]
fn a_payload_over_the_limit_keeps_its_head_and_its_size() {
    let sink = EventSink::new(8);
    let result = json!({"content": [{"type": "text", "text": "x".repeat(LOG_PAYLOAD_LIMIT * 2)}]});
    let total = result.to_string().len();
    let event = sink.emit(EventKind::Response {
        direction: Direction::Inbound,
        id: json!(7),
        method: Some("tools/call".into()),
        result,
        elapsed: None,
    });
    let row = log_row(&event).unwrap();
    assert_eq!(row.truncated, Some(total));
    assert_eq!(
        row.size,
        size_label(total),
        "the size column is the original"
    );
    let prefix = format!("truncated {} · {{\"content\"", size_label(total));
    assert!(row.body.starts_with(&prefix), "{}", row.body);
    assert!(row.body.chars().count() < 250, "the body is still one line");
    assert_eq!(row.payload["originalBytes"], total);
    assert_eq!(
        row.payload["truncated"],
        format!("{} payload, first 64.0 KB kept", size_label(total))
    );
    let head = row.payload["head"].as_str().unwrap();
    assert_eq!(head.len(), LOG_PAYLOAD_LIMIT);
    assert!(head.starts_with("{\"content\":[{\"type\":\"text\""));
    assert!(row.bytes < LOG_PAYLOAD_LIMIT + 1024, "{}", row.bytes);
    let message = row.message().unwrap();
    assert_eq!(message["id"], json!(7), "the frame is still the frame");
    assert_eq!(message["result"]["originalBytes"], total);

    let small = stderr_row("ok");
    assert_eq!(
        (small.truncated, small.payload.as_ref()),
        (None, &json!("ok"))
    );
    assert_eq!(small.bytes, "\"ok\"".len() + "ok".len() + "stderr".len());
}

#[test]
fn the_log_byte_budget_drops_the_oldest_rows() {
    let mut state = demo();
    let entry = &mut state.servers[0];
    let big = stderr_row(&"x".repeat(60 * 1024));
    assert!(big.truncated.is_none() && big.bytes > 60 * 1024);
    let fits = LOG_BYTE_BUDGET / big.bytes;
    let mut dropped = 0;
    for i in 0..fits + 10 {
        let mut row = big.clone();
        row.time = i.to_string();
        dropped += entry.log.push(row);
        assert!(entry.log.bytes <= LOG_BYTE_BUDGET, "row {i}");
    }
    assert_eq!(dropped, 10);
    assert_eq!(entry.log.rows().len(), fits);
    assert!(
        fits < MAX_LOG_ROWS,
        "the budget, not the row cap, dropped them"
    );
    assert_eq!(entry.log.first_id(), 10);
    assert_eq!(entry.log.bytes, fits * big.bytes);
    assert_eq!(entry.log.rows()[0].time, "10", "the oldest went first");
    let newest = (fits + 9).to_string();
    assert_eq!(
        entry.log.rows().last().unwrap().time,
        newest,
        "the newest stays"
    );
    entry.log.clear();
    assert_eq!(
        (entry.log.bytes, entry.log.first_id()),
        (0, fits as u64 + 10)
    );
    entry.log.push(stderr_row("after"));
    assert_eq!(entry.log.bytes, entry.log.rows()[0].bytes);
}

#[test]
fn an_event_splits_into_its_row_and_its_change() {
    let sink = EventSink::new(8);
    let failed = incoming(sink.emit(EventKind::StateChange {
        state: ConnectionState::Failed,
        detail: Some("exit status 2".into()),
    }));
    assert_eq!(
        failed.change,
        Some((ConnectionState::Failed, Some("exit status 2".into())))
    );
    assert!(failed.request.is_none());
    let row = failed.row.unwrap();
    assert_eq!((row.method.as_str(), row.is_error), ("failed", true));

    let stderr = incoming(sink.emit(EventKind::Stderr {
        line: "listening".into(),
    }));
    assert!(stderr.change.is_none() && stderr.request.is_none());
    assert_eq!(stderr.row.unwrap().body, "listening");

    let skipped = incoming(sink.emit(EventKind::ListChanged(ListKind::Tools)));
    assert!(skipped.row.is_none() && skipped.change.is_none() && skipped.request.is_none());
}

#[test]
fn a_moved_payload_makes_the_same_row_as_a_borrowed_one() {
    let sink = EventSink::new(8);
    let big = json!({"blob": "x".repeat(LOG_PAYLOAD_LIMIT * 2)});
    let events = [
        EventKind::Request {
            direction: Direction::Outbound,
            id: json!(1),
            method: "tools/call".into(),
            params: Some(big.clone()),
        },
        EventKind::Response {
            direction: Direction::Inbound,
            id: json!(1),
            method: None,
            result: big,
            elapsed: None,
        },
        EventKind::Error {
            direction: Direction::Inbound,
            id: None,
            method: Some("tools/call".into()),
            code: -32602,
            message: "bad".into(),
            data: None,
            elapsed: None,
        },
        EventKind::Notification {
            direction: Direction::Inbound,
            method: "notifications/progress".into(),
            params: None,
        },
    ];
    for kind in events {
        let event = sink.emit(kind);
        let borrowed = log_row(&event).unwrap();
        let moved = incoming(event).row.unwrap();
        assert_eq!(
            (&moved.method, &moved.body, &moved.payload, moved.truncated),
            (
                &borrowed.method,
                &borrowed.body,
                &borrowed.payload,
                borrowed.truncated
            )
        );
        assert_eq!(
            (moved.frame, &moved.id, moved.is_error, moved.bytes),
            (
                borrowed.frame,
                &borrowed.id,
                borrowed.is_error,
                borrowed.bytes
            )
        );
    }
}

#[test]
fn the_expanded_log_row_keeps_its_id_until_its_row_leaves() {
    let mut state = demo();
    let id = state.servers[0].record.id.clone();
    let row = stderr_row("");
    for i in 0..MAX_LOG_ROWS {
        let mut row = row.clone();
        row.body = i.to_string();
        assert_eq!(state.append_log(0, row), None, "under the cap");
    }
    let ids: Vec<u64> = state.servers[0]
        .log
        .rows()
        .iter()
        .map(|row| row.row_id)
        .collect();
    assert_eq!(ids, (0..MAX_LOG_ROWS as u64).collect::<Vec<_>>());
    state.log_view.expanded = [10].into();
    assert_eq!(state.append_log(0, stderr_row("newest")), Some(1));
    assert_eq!(
        state.log_view.expanded,
        [10].into(),
        "an older row left, not this one"
    );
    assert_eq!(
        state.servers[0].log.rows()[9].row_id,
        10,
        "a new index, the same id"
    );
    assert_eq!(state.log_row_by_id(&id, 10).unwrap().0.body, "10");

    state.log_view.expanded = [1, 10].into();
    assert_eq!(state.append_log(0, stderr_row("newer")), Some(2));
    assert_eq!(
        state.log_view.expanded,
        [10].into(),
        "the row that left is forgotten, the other stays open"
    );

    // Clear empties the log, and ids carry on rather than start again.
    let next = state.servers[0].log.next_id();
    assert_eq!(next, MAX_LOG_ROWS as u64 + 2);
    state.servers[0].log.clear();
    assert_eq!(state.servers[0].log.first_id(), next);
    state.append_log(0, stderr_row("after"));
    assert_eq!(state.servers[0].log.rows()[0].row_id, next);

    // Another server's log does not touch the selected one's expanded row,
    // even once that server's ids have passed it.
    let other = state.add_demo_server("other", stdio("other"), Status::Off);
    state.log_view.expanded = [next].into();
    let row = stderr_row("other");
    for _ in 0..=(usize::try_from(next).unwrap() + MAX_LOG_ROWS) {
        state.append_log(other, row.clone());
    }
    assert!(state.servers[other].log.first_id() > next);
    assert_eq!(state.log_view.expanded, [next].into());
}

#[test]
fn a_burst_of_events_is_one_change() {
    let mut state = demo();
    let id = state.servers[0].record.id.clone();
    let sink = EventSink::new(64);
    let lines = |range: std::ops::Range<usize>| -> Vec<Incoming> {
        range
            .map(|i| {
                incoming(sink.emit(EventKind::Stderr {
                    line: format!("line {i}"),
                }))
            })
            .collect()
    };
    let applied = state.apply_events(&id, 0, lines(0..50));
    assert_eq!(
        applied,
        Applied {
            changed: true,
            rows_left_before: None,
            ..Applied::default()
        }
    );
    assert_eq!(state.servers[0].log.rows().len(), 50);
    assert_eq!(
        state.servers[0].log.rows()[49].body,
        "line 49",
        "in arrival order"
    );

    // A replaced connection, or a deleted server, files nothing.
    assert_eq!(state.apply_events(&id, 1, lines(0..50)), Applied::default());
    assert_eq!(
        state.apply_events("gone", 0, lines(0..50)),
        Applied::default()
    );
    assert_eq!(state.servers[0].log.rows().len(), 50);

    // A state change and the rows behind it apply in order.
    let mut batch = vec![incoming(sink.emit(EventKind::StateChange {
        state: ConnectionState::Failed,
        detail: Some("exit status 1".into()),
    }))];
    batch.extend(lines(50..52));
    assert!(state.apply_events(&id, 0, batch).changed);
    assert_eq!(
        state.servers[0].status,
        Status::Error("Exit status 1.".into())
    );
    let methods: Vec<&str> = state.servers[0].log.rows()[50..]
        .iter()
        .map(|row| row.method.as_str())
        .collect();
    assert_eq!(methods, ["failed", "stderr", "stderr"]);

    // Rows a batch pushes past the cap are reported once, and close the
    // expanded row when it was one of them.
    state.log_view.expanded = [1].into();
    let applied = state.apply_events(&id, 0, lines(0..MAX_LOG_ROWS));
    assert_eq!(state.servers[0].log.first_id(), 53, "53 rows made room");
    assert_eq!(applied.rows_left_before, Some(53));
    assert!(state.log_view.expanded.is_empty());
}

#[test]
fn rows_a_burst_pushes_out_are_announced_to_the_views() {
    use gpui_kit::AppContext as _;

    let mut cx = gpui::TestAppContext::single();
    let state = cx.new(|_| demo());
    let id = cx.read(|cx| state.read(cx).servers[0].record.id.clone());
    let seen = Rc::new(RefCell::new(Vec::new()));
    let heard = seen.clone();
    let _listening = cx.update(|cx| {
        cx.subscribe(&state, move |_, gone: &Gone, _| {
            heard.borrow_mut().push(gone.clone());
        })
    });
    let sink = EventSink::new(64);
    let lines = |count: usize| -> Vec<Incoming> {
        (0..count)
            .map(|i| {
                incoming(sink.emit(EventKind::Stderr {
                    line: format!("line {i}"),
                }))
            })
            .collect()
    };

    state.update(&mut cx, |state, cx| {
        state.push_events(&id, 0, lines(10), cx);
    });
    assert!(seen.borrow().is_empty(), "no row left under the cap");

    state.update(&mut cx, |state, cx| {
        state.push_events(&id, 0, lines(MAX_LOG_ROWS), cx);
    });
    assert_eq!(
        *seen.borrow(),
        [Gone::LogRows {
            server_id: id,
            before: 10,
        }],
        "one announcement for the whole batch"
    );
}

#[test]
fn a_separator_that_pushes_rows_out_names_them() {
    let mut state = AppState::new(None, None);
    let index = state.add_demo_server("s", stdio("s"), Status::Off);
    for i in 0..MAX_LOG_ROWS {
        state.servers[index]
            .log
            .push(stderr_row(&format!("line {i}")));
    }
    let id = state.servers[index].record.id.clone();
    assert_eq!(
        state.open_session_log(index),
        Some(Gone::LogRows {
            server_id: id,
            before: 1
        })
    );
    let log = state.servers[index].log.rows();
    assert_eq!(log.len(), MAX_LOG_ROWS);
    assert!(log.last().is_some_and(|row| row.session_break));
    assert_eq!(
        state.open_session_log(index),
        None,
        "a session that logged nothing adds no second separator"
    );
}
