//! Which servers of a client configuration are saved, and where their tokens go.

use std::collections::BTreeMap;

use super::*;
use mcp_auth::MemoryStore;

fn http(name: &str, token: Option<&str>) -> ImportedServer {
    ImportedServer {
        name: name.into(),
        spec: ServerSpec::Http {
            url: format!("https://{name}.test/mcp"),
            headers: BTreeMap::default(),
            auth: AuthRef::Bearer {
                keyring_id: "from-the-file".into(),
            },
        },
        token: token.map(str::to_owned),
    }
}

fn stdio(name: &str, env: &[(&str, &str)]) -> ImportedServer {
    ImportedServer {
        name: name.into(),
        spec: ServerSpec::Stdio {
            command: "srv".into(),
            args: vec![],
            env: env
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect(),
            cwd: None,
        },
        token: None,
    }
}

fn config(servers: Vec<ImportedServer>) -> ImportedConfig {
    ImportedConfig {
        servers,
        ..Default::default()
    }
}

#[test]
fn a_file_lands_whole_with_its_tokens() {
    let store = Store::open_in_memory().unwrap();
    let secrets = MemoryStore::new();
    let added = import(
        &store,
        &secrets,
        config(vec![http("remote", Some("s3cret")), stdio("files", &[])]),
    )
    .unwrap();
    assert_eq!(added, ["remote", "files"]);
    let saved = store.find_server_by_name("remote").unwrap().unwrap();
    let ServerSpec::Http {
        auth: AuthRef::Bearer { keyring_id },
        ..
    } = &saved.spec
    else {
        panic!("{:?}", saved.spec);
    };
    assert_ne!(keyring_id, "from-the-file", "a fresh entry");
    assert_eq!(secrets.get(keyring_id).unwrap().as_deref(), Some("s3cret"));
    assert_eq!(secrets.len(), 1);
}

#[test]
fn a_refused_entry_saves_nothing_and_takes_its_tokens_back() {
    let store = Store::open_in_memory().unwrap();
    let secrets = MemoryStore::new();
    // The environment variable looks like a secret: the store refuses
    // the row, and with it the file.
    let err = import(
        &store,
        &secrets,
        config(vec![
            http("remote", Some("s3cret")),
            stdio("leaky", &[("API_TOKEN", "x")]),
        ]),
    )
    .unwrap_err();
    let text = err.to_string();
    assert!(text.contains("refusing to store a secret"), "{text}");
    assert!(store.list_servers().unwrap().is_empty(), "no row landed");
    assert!(secrets.is_empty(), "the token written for `remote` is gone");
}

#[test]
fn a_saved_name_is_left_alone_and_the_rest_land() {
    let store = Store::open_in_memory().unwrap();
    let secrets = MemoryStore::new();
    store
        .add_server(
            "files",
            &stdio("files", &[]).spec,
            &ServerRequestPolicy::default(),
        )
        .unwrap();
    let added = import(
        &store,
        &secrets,
        config(vec![stdio("files", &[]), http("remote", None)]),
    )
    .unwrap();
    assert_eq!(added, ["remote"]);
    assert_eq!(store.list_servers().unwrap().len(), 2);
    assert!(secrets.is_empty(), "a placeholder writes no entry");
}
