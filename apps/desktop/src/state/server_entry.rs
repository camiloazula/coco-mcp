//! One server in the sidebar, and what is known of it.

use std::collections::HashSet;

use mcp_core::{ConnectionState, ListKind, Root, ServerSpec, Session, Snapshot};
use mcp_store::ServerRecord;
use serde_json::Value;

use super::mode::Mode;
use super::open_session::Opened;
use crate::explain::explain;
use crate::features::Features;
use crate::state::{CallHistory, ChangeBanner, ServerLog, StoredSnapshots, Subscriptions};

/// Connection status of one server, as shown by the sidebar dot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Not connected.
    Off,
    /// `initialize` in flight.
    Connecting,
    /// Ready.
    Connected,
    /// Failed or dropped; the text is shown in the status bar.
    Error(String),
}

/// A server in the sidebar.
#[derive(Debug)]
pub struct ServerEntry {
    /// Persisted record.
    pub record: ServerRecord,
    /// Current status.
    pub status: Status,
    /// Live session when connected.
    pub session: Option<Session>,
    /// Last snapshot.
    ///
    /// Private so that every change bumps `rev`.
    pub(super) snapshot: Option<Snapshot>,
    /// What the server and its client said, for the drawer.
    pub log: ServerLog,
    /// Round-trip of the last call, for the status bar.
    pub last_call_ms: Option<u64>,
    /// What changed since the snapshot before.
    pub banner: ChangeBanner,
    /// The recorded calls.
    pub history: CallHistory,
    /// Bumped whenever `snapshot` or `history` changes.
    ///
    /// The middle list built from them is rebuilt only then.
    pub(super) rev: u64,
    /// Bumped on every connect so stale futures are ignored.
    pub(super) generation: u64,
    /// Items a `list_changed` added or altered, marked in the list until
    /// selected.
    ///
    /// Private so that every change bumps `rev`.
    pub(super) changed_items: HashSet<(Mode, String)>,
    /// The resources this session is subscribed to.
    pub subscriptions: Subscriptions,
    /// The log level set on the server, sent again after a reconnect.
    pub log_level: Option<String>,
    /// Whether the last connect was turned away for want of authorization.
    pub unauthorized: bool,
    /// The `WWW-Authenticate` challenge of that answer.
    ///
    /// The next authorization starts from it instead of guessed metadata
    /// locations.
    pub auth_challenge: Option<String>,
    /// The roots offered to this server, once read or answered.
    pub roots: Option<Vec<Root>>,
    /// The snapshots stored for this server.
    pub stored_snapshots: StoredSnapshots,
}

impl ServerEntry {
    /// Ends the session, if any, and starts the next connection.
    ///
    /// The last connection's lists stay, shown as its, until this one
    /// succeeds and replaces them; a connect that fails leaves them.
    pub(super) fn start_connecting(&mut self) {
        if let Some(old) = self.session.take() {
            old.close();
        }
        self.generation += 1;
        self.status = Status::Connecting;
        // A new session has no subscriptions and nothing changed yet.
        self.changed_items.clear();
        self.subscriptions.clear();
        // It may store a snapshot of its own, and the banner is measured
        // against the stored one again.
        self.stored_snapshots = StoredSnapshots::default();
        self.banner = ChangeBanner::default();
        self.last_call_ms = None;
    }

    /// Shows the session just opened.
    ///
    /// Returns why its roots were not read.
    pub(super) fn opened(&mut self, opened: Opened) -> Option<String> {
        self.set_snapshot(Some(opened.snapshot));
        self.unauthorized = false;
        // The session may have ended while its lists were read and stored:
        // its end came as an event while this server was still connecting,
        // which leaves it to this result.
        if opened.session.state() != ConnectionState::Connected {
            self.status = Status::Error("The server ended the session.".into());
            return None;
        }
        self.session = Some(opened.session);
        self.status = Status::Connected;
        self.auth_challenge = None;
        let stored = opened.stored?;
        self.banner.diff = stored.diff;
        match stored.roots {
            Ok(roots) => {
                self.roots = Some(roots.unwrap_or_default());
                None
            }
            Err(error) => Some(error.to_string()),
        }
    }

    /// Records that the last connect failed with `error`.
    ///
    /// `unauthorized` says whether this one wants credentials: the server
    /// turned it away, or the sign-in did not complete. A later failure of
    /// another kind is then not taken for a refusal. The challenge of the last
    /// refusal is kept either way for the next authorization.
    pub fn connect_failed(&mut self, error: &mcp_core::Error) {
        self.unauthorized = matches!(
            error,
            mcp_core::Error::AuthRequired { .. } | mcp_core::Error::Credentials(_)
        );
        if let mcp_core::Error::AuthRequired { challenge } = error {
            self.auth_challenge.clone_from(challenge);
        }
        self.status = Status::Error(explain(error, Some(&self.record.spec)));
    }

    /// Records that the connect stopped before it had a result (its task
    /// failed).
    ///
    /// It is no refusal, whatever the last connect was.
    pub fn connect_stopped(&mut self) {
        self.unauthorized = false;
        self.status = Status::Error("The connect stopped before it finished.".into());
    }

    /// Records that the server refused a request's credentials.
    ///
    /// An OAuth login it no longer takes cannot be mended from inside the
    /// session. The session ends, and the server is shown as its settings,
    /// wanting a sign-in, with Authorize. Other servers keep their session, and
    /// the response says what to change.
    pub fn session_refused(&mut self, challenge: Option<String>) {
        let oauth = matches!(
            self.record.spec,
            ServerSpec::Http {
                auth: mcp_core::AuthRef::OAuth { .. },
                ..
            }
        );
        if !oauth || self.status != Status::Connected {
            return;
        }
        // Our own ending: the session's own events are not taken for news.
        self.generation += 1;
        if let Some(session) = self.session.take() {
            session.close();
        }
        self.connect_failed(&mcp_core::Error::AuthRequired { challenge });
    }

