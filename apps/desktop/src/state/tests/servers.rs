//! Servers added, edited, imported and deleted, and what a failed write says.

use mcp_auth::SecretError;

use super::*;
use crate::persistence;
use crate::state::Gone;
use crate::state::confirm::Deletion;
use crate::state::server_form::ImportedServer;
use crate::state::{Confirm, Imported, Mode, Screen, keyring_id};

// Model-only checks. In the app, `add_server`, `update_server` and
// `import_servers` run the functions below in the background, and apply the
// outcome with `push_saved`, `apply_edit` and `apply_import`. The headless UI
// flows drive them through the form.

#[test]
fn delete_needs_confirmation() {
    let mut state = demo();
    assert!(state.confirm.is_none());
    // Model-only checks: the context-taking methods run in the headless UI test.
    state.confirm = state.selected_server.map(Confirm::Delete);
    assert_eq!(state.confirm, Some(Confirm::Delete(0)));
    state.confirm = None;
    assert_eq!(state.servers.len(), 1, "cancel keeps the server");
}

#[test]
fn a_deleted_server_takes_its_responses_and_names_its_calls() {
    let mut state = demo();
    let files = state.add_demo_server("files", stdio("files"), Status::Off);
    let id = state.servers[0].record.id.clone();
    let kept = state.servers[files].record.id.clone();
    state.push_history(CallRecord {
        id: "c1".into(),
        server_id: id.clone(),
        kind: mcp_store::CallKind::Tool,
        name: "get_weather".into(),
        args: json!({}),
        result: None,
        status: mcp_store::CallStatus::Ok,
        error: None,
        elapsed_ms: 1,
        at: time::OffsetDateTime::UNIX_EPOCH,
        agent: None,
    });
    let key = |server: &str| (server.to_owned(), Mode::Tools, "get_weather".to_owned());
    for server in [&id, &kept] {
        state.responses.begin(key(server), "tools/call").unwrap();
    }
    state.log_view.expanded = [3].into();

    let removed = state.finish_delete(&id, Some(Ok(true)), None);
    assert_eq!(
        removed,
        Deletion::Removed(Gone::Server {
            id: id.clone(),
            calls: vec!["c1".to_owned()],
        })
    );
    assert!(state.responses.get(&key(&id)).is_none());
    assert!(!state.responses.is_pending(&key(&id)));
    assert!(
        state.responses.is_pending(&key(&kept)),
        "another server keeps its own"
    );
    assert!(
        state.log_view.expanded.is_empty(),
        "the row was the deleted server's"
    );
}

/// Returns the failure of a keyring entry that cannot be read.
fn damaged() -> SecretError {
    SecretError::Damaged {
        key: "token".into(),
    }
}

/// A keyring that holds nothing and refuses every change.
struct Refusing;

impl mcp_auth::SecretStore for Refusing {
    fn get(&self, _: &str) -> Result<Option<String>, SecretError> {
        Ok(None)
    }

    fn set(&self, _: &str, _: &str) -> Result<(), SecretError> {
        Err(damaged())
    }

    fn delete(&self, _: &str) -> Result<(), SecretError> {
        Err(damaged())
    }
}

#[test]
fn an_unavailable_database_refuses_to_add() {
    let reason = "cannot open /nowhere/coco.db: denied";
    let state = AppState::without_database(None, reason.into());
    let refused = state.writable_store().err().unwrap();
    assert!(refused.to_string().contains("denied"), "{refused}");
    assert!(state.servers.is_empty(), "nothing looks saved");
    assert_eq!(
        state.persistence.note().as_deref(),
        Some("not saving · cannot open /nowhere/coco.db: denied")
    );
}

#[test]
fn a_demo_model_adds_in_memory() {
    let mut state = AppState::new(None, None);
    assert!(state.writable_store().unwrap().is_none());
    let saved = persistence::insert_server(
        None,
        &*state.secrets,
        "weather",
        stdio("weather"),
        ProtocolMode::Auto,
        None,
    );
    assert_eq!(state.push_saved(saved.unwrap()), 0);
    assert_eq!(state.servers[0].record.protocol, ProtocolMode::Auto);
    assert_eq!(state.persistence, Persistence::Memory);
    assert_eq!(state.persistence.note(), None);
}

