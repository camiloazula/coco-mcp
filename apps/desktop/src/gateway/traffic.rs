//! Who is connected through the gateway, and what they say.
//!
//! What the gateway reports lands in the log of the server it went to.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use futures::channel::mpsc;
use gpui_kit::Context;
use mcp_core::{Event, EventKind};
use mcp_gateway::{ClientInfo, Observer, Traffic};
use serde_json::Value;

use super::agent_calls::{MAX_UNANSWERED, UnansweredCall, pending_key};
use crate::state::{AppState, Dir, LogRow, incoming};

/// What the agent's name is until it says who it is.
const UNNAMED: &str = "agent";

/// An agent connected through the gateway.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    /// The connection it is on.
    ///
    /// One agent at the root reaches several servers, each under the same
    /// session.
    pub session: String,
    /// The server it reaches.
    pub server_id: String,
    /// What it says it is called.
    pub name: String,
    /// Its version, when it said.
    pub version: Option<String>,
    /// Whether the log says it connected yet.
    ///
    /// That waits for its first row, by when it has said who it is.
    announced: bool,
}

/// Who is connected through the gateway, and what they wait for.
#[derive(Debug, Default)]
pub struct AgentTraffic {
    /// Who is connected, by connection.
    pub agents: BTreeMap<String, Agent>,
    /// Calls agents made that are waiting for their answer.
    ///
    /// They become History rows when it comes.
    unanswered: HashMap<String, UnansweredCall>,
    /// Hands out [`UnansweredCall::seq`].
    asked: u64,
}

impl AgentTraffic {
    /// Counts the agents connected: a connection, not each server it reaches.
    pub fn count(&self) -> usize {
        self.agents
            .values()
            .map(|agent| agent.session.as_str())
            .collect::<BTreeSet<_>>()
            .len()
    }

    /// Remembers `call`, asked as `id` by the agent `key`, until its answer.
    ///
    /// An id an agent reuses while its first is still out is not told apart:
    /// JSON-RPC does not allow it, and the gateway does not route it either.
    pub(super) fn ask(&mut self, key: &str, id: &Value, mut call: UnansweredCall) {
        if self.unanswered.len() >= MAX_UNANSWERED {
            let oldest = self
                .unanswered
                .iter()
                .min_by_key(|(_, call)| call.seq)
                .map(|(key, _)| key.clone());
            if let Some(oldest) = oldest {
                self.unanswered.remove(&oldest);
            }
        }
        self.asked += 1;
        call.seq = self.asked;
        self.unanswered.insert(pending_key(key, id), call);
    }

    /// Takes the call `id` of the agent `key` out of those waiting.
    pub(super) fn forget(&mut self, key: &str, id: &Value) -> Option<UnansweredCall> {
        self.unanswered.remove(&pending_key(key, id))
    }

    /// Lets go of the agent `key`, and of its unanswered requests.
    fn close(&mut self, key: &str) {
        self.agents.remove(key);
        let ours = format!("{key}#");
        self.unanswered.retain(|asked, _| !asked.starts_with(&ours));
    }

    /// Lets go of every agent: the gateway stopped.
    pub(super) fn clear(&mut self) {
        self.agents.clear();
        self.unanswered.clear();
    }
}

/// What the gateway reports, moved to the model's thread.
#[derive(Debug)]
pub(super) struct Relayed {
    /// The path of the server it is about.
    namespace: String,
    /// The connection of the agent it is about.
    session: String,
    /// When it was seen.
    at: time::OffsetDateTime,
    news: News,
}

/// What one report of the gateway says.
#[derive(Debug)]
enum News {
    /// An agent connected.
    Opened,
    /// The agent said who it is.
    Client(ClientInfo),
    /// A message went one way or the other.
    Frame(EventKind),
    /// The server wrote a line to its stderr.
    Stderr(String),
    /// The connection ended, for this reason.
    Closed(String),
}

/// Hands what the gateway sees to the model, a message at a time.
pub(super) struct Tap(pub(super) mpsc::UnboundedSender<Relayed>);

impl Tap {
    /// Sends `news` of the connection `session` to the server at `namespace`.
    fn tell(&self, namespace: &str, session: &str, news: News) {
        let _ = self.0.unbounded_send(Relayed {
            namespace: namespace.to_owned(),
            session: session.to_owned(),
            at: time::OffsetDateTime::now_utc(),
            news,
        });
    }
}

