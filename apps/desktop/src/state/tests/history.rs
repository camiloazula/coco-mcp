//! The calls of a server: listed, read late, filtered and deleted.

use super::*;
use crate::state::call_history::search_text;
use crate::state::size_and_time::listed_label;
use crate::state::{HistoryLoad, MAX_HISTORY, Mode, SEARCH_TEXT_LIMIT};

#[test]
fn the_history_filter_matches_a_calls_whole_content() {
    let mut state = demo();
    let server_id = state.servers[0].record.id.clone();
    let record = |id: &str, name: &str, args: Value, result: Option<Value>, error: Option<&str>| {
        CallRecord {
            id: id.into(),
            server_id: server_id.clone(),
            kind: mcp_store::CallKind::Tool,
            name: name.into(),
            args,
            result,
            status: if error.is_some() {
                mcp_store::CallStatus::Failed
            } else {
                mcp_store::CallStatus::Ok
            },
            error: error.map(str::to_owned),
            elapsed_ms: 1,
            at: time::OffsetDateTime::UNIX_EPOCH,
            agent: None,
        }
    };
    state.push_history(record(
        "c0",
        "get_weather",
        json!({"city": "Lisbon"}),
        Some(json!({"content": [{"type": "text", "text": "Cloudy, 19 °C"}]})),
        None,
    ));
    state.push_history(record(
        "c1",
        "get_weather",
        json!({"city": "Oslo"}),
        None,
        Some("timed out after 60 s"),
    ));
    state.listing.mode = Mode::History;
    let matching = |state: &mut AppState, needle: &str| {
        state.listing.filter = needle.into();
        state
            .items()
            .iter()
            .map(|i| i.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        matching(&mut state, "weather"),
        ["c1", "c0"],
        "the name still matches"
    );
    assert_eq!(
        matching(&mut state, "lisbon"),
        ["c0"],
        "an argument value, any case"
    );
    assert_eq!(
        matching(&mut state, "cloudy"),
        ["c0"],
        "text inside the result"
    );
    assert_eq!(
        matching(&mut state, "timed out"),
        ["c1"],
        "the error of a failed call"
    );
    assert_eq!(matching(&mut state, "failed"), ["c1"], "the outcome");
    assert!(matching(&mut state, "helsinki").is_empty());

    // Clearing the calls drops their text with them.
    state.servers[0].history.set(Vec::new());
    assert!(matching(&mut state, "").is_empty());
    assert!(state.servers[0].history.search_text.borrow().is_empty());
}

#[test]
fn deleting_one_call_leaves_the_others() {
    let mut state = demo();
    let server_id = state.servers[0].record.id.clone();
    for i in 0..3 {
        state.push_history(CallRecord {
            id: format!("c{i}"),
            server_id: server_id.clone(),
            kind: mcp_store::CallKind::Tool,
            name: format!("tool{i}"),
            args: json!({}),
            result: None,
            status: mcp_store::CallStatus::Ok,
            error: None,
            elapsed_ms: 1,
            at: time::OffsetDateTime::UNIX_EPOCH,
            agent: None,
        });
    }
    state.listing.mode = Mode::History;
    // Newest first: row 1 is c1.
    state.listing.selected = Some(1);
    assert_eq!(state.selected_call().unwrap().id, "c1");
    use gpui_kit::AppContext as _;
    let mut cx = gpui_kit::TestAppContext::single();
    let entity = cx.new(|_| state);
    entity.update(&mut cx, |state, cx| {
        state.delete_selected_call(cx);
        let ids: Vec<_> = state.servers[0]
            .history
            .calls()
            .iter()
            .map(|call| call.id.as_str())
            .collect();
        assert_eq!(ids, ["c2", "c0"]);
        assert_eq!(
            state.listing.selected, None,
            "the deleted call is no longer selected"
        );
        assert_eq!(state.count(Mode::History), Some(2));
        // Nothing selected: nothing to delete, nothing changes.
        state.delete_selected_call(cx);
        assert_eq!(state.servers[0].history.calls().len(), 2);
    });
}

#[test]
fn a_calls_search_text_is_bounded() {
    let big = "x".repeat(SEARCH_TEXT_LIMIT * 2);
    let call = CallRecord {
        id: "c".into(),
        server_id: "s".into(),
        kind: mcp_store::CallKind::Resource,
        name: "file:///big".into(),
        args: json!({}),
        result: Some(json!({"text": big})),
        status: mcp_store::CallStatus::Ok,
        error: None,
        elapsed_ms: 1,
        at: time::OffsetDateTime::UNIX_EPOCH,
        agent: None,
    };
    let text = search_text(&call);
    assert!(text.len() <= SEARCH_TEXT_LIMIT + 8, "{}", text.len());
    assert!(text.starts_with("resource\nfile:///big\nok\n"));
}

#[test]
fn history_mode_lists_calls_newest_first() {
    let mut state = demo();
    for (i, status) in [mcp_store::CallStatus::Ok, mcp_store::CallStatus::Failed]
        .into_iter()
        .enumerate()
    {
        state.push_history(CallRecord {
            id: format!("c{i}"),
            server_id: state.servers[0].record.id.clone(),
            kind: mcp_store::CallKind::Tool,
            name: format!("tool{i}"),
            args: json!({}),
            result: None,
            status,
            error: None,
            elapsed_ms: 1,
            at: time::OffsetDateTime::UNIX_EPOCH,
            agent: None,
        });
    }
    state.listing.mode = Mode::History;
    assert_eq!(state.count(Mode::History), Some(2));
    let items = state.items();
    assert_eq!(items[0].label, "tool1");
    assert!(items[0].failed);
    assert!(items[0].meta.is_some());
    state.listing.selected = Some(1);
    assert_eq!(state.selected_call().unwrap().name, "tool0");
    state.push_history(CallRecord {
        id: "c2".into(),
        server_id: state.servers[0].record.id.clone(),
        kind: mcp_store::CallKind::Tool,
        name: "tool2".into(),
        args: json!({}),
        result: None,
        status: mcp_store::CallStatus::Ok,
        error: None,
        elapsed_ms: 1,
        at: time::OffsetDateTime::UNIX_EPOCH,
        agent: None,
    });
    assert_eq!(state.listing.selected, Some(2), "selection follows the row");
    assert_eq!(state.selected_call().unwrap().name, "tool0");
    state.listing.filter = "tool0".into();
    assert_eq!(state.list_count(), "1/3");
}

#[test]
fn history_is_not_read_at_startup() {
    let store = Store::open_in_memory().unwrap();
    let policy = mcp_core::ServerRequestPolicy::default();
    let record = store
        .add_server("weather", &stdio("weather"), &policy)
        .unwrap();
    for name in ["first", "second", "third"] {
        store
            .record_call(mcp_store::NewCall {
                server_id: record.id.clone(),
                kind: mcp_store::CallKind::Tool,
                name: name.into(),
                args: json!({}),
                result: None,
                status: mcp_store::CallStatus::Ok,
                error: None,
                elapsed_ms: 1,
                agent: None,
            })
            .unwrap();
    }
    let mut state = AppState::new(None, Some(store.clone()));
    assert!(
        state.servers[0].history.calls().is_empty(),
        "no call is read before History is shown"
    );
    assert_eq!(state.servers[0].history.load(), HistoryLoad::Unread);
    state.servers[0].set_snapshot(demo().servers[0].snapshot().cloned());
    state.listing.mode = Mode::History;
    assert_eq!(state.count(Mode::History), None, "no number while unread");
    assert!(state.history_reading());
    assert_eq!(state.list_count(), "", "nor in the filter row");

    // A call recorded this session while the stored ones are read, and
    // selected.
    state.push_history(CallRecord {
        id: "session".into(),
        server_id: record.id.clone(),
        kind: mcp_store::CallKind::Tool,
        name: "session".into(),
        args: json!({}),
        result: None,
        status: mcp_store::CallStatus::Ok,
        error: None,
        elapsed_ms: 1,
        at: time::OffsetDateTime::UNIX_EPOCH,
        agent: None,
    });
    state.listing.selected = Some(0);
    let stored = store.list_calls(Some(&record.id), MAX_HISTORY).unwrap();
    state.finish_history_load("deleted meanwhile", Ok(Vec::new()));
    state.finish_history_load(&record.id, Ok(stored.clone()));

    assert_eq!(state.servers[0].history.load(), HistoryLoad::Read);
    assert!(!state.history_reading());
    let mut expected: Vec<_> = stored.iter().map(|call| call.id.as_str()).collect();
    expected.push("session");
    let listed: Vec<_> = state.items().iter().map(|i| i.name.clone()).collect();
    assert_eq!(listed, expected, "newest first, the session's call kept");
    assert_eq!(state.count(Mode::History), Some(4));
    assert_eq!(state.list_count(), "4/4");
    assert_eq!(
        state.selected_name().as_deref(),
        Some("session"),
        "the selection follows its row"
    );
    // A stored call whose answer is filed after the read is not listed twice.
    state.push_history(stored[0].clone());
    assert_eq!(state.count(Mode::History), Some(4));

    // A read that fails is reported and not tried again.
    state.servers[0].history.load = HistoryLoad::Loading;
    state.finish_history_load(&record.id, Err(mcp_store::Error::Poisoned.into()));
    assert_eq!(state.servers[0].history.load(), HistoryLoad::Read);
    assert_eq!(state.count(Mode::History), Some(4), "what was listed stays");
    assert_eq!(
        state.persistence,
        Persistence::Failed("history of `weather` could not be read: store lock poisoned".into())
    );
}

#[test]
fn history_rows_date_calls_from_another_day() {
    use time::macros::datetime;
    let now = datetime!(2026-09-13 10:00 UTC);
    assert_eq!(
        listed_label(datetime!(2026-09-13 09:05:01.250 UTC), now),
        "09:05:01.250"
    );
    assert_eq!(
        listed_label(datetime!(2026-09-12 22:41:02 UTC), now),
        "Sep 12 22:41"
    );
    assert_eq!(
        listed_label(datetime!(2025-12-31 23:59 UTC), now),
        "2025-12-31 23:59"
    );
}