#[test]
fn a_database_model_saves_before_it_shows() {
    let store = Store::open_in_memory().unwrap();
    let mut state = AppState::new(None, Some(store.clone()));
    assert_eq!(state.persistence, Persistence::Saved);
    let target = state.writable_store().unwrap();
    let saved = persistence::insert_server(
        target.as_ref(),
        &*state.secrets,
        "weather",
        stdio("weather"),
        ProtocolMode::Modern,
        None,
    );
    state.push_saved(saved.unwrap());
    assert_eq!(
        store.list_servers().unwrap()[0].protocol,
        ProtocolMode::Modern
    );
    assert_eq!(store.list_servers().unwrap().len(), 1);
    // Names are unique: the refusal goes back to the form, not the sidebar.
    let again = persistence::insert_server(
        target.as_ref(),
        &*state.secrets,
        "weather",
        stdio("other"),
        ProtocolMode::Legacy,
        None,
    );
    assert!(again.is_err());
    assert_eq!(state.servers.len(), 1);
    assert_eq!(
        state.persistence,
        Persistence::Saved,
        "a refused name is not a lost write"
    );
}

#[test]
fn a_token_the_keyring_would_not_remove_is_reported() {
    let store = Store::open_in_memory().unwrap();
    let mut state = AppState::new(None, Some(store.clone()));
    let saved = persistence::insert_server(
        Some(&store),
        &mcp_auth::MemoryStore::new(),
        "remote",
        bearer("old"),
        ProtocolMode::Legacy,
        Some("s3cret"),
    );
    state.push_saved(saved.unwrap());
    let mut record = state.servers[0].record.clone();
    record.spec = stdio("local");
    let saved = persistence::replace_server(Some(&store), &Refusing, record, &bearer("old"), None);
    assert_eq!(state.apply_edit(saved.unwrap()), Some(0));
    assert_eq!(
        state.servers[0].record.spec,
        stdio("local"),
        "the row saved"
    );
    assert_eq!(store.list_servers().unwrap()[0].spec, stdio("local"));
    assert_eq!(
        state.persistence,
        Persistence::Failed(
            "old token of `remote` was not removed from the keyring: the keyring entry `token` is damaged".into()
        )
    );
}

#[test]
fn an_imported_token_the_keyring_refused_is_reported() {
    let store = Store::open_in_memory().unwrap();
    let mut state = AppState::new(None, Some(store.clone()));
    let saved = persistence::insert_server(
        Some(&store),
        &Refusing,
        "paid",
        bearer("paid-key"),
        ProtocolMode::Legacy,
        Some("from-the-file"),
    );
    let mut result = Imported::default();
    let imported = ImportedServer {
        name: "paid".into(),
        needs_token: false,
        saved,
    };
    assert_eq!(state.apply_import(&mut result, vec![imported]), Some(0));
    assert_eq!(result.summary(), "imported 1 server · 1 need a token");
    assert_eq!(
        state.persistence,
        Persistence::Failed(
            "token of `paid` was not stored in the keyring: the keyring entry `token` is damaged"
                .into()
        )
    );
}

#[test]
fn an_import_the_database_could_not_write_is_reported() {
    let store = Store::open_in_memory().unwrap();
    let mut state = AppState::new(None, Some(store.clone()));
    let secrets = mcp_auth::MemoryStore::new();
    let import = |name: &str, spec: ServerSpec| ImportedServer {
        name: name.into(),
        needs_token: false,
        saved: persistence::insert_server(
            Some(&store),
            &secrets,
            name,
            spec,
            ProtocolMode::Legacy,
            None,
        ),
    };
    let notes = import("notes", stdio("notes"));
    let mut env = BTreeMap::new();
    env.insert("GITHUB_TOKEN".to_owned(), "ghp_x".to_owned());
    let github = import(
        "github",
        ServerSpec::Stdio {
            command: "gh-mcp".into(),
            args: vec![],
            env,
            cwd: None,
        },
    );
    assert!(
        matches!(github.saved, Err(Unsaved::Refused(_))),
        "{github:?}"
    );
    let lost = || ImportedServer {
        name: "weather".into(),
        needs_token: false,
        saved: Err(Unsaved::Failed("disk I/O error".into())),
    };

    let mut result = Imported::default();
    let first = state.apply_import(&mut result, vec![notes, github, lost()]);
    assert_eq!(first, Some(0));
    assert_eq!(
        result.summary(),
        "imported 1 server · 1 skipped · 1 not saved"
    );
    assert_eq!(state.servers.len(), 1);
    assert_eq!(
        state.persistence,
        Persistence::Failed("`weather` was not imported: disk I/O error".into()),
        "a refused secret is a skipped entry, a failed write is shown"
    );

    let mut state = AppState::without_database(None, "denied".into());
    let mut result = Imported::default();
    assert_eq!(state.apply_import(&mut result, vec![lost()]), None);
    assert_eq!(result.not_saved, 1);
    assert_eq!(state.persistence, Persistence::Unavailable("denied".into()));
}

#[test]
fn a_failed_delete_keeps_the_server() {
    let mut state = demo();
    let id = state.servers[0].record.id.clone();
    assert_eq!(
        state.finish_delete(&id, Some(Err(mcp_store::Error::Poisoned.into())), None),
        Deletion::Kept
    );
    assert_eq!(state.servers.len(), 1, "the server stays in the sidebar");
    assert_eq!(state.selected_server, Some(0));
    assert_eq!(
        state.persistence,
        Persistence::Failed("`weather` was not deleted: store lock poisoned".into())
    );
}

