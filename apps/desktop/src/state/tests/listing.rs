//! The middle list: its rows, their names and its filter.

use super::*;
use crate::state::Mode;
use crate::state::preferences::DISPLAY_NAMES_SETTING;

#[test]
fn a_list_that_failed_is_named_where_it_is_missing() {
    let mut state = demo();
    let mut snapshot = state.servers[0].snapshot().unwrap().clone();
    snapshot.list_failures.push(ListFailure {
        method: "resources/templates/list".into(),
        error: "request timed out after 60s".into(),
    });
    state.servers[0].set_snapshot(Some(snapshot));
    assert_eq!(
        state.status_text(false),
        "weather · Connected · resources/templates/list failed · Last call 142 ms"
    );
    let failures = state.list_failures(Mode::Resources);
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].error, "request timed out after 60s");
    for mode in [Mode::Tools, Mode::Prompts, Mode::History] {
        assert!(state.list_failures(mode).is_empty(), "{mode:?}");
    }
    assert_eq!(Mode::History.list_methods(), &[] as &[&str]);
}

#[test]
fn filter_and_selection() {
    let mut state = demo();
    assert_eq!(state.list_count(), "3/3");
    state.listing.filter = "get".into();
    assert_eq!(state.list_count(), "2/3");
    state.listing.selected = Some(1);
    assert_eq!(state.selected_name().as_deref(), Some("get_forecast"));
    assert!(state.selected_tool().is_some());
    state.listing.mode = Mode::Resources;
    assert_eq!(state.count(Mode::Resources), Some(2));
    state.listing.filter.clear();
    state.listing.selected = Some(1);
    assert!(state.selected_template().is_some());
}

#[test]
fn lists_show_identifiers_or_display_names() {
    let mut state = demo();
    let mut snapshot = state.servers[0].snapshot().unwrap().clone();
    snapshot.tools[0].title = Some("Current weather".into());
    snapshot.tools[1].annotations = Some(json!({"title": "Forecast"}));
    snapshot.resources[0].title = Some("Weather stations".into());
    state.servers[0].set_snapshot(Some(snapshot));
    let labels = |state: &AppState| -> Vec<String> {
        state.items().iter().map(|i| i.label.clone()).collect()
    };

    assert!(!state.preferences.display_names, "identifiers by default");
    assert_eq!(
        labels(&state),
        ["get_weather", "get_forecast", "search_city"]
    );
    state.listing.mode = Mode::Resources;
    assert_eq!(
        labels(&state),
        ["weather://stations", "weather://city/{name}"]
    );

    state.listing.mode = Mode::Tools;
    state.listing.selected = Some(1);
    state.preferences.display_names = true;
    assert_eq!(
        labels(&state),
        ["Current weather", "Forecast", "search_city"]
    );
    assert_eq!(
        state.selected_name().as_deref(),
        Some("get_forecast"),
        "the selection stays on the same item"
    );
    state.listing.mode = Mode::Resources;
    assert_eq!(
        labels(&state),
        ["Weather stations", "city"],
        "the name, not the URI"
    );

    // The filter finds the same rows by any of their names, either way.
    for display_names in [false, true] {
        state.preferences.display_names = display_names;
        for (needle, count) in [("stations", "1/2"), ("weather st", "1/2"), ("city", "1/2")] {
            state.listing.filter = needle.into();
            assert_eq!(state.list_count(), count, "{needle} ({display_names})");
        }
        state.listing.mode = Mode::Tools;
        state.listing.filter = "forecast".into();
        assert_eq!(state.list_count(), "1/3");
        state.listing.filter = "current".into();
        assert_eq!(state.list_count(), "1/3");
        state.listing.mode = Mode::Resources;
    }
}

#[test]
fn the_display_names_choice_is_read_back() {
    let store = Store::open_in_memory().unwrap();
    assert!(
        !AppState::new(None, Some(store.clone()))
            .preferences
            .display_names
    );
    store.set_setting(DISPLAY_NAMES_SETTING, &true).unwrap();
    assert!(AppState::new(None, Some(store)).preferences.display_names);
}

#[test]
fn a_filter_reads_a_capital_sigma_the_same_anywhere_in_a_word() {
    let mut state = demo();
    let mut snapshot = state.servers[0].snapshot().unwrap().clone();
    snapshot.tools[0].name = "ΟΔΟΣΑ".into();
    snapshot.tools[1].title = Some("ΟΔΟΣΑ".into());
    state.servers[0].set_snapshot(Some(snapshot));
    let server_id = state.servers[0].record.id.clone();
    state.push_history(CallRecord {
        id: "c0".into(),
        server_id,
        kind: mcp_store::CallKind::Tool,
        name: "ΟΔΟΣΑ".into(),
        args: json!({}),
        result: None,
        status: mcp_store::CallStatus::Ok,
        error: None,
        elapsed_ms: 1,
        at: time::OffsetDateTime::UNIX_EPOCH,
        agent: None,
    });
    // A sigma that ends the needle is inside the word it looks for.
    state.listing.filter = "ΟΣ".into();
    assert_eq!(state.list_count(), "2/3", "by the name and by the title");
    state.listing.mode = Mode::History;
    assert_eq!(state.list_count(), "1/1", "by the text of a call");
}

#[test]
fn the_item_list_is_built_once_until_its_inputs_change() {
    let mut state = demo();
    let first = state.items();
    assert!(
        Rc::ptr_eq(&first, &state.items()),
        "a second read shares it"
    );
    assert_eq!(state.list_count(), "3/3");
    assert!(Rc::ptr_eq(&first, &state.items()), "so does the count");

    state.listing.filter = "get".into();
    let filtered = state.items();
    assert!(!Rc::ptr_eq(&first, &filtered), "the filter rebuilds");
    assert_eq!(filtered.len(), 2);

    let mut snapshot = state.servers[0].snapshot().unwrap().clone();
    snapshot.tools.retain(|tool| &*tool.name != "get_forecast");
    state.servers[0].set_snapshot(Some(snapshot));
    let rebuilt = state.items();
    assert!(!Rc::ptr_eq(&filtered, &rebuilt), "a new snapshot rebuilds");
    assert_eq!(rebuilt.len(), 1);

    let server_id = state.servers[0].record.id.clone();
    let call = |id: &str| CallRecord {
        id: id.into(),
        server_id: server_id.clone(),
        kind: mcp_store::CallKind::Tool,
        name: id.into(),
        args: json!({}),
        result: None,
        status: mcp_store::CallStatus::Ok,
        error: None,
        elapsed_ms: 1,
        at: time::OffsetDateTime::UNIX_EPOCH,
        agent: None,
    };
    state.listing.filter.clear();
    state.listing.mode = Mode::History;
    state.push_history(call("c0"));
    state.push_history(call("c1"));
    state.listing.selected = Some(1);
    let history = state.items();
    assert_eq!(history.len(), 2);
    state.push_history(call("c2"));
    assert!(!Rc::ptr_eq(&history, &state.items()), "a call rebuilds");
    assert_eq!(state.selected_name().as_deref(), Some("c0"));

    let spec = ServerSpec::Stdio {
        command: "files".into(),
        args: vec![],
        env: BTreeMap::default(),
        cwd: None,
    };
    let listed = state.items();
    state.selected_server = Some(state.add_demo_server("files", spec, Status::Off));
    let other = state.items();
    assert!(!Rc::ptr_eq(&listed, &other), "another server rebuilds");
    assert!(other.is_empty());
}
