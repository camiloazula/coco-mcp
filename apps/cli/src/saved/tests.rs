//! The names live servers are saved under, and the way back from each.

use std::collections::BTreeMap;

use super::*;

fn stdio(args: &[&str]) -> ServerSpec {
    ServerSpec::Stdio {
        command: "srv".into(),
        args: args.iter().map(|word| (*word).to_owned()).collect(),
        env: BTreeMap::default(),
        cwd: None,
    }
}

const LEGACY: ProtocolMode = ProtocolMode::Legacy;

#[test]
fn a_server_saved_under_its_words_joined_by_spaces_is_kept() {
    let store = Store::open_in_memory().unwrap();
    let policy = ServerRequestPolicy::default();
    let port = stdio(&["--port=3000"]);
    assert_eq!(port.label(), "srv '--port=3000'");
    let kept = store.add_server("srv --port=3000", &port, &policy).unwrap();
    assert_eq!(server_for(&store, &port, LEGACY).unwrap(), kept);

    let split = store
        .add_server("srv a b", &stdio(&["a", "b"]), &policy)
        .unwrap();
    let spaced = server_for(&store, &stdio(&["a b"]), LEGACY).unwrap();
    assert_ne!(spaced.id, split.id, "other words, other server");
    assert_eq!(spaced.name, "srv 'a b'");
    assert_eq!(
        server_for(&store, &stdio(&["a b"]), LEGACY).unwrap(),
        spaced
    );
    assert_eq!(
        server_for(&store, &stdio(&["a", "b"]), LEGACY).unwrap(),
        split
    );
    assert_eq!(store.list_servers().unwrap().len(), 3);
}

#[test]
fn a_server_is_found_by_any_spelling_of_its_command_line() {
    let store = Store::open_in_memory().unwrap();
    let saved = server_for(&store, &stdio(&["--port=3000"]), LEGACY).unwrap();
    assert_eq!(saved.name, "srv '--port=3000'");
    for name in [
        "srv '--port=3000'",
        "srv --port=3000",
        r#"srv "--port=3000""#,
        r"srv --port\=3000",
    ] {
        assert_eq!(find(&store, name).unwrap(), saved, "{name}");
    }
    for name in ["srv --port=3001", "srv", "srv 'unclosed", ""] {
        let err = find(&store, name).unwrap_err();
        assert_eq!(err.to_string(), format!("no server named `{name}`"));
    }
}

#[test]
fn of_several_servers_for_one_command_line_only_the_label_is_chosen() {
    let store = Store::open_in_memory().unwrap();
    let policy = ServerRequestPolicy::default();
    let spec = stdio(&["a b"]);
    let one = store.add_server("one", &spec, &policy).unwrap();
    assert_eq!(find(&store, r"srv a\ b").unwrap(), one);

    store.add_server("two", &spec, &policy).unwrap();
    let tie = find(&store, r"srv a\ b").unwrap_err();
    assert!(tie.to_string().contains("`one`, `two`"), "{tie}");

    let recorded = server_for(&store, &spec, LEGACY).unwrap();
    assert_eq!(recorded.name, "srv 'a b'");
    assert_eq!(find(&store, r"srv a\ b").unwrap(), recorded);
    assert_eq!(find(&store, "one").unwrap(), one);
}

#[test]
fn a_new_server_is_saved_in_its_mode_and_an_existing_one_keeps_its_own() {
    let store = Store::open_in_memory().unwrap();
    let spec = stdio(&["modern"]);
    assert!(existing_for(&store, &spec).unwrap().is_none());
    let saved = server_for(&store, &spec, ProtocolMode::Modern).unwrap();
    assert_eq!(saved.protocol, ProtocolMode::Modern);
    assert_eq!(existing_for(&store, &spec).unwrap(), Some(saved.clone()));
    assert_eq!(server_for(&store, &spec, LEGACY).unwrap(), saved);
}
