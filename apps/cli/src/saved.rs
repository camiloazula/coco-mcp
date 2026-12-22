//! The names `coco --db` saves live servers under.
//!
//! It also finds the way back from a name to its server.
//!
//! A live server is saved under its label, the command line the `Connecting`
//! line prints, with each word that needs it quoted (`srv '--port=3000'`).
//! Nobody should have to type that quoting back. A name given to `saved:`,
//! `history --server` or `export-config --server` may be one that no server is
//! saved under. It is then read as a command line, so any spelling a shell
//! splits into the same words finds the server.

use mcp_core::{ProtocolMode, ServerRequestPolicy, ServerSpec};
use mcp_store::{ServerRecord, Store};

use crate::failure::Failure;

/// Returns the saved server a live source is recorded under, if there is one.
///
/// It is the server saved under its label. A stdio label quotes the arguments
/// that need it, but a database written before it did holds such a server under
/// its words joined by spaces.
///
/// That row is kept, so its history and its `saved:` name carry on. It must
/// have been saved for the same words, because the joined name cannot tell `srv
/// 'a b'` from `srv a b`.
pub(crate) fn existing_for(
    store: &Store,
    spec: &ServerSpec,
) -> mcp_store::Result<Option<ServerRecord>> {
    let label = spec.label();
    if let Some(saved) = store.find_server_by_name(&label)? {
        return Ok(Some(saved));
    }
    if let ServerSpec::Stdio { command, args, .. } = spec {
        let joined = std::iter::once(command.as_str())
            .chain(args.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ");
        if joined != label
            && let Some(existing) = store.find_server_by_name(&joined)?
            && matches!(
                &existing.spec,
                ServerSpec::Stdio { command: stored_command, args: stored_args, .. } if stored_command == command && stored_args == args
            )
        {
            return Ok(Some(existing));
        }
    }
    Ok(None)
}

/// Returns the saved server of a live source, saving it when there is none.
///
/// A new one is saved under the label, connected in `protocol`. An old one is
/// found by [`existing_for`].
pub(crate) fn server_for(
    store: &Store,
    spec: &ServerSpec,
    protocol: ProtocolMode,
) -> mcp_store::Result<ServerRecord> {
    match existing_for(store, spec)? {
        Some(saved) => Ok(saved),
        None => store.add_server_with(
            &spec.label(),
            spec,
            &ServerRequestPolicy::default(),
            protocol,
        ),
    }
}

/// Returns the saved server `name` names.
///
/// It is the one saved under exactly that name. Else it is the stdio server
/// whose command and arguments are the words of `name` read as a command line.
/// Of several such servers, the one saved under the label of those words is the
/// one [`server_for`] records under. Any other tie is refused rather than
/// guessed.
pub(crate) fn find(store: &Store, name: &str) -> Result<ServerRecord, Failure> {
    if let Some(server) = store.find_server_by_name(name)? {
        return Ok(server);
    }
    let missing = || Failure::UnknownServer(name.to_owned());
    let words = mcp_core::split_command_line(name).map_err(|_| missing())?;
    let Some((command, args)) = words.split_first() else {
        return Err(missing());
    };
    let mut runs: Vec<ServerRecord> = store
        .list_servers()?
        .into_iter()
        .filter(|server| {
            matches!(
                &server.spec,
                ServerSpec::Stdio { command: stored_command, args: stored_args, .. } if stored_command == command && stored_args == args
            )
        })
        .collect();
    let label = mcp_core::command_line(words.iter().map(String::as_str));
    if let Some(at) = runs.iter().position(|server| server.name == label) {
        return Ok(runs.swap_remove(at));
    }
    match runs.len() {
        0 => Err(missing()),
        1 => Ok(runs.swap_remove(0)),
        count => Err(Failure::AmbiguousServer {
            name: name.to_owned(),
            count,
            names: runs
                .iter()
                .map(|server| format!("`{}`", server.name))
                .collect::<Vec<_>>()
                .join(", "),
        }),
    }
}

#[cfg(test)]
mod tests;