#[test]
fn a_failed_keyring_delete_is_reported() {
    let mut state = demo();
    let id = state.servers[0].record.id.clone();
    assert!(matches!(
        state.finish_delete(&id, Some(Ok(true)), Some(Err(damaged()))),
        Deletion::Removed(_)
    ));
    assert!(
        state.servers.is_empty(),
        "the row is gone, so is the server"
    );
    assert_eq!(state.selected_server, None);
    let note = state.persistence.note().unwrap();
    assert!(
        note.contains("keyring") && note.contains("damaged"),
        "{note}"
    );
}

#[test]
fn a_background_delete_keeps_indices_on_their_servers() {
    let mut state = demo();
    let files = state.add_demo_server("files", stdio("files"), Status::Off);
    state.selected_server = Some(files);
    state.listing.selected = Some(0);
    state.form.editing = Some(files);
    state.form.screen = Screen::AddServer;
    let id = state.servers[0].record.id.clone();
    assert!(matches!(
        state.finish_delete(&id, Some(Ok(true)), None),
        Deletion::Removed(_)
    ));
    assert_eq!(state.server().unwrap().record.name, "files");
    assert_eq!(
        state.listing.selected,
        Some(0),
        "another server was deleted"
    );
    assert_eq!(
        state.form.editing, None,
        "the form cannot save over a shifted row"
    );
    assert_eq!(state.form.screen, Screen::Detail);
    assert_eq!(state.persistence, Persistence::Memory);
    assert_eq!(
        state.finish_delete(&id, Some(Ok(false)), None),
        Deletion::Unknown,
        "a second delete of the same server finds nothing"
    );
}

#[test]
fn note_write_is_sticky() {
    let mut state = AppState::new(None, Some(Store::open_in_memory().unwrap()));
    assert_eq!(
        state.note_write("theme was not saved", Ok::<_, String>(1)),
        Some(1)
    );
    assert_eq!(state.persistence, Persistence::Saved);
    assert_eq!(
        state.note_write("theme was not saved", Err::<(), _>("locked")),
        None
    );
    assert_eq!(
        state.note_write("theme was not saved", Ok::<_, String>(2)),
        Some(2)
    );
    assert_eq!(
        state.persistence,
        Persistence::Failed("theme was not saved: locked".into()),
        "a later success does not clear a failure"
    );
    state.note_failure("call to `add` was not recorded", "disk full");
    assert_eq!(
        state.persistence.note().as_deref(),
        Some("call to `add` was not recorded: disk full"),
        "the last failure is named"
    );

    let mut state = AppState::without_database(None, "denied".into());
    state.note_failure(
        "stored token of `x` was not removed from the keyring",
        "locked",
    );
    assert_eq!(
        state.persistence,
        Persistence::Unavailable("denied".into()),
        "nothing is saved at all, which says more"
    );
}

#[test]
fn a_confirmation_follows_its_server_when_another_is_deleted() {
    let mut state = AppState::new(None, None);
    for name in ["a", "b", "c"] {
        state.add_demo_server(name, stdio(name), Status::Off);
    }
    let first = state.servers[0].record.id.clone();
    state.confirm = Some(Confirm::ClearHistory(2));
    assert!(matches!(
        state.finish_delete(&first, None, None),
        Deletion::Removed(_)
    ));
    assert_eq!(state.confirm, Some(Confirm::ClearHistory(1)), "followed");
    let confirmed = state.servers[1].record.id.clone();
    assert!(matches!(
        state.finish_delete(&confirmed, None, None),
        Deletion::Removed(_)
    ));
    assert_eq!(state.confirm, None, "its server is gone");
}

#[test]
fn only_a_server_with_credentials_is_asked_about_them() {
    let mut state = AppState::new(None, None);
    state.add_demo_server("plain", stdio("plain"), Status::Off);
    assert!(keyring_id(&state.servers[0].record.spec).is_none());
    let bearer = ServerSpec::Http {
        url: "https://remote.test/mcp".into(),
        headers: BTreeMap::default(),
        auth: mcp_core::AuthRef::Bearer {
            keyring_id: "k".into(),
        },
    };
    state.add_demo_server("remote", bearer, Status::Off);
    assert_eq!(
        keyring_id(&state.servers[1].record.spec).as_deref(),
        Some("k")
    );
    assert_eq!(Confirm::ForgetCredentials(1).server(), 1);
    assert_eq!(
        Confirm::Delete(3).for_server(2),
        Confirm::Delete(2),
        "an index moves, the action does not"
    );
}