impl Observer for Tap {
    fn opened(&self, namespace: &str, session: &str) {
        self.tell(namespace, session, News::Opened);
    }

    fn client(&self, namespace: &str, session: &str, info: ClientInfo) {
        self.tell(namespace, session, News::Client(info));
    }

    fn frame(&self, namespace: &str, session: &str, traffic: Traffic<'_>) {
        if let Some(kind) = traffic.event() {
            self.tell(namespace, session, News::Frame(kind));
        }
    }

    fn stderr(&self, namespace: &str, session: &str, line: &str) {
        self.tell(namespace, session, News::Stderr(line.to_owned()));
    }

    fn closed(&self, namespace: &str, session: &str, reason: &str) {
        self.tell(namespace, session, News::Closed(reason.to_owned()));
    }
}

/// Returns how an agent's connection to one server is told from its others.
///
/// A root connection reaches every server under the one session.
fn agent_key(namespace: &str, session: &str) -> String {
    format!("{namespace}/{session}")
}

impl AppState {
    /// Files what the gateway reported.
    ///
    /// It reports connections, and messages. Each message goes in the log of
    /// the server it went to.
    pub(super) fn relayed(&mut self, run: u64, batch: Vec<Relayed>, cx: &mut Context<Self>) {
        if !self.gateway.running.is_run(run) {
            return;
        }
        for report in batch {
            self.file_report(report, cx);
        }
        self.changed(cx);
    }

    /// Files one report of the gateway.
    fn file_report(&mut self, report: Relayed, cx: &mut Context<Self>) {
        let key = agent_key(&report.namespace, &report.session);
        let at = report.at;
        match report.news {
            News::Opened => self.agent_connected(key, &report.namespace, report.session),
            News::Client(info) => {
                if let Some(agent) = self.gateway.traffic.agents.get_mut(&key) {
                    agent.name = info.name;
                    agent.version = info.version;
                }
            }
            News::Frame(kind) => {
                self.relay_call(&key, &kind, cx);
                self.relay_event(&key, at, kind);
            }
            News::Stderr(line) => self.relay_event(&key, at, EventKind::Stderr { line }),
            News::Closed(reason) => {
                self.relay_note(&key, at, "disconnected", &reason);
                self.gateway.traffic.close(&key);
            }
        }
    }

    /// Adds the agent of `session` to those of the server at `namespace`.
    fn agent_connected(&mut self, key: String, namespace: &str, session: String) {
        let plan = self.gateway.settings.plan(&self.server_records());
        let server = plan
            .into_iter()
            .find(|(_, part)| part.namespace == namespace);
        let Some((server_id, _)) = server else {
            return;
        };
        let agent = Agent {
            session,
            server_id,
            name: UNNAMED.into(),
            version: None,
            announced: false,
        };
        self.gateway.traffic.agents.insert(key, agent);
    }

    /// Files what an event of the connection `session` says, if a row does.
    fn relay_event(&mut self, session: &str, at: time::OffsetDateTime, kind: EventKind) {
        if let Some(row) = incoming(Event { seq: 0, at, kind }).row {
            self.relay_row(session, row);
        }
    }

    /// Writes a note in the log of the server `session` reaches.
    fn relay_note(&mut self, session: &str, at: time::OffsetDateTime, what: &str, text: &str) {
        let row = LogRow::new(
            at,
            Dir::Note,
            format!("relay {what}"),
            Value::String(text.into()),
            false,
        );
        self.relay_row(session, row);
    }

    /// Files `row` under the server `session` reaches, naming the agent.
    ///
    /// The first row of a connection is preceded by the note that it connected.
    fn relay_row(&mut self, session: &str, mut row: LogRow) {
        let Some(agent) = self.gateway.traffic.agents.get_mut(session) else {
            return;
        };
        let first = !std::mem::replace(&mut agent.announced, true);
        let who = match &agent.version {
            Some(version) => format!("{} {version}", agent.name),
            None => agent.name.clone(),
        };
        row.agent = Some(agent.name.clone());
        let id = agent.server_id.clone();
        let at = row.at;
        let Some(position) = self.server_index(&id) else {
            return;
        };
        if first {
            let mut note = LogRow::new(
                at,
                Dir::Note,
                "relay connected".into(),
                Value::String(format!("{who} connected through the gateway")),
                false,
            );
            note.agent.clone_from(&row.agent);
            self.append_log(position, note);
        }
        self.append_log(position, row);
    }
}