    /// Returns what this server can do now: its feature table.
    ///
    /// It comes from the era of the version its last session agreed on and the
    /// capabilities it declared.
    pub fn features(&self) -> Features {
        let none = Value::Null;
        let snapshot = self.snapshot();
        Features::of(
            &self.status,
            snapshot.map(|snapshot| mcp_core::Era::of(&snapshot.protocol_version)),
            snapshot.map_or(&none, |snapshot| &snapshot.capabilities),
        )
    }

    pub(super) fn new(record: ServerRecord) -> Self {
        Self {
            record,
            status: Status::Off,
            session: None,
            snapshot: None,
            log: ServerLog::default(),
            last_call_ms: None,
            banner: ChangeBanner::default(),
            history: CallHistory::default(),
            rev: 0,
            generation: 0,
            changed_items: HashSet::new(),
            subscriptions: Subscriptions::default(),
            log_level: None,
            unauthorized: false,
            auth_challenge: None,
            roots: None,
            stored_snapshots: StoredSnapshots::default(),
        }
    }

    /// Whether the server changed item `name` of `mode` since it was last
    /// selected.
    pub fn is_changed(&self, mode: Mode, name: &str) -> bool {
        self.changed_items.contains(&(mode, name.to_owned()))
    }

    /// Stops marking item `name` of `mode` as changed.
    pub(super) fn seen(&mut self, mode: Mode, name: &str) {
        if self.changed_items.remove(&(mode, name.to_owned())) {
            self.rev += 1;
        }
    }

    /// Puts the lists of `kinds` from `fresh` in place of the current ones.
    ///
    /// The items added or altered are marked. The other lists stay as they are
    /// now: a relist of another kind may have replaced them meanwhile.
    pub(super) fn apply_relisted(&mut self, mut fresh: Snapshot, kinds: &[ListKind]) {
        let Some(current) = self.snapshot.as_mut() else {
            return;
        };
        let mut marks = Vec::new();
        for &kind in kinds {
            let mode = Mode::from(kind);
            match kind {
                ListKind::Tools => {
                    let tools = std::mem::take(&mut fresh.tools);
                    marks.extend(
                        altered(&current.tools, &tools, |tool| &tool.name).map(|n| (mode, n)),
                    );
                    current.tools = tools;
                }
                ListKind::Resources => {
                    let resources = std::mem::take(&mut fresh.resources);
                    let templates = std::mem::take(&mut fresh.resource_templates);
                    marks.extend(
                        altered(&current.resources, &resources, |resource| &resource.uri)
                            .map(|n| (mode, n)),
                    );
                    marks.extend(
                        altered(&current.resource_templates, &templates, |template| {
                            &template.uri_template
                        })
                        .map(|n| (mode, n)),
                    );
                    current.resources = resources;
                    current.resource_templates = templates;
                }
                ListKind::Prompts => {
                    let prompts = std::mem::take(&mut fresh.prompts);
                    marks.extend(
                        altered(&current.prompts, &prompts, |prompt| &prompt.name)
                            .map(|n| (mode, n)),
                    );
                    current.prompts = prompts;
                }
            }
            let methods = mode.list_methods();
            current
                .list_failures
                .retain(|failure| !methods.contains(&failure.method.as_str()));
            current.list_failures.extend(
                fresh
                    .list_failures
                    .iter()
                    .filter(|failure| methods.contains(&failure.method.as_str()))
                    .cloned(),
            );
        }
        current.taken_at = fresh.taken_at;
        self.changed_items.extend(marks);
        self.rev += 1;
    }

    /// Returns the last snapshot.
    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_ref()
    }

    /// Replaces the last snapshot.
    pub fn set_snapshot(&mut self, snapshot: Option<Snapshot>) {
        self.snapshot = snapshot;
        self.rev += 1;
    }

    /// Returns a number that moves whenever a row of the middle list may.
    pub(super) fn revision(&self) -> u64 {
        self.rev + self.history.rev + self.subscriptions.rev
    }

    /// Returns the transport as a label: `Stdio` or `HTTP`.
    pub fn transport(&self) -> &'static str {
        match self.record.spec {
            ServerSpec::Stdio { .. } => "Stdio",
            ServerSpec::Http { .. } => "HTTP",
        }
    }
}

/// Returns the names of the items of `fresh` that are new or changed.
///
/// `current` did not list them, or listed them in another form.
fn altered<'a, T: PartialEq>(
    current: &'a [T],
    fresh: &'a [T],
    name: impl Fn(&T) -> &String + Copy + 'a,
) -> impl Iterator<Item = String> + 'a {
    fresh
        .iter()
        .filter(move |item| {
            !current
                .iter()
                .any(|old| name(old) == name(item) && old == *item)
        })
        .map(move |item| name(item).clone())
}

/// Returns the keyring entry a spec's auth refers to, if any.
pub fn keyring_id(spec: &ServerSpec) -> Option<String> {
    match spec {
        ServerSpec::Http {
            auth: mcp_core::AuthRef::Bearer { keyring_id } | mcp_core::AuthRef::OAuth { keyring_id },
            ..
        } => Some(keyring_id.clone()),
        _ => None,
    }
}
