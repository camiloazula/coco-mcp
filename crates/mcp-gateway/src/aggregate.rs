//! The root: every included server merged into one, for an agent that connects
//! once.
//!
//! Where a path relays one server unchanged, this one answers the agent as a
//! server of its own and speaks to each real server as a client. It does
//! therefore interpret the protocol, and only as far as merging needs.
//!
//! - Tools and prompts are listed as `namespace__name` and routed by that
//!   prefix. Resources keep the URIs their server sent and are routed to the
//!   server that listed them, linked them in a tool result, or has a template
//!   for them.
//! - A request goes to one server under the agent's own id, so what comes back
//!   is the server's answer to it. What the server asks of the agent (sampling,
//!   roots, elicitation) carries an id that says which server asked, and the
//!   agent's answer goes back to that one.
//! - Lists are asked of every server and put together; a server that fails is
//!   left out of the answer, not the answer left out.
//!
//! Only the `initialize` handshake is spoken: an agent that asks
//! `server/discover` is told the method is not there and falls back to it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use async_trait::async_trait;
use futures::future::join_all;
use serde_json::{Value, json};
use tokio::sync::{Semaphore, mpsc};
use tokio_util::sync::CancellationToken;

use crate::frame::{Kind, client_info, id_key, kind};
use crate::merge;
use crate::observe::{ConnectionLog, Observer};
use crate::relay::{Posted, Session};
use crate::rpc::{INTERNAL_ERROR, INVALID_REQUEST, METHOD_NOT_FOUND, Refusal, failure, success};
use crate::server::RelayServer;
use crate::streams::Streams;
use crate::upstream::{Frame, RequestContext, UpstreamError};

mod ids;
mod lists;
mod member;
mod members;
mod route;

use lists::{ListKind, MergedLists};
use member::{DEFAULT_VERSION, Member, Waiter, Waiting};
use members::Members;
use route::Target;

/// What the gateway calls itself to the agent.
const NAME: &str = "coco-mcp-gateway";

/// Requests one agent may have being answered at once.
const MAX_INFLIGHT: usize = 256;

/// The root, for one agent.
pub(crate) struct Aggregate {
    /// Itself, for the tasks that answer the agent's requests.
    me: Weak<Aggregate>,
    id: String,
    members: Members,
    streams: Streams,
    lists: MergedLists,
    /// Which server each forwarded request went to, by the agent's id.
    inflight: Mutex<HashMap<String, usize>>,
    /// Places for requests being answered.
    places: Arc<Semaphore>,
    ended: CancellationToken,
}

impl Aggregate {
    /// Opens every server for an agent that sent `initialize`, and answers it.
    ///
    /// A server that cannot be opened is left out and says so in its log;
    /// with none opened, there is no root to offer.
    pub(crate) async fn open(
        id: String,
        servers: &[RelayServer],
        initialize: &Value,
        observer: &Arc<dyn Observer>,
    ) -> Result<(Arc<Self>, Value), UpstreamError> {
        let params = initialize.get("params").cloned().unwrap_or(Value::Null);
        let agent = client_info(initialize);
        let opening = servers.iter().map(|server| {
            let log = ConnectionLog::new(observer.clone(), &server.namespace, &id);
            Member::open(&*server.connector, &params, agent.clone(), log)
        });
        let (members, incoming): (Vec<_>, Vec<_>) =
            join_all(opening).await.into_iter().flatten().unzip();
        if members.is_empty() {
            return Err(UpstreamError::Failed(
                "none of the servers could be opened".into(),
            ));
        }
        let result = handshake_result(&params, &members);
        let ended = CancellationToken::new();
        let aggregate = Arc::new_cyclic(|me| Self {
            me: me.clone(),
            id,
            members: Members::new(members, ended.clone()),
            streams: Streams::new(),
            lists: MergedLists::default(),
            inflight: Mutex::new(HashMap::new()),
            places: Arc::new(Semaphore::new(MAX_INFLIGHT)),
            ended,
        });
        for (index, messages) in incoming.into_iter().enumerate() {
            tokio::spawn(aggregate.clone().pump(index, messages));
        }
        Ok((aggregate, result))
    }

    /// Answers a request the agent made, now or when a server has.
    async fn answer_agent(&self, id: Value, method: String, params: Value) {
        let answer = match self.answer(&id, &method, params).await {
            Ok(Some(result)) => success(&id, &result),
            // The server's answer comes back through the pump.
            Ok(None) => return,
            Err(refusal) => failure(&id, refusal),
        };
        self.streams.answer(&id_key(&id), answer).await;
    }

    /// Returns the result of a request, or `None` once it was forwarded.
    async fn answer(
        &self,
        id: &Value,
        method: &str,
        params: Value,
    ) -> Result<Option<Value>, Refusal> {
        if ids::is_reserved(id) {
            return Err(Refusal::new(
                INVALID_REQUEST,
                "Ids that start with coco: or coco- are the gateway's own",
            ));
        }
        if let Some(kind) = ListKind::of_method(method) {
            let items = self.lists.read(&self.members, kind).await;
            return Ok(Some(json!({kind.field(): items})));
        }
        let target = match method {
            "ping" => return Ok(Some(json!({}))),
            "initialize" => return Err(Refusal::new(INVALID_REQUEST, "already initialized")),
            "logging/setLevel" => {
                self.set_log_level(&params).await;
                return Ok(Some(json!({})));
            }
            "tools/call" | "prompts/get" => route::by_name(&self.members, params)?,
            "resources/read" | "resources/subscribe" | "resources/unsubscribe" => {
                route::by_uri(&self.members, &self.lists, params).await?
            }
            "completion/complete" => {
                route::by_reference(&self.members, &self.lists, params).await?
            }
            _ => return Err(Refusal::new(METHOD_NOT_FOUND, "Method not found")),
        };
        self.forward(id, method, target).await?;
        Ok(None)
    }

    /// Asks every server that logs to log from this level on.
    async fn set_log_level(&self, params: &Value) {
        let asking = self
            .members
            .up()
            .filter(|(_, member)| member.has_capability("logging"))
            .map(|(index, _)| self.members.ask(index, "logging/setLevel", params));
        join_all(asking).await;
    }

    /// Forwards a request to one server, under the agent's own id.
    async fn forward(&self, id: &Value, method: &str, target: Target) -> Result<(), Refusal> {
        let Target { index, params } = target;
        if let Ok(mut inflight) = self.inflight.lock() {
            inflight.insert(id_key(id), index);
        }
        self.members[index]
            .ask(id, method, &params, Waiter::Agent)
            .await
            .map_err(|error| {
                self.take_inflight(id);
                Refusal::new(INTERNAL_ERROR, error.to_string())
            })
    }

    /// Forgets which server the agent's request `id` went to.
    fn take_inflight(&self, id: &Value) {
        if let Ok(mut inflight) = self.inflight.lock() {
            inflight.remove(&id_key(id));
        }
    }

    /// Reads what one server says until it stops.
    async fn pump(self: Arc<Self>, index: usize, mut incoming: mpsc::Receiver<Value>) {
        loop {
            let message = tokio::select! {
                () = self.ended.cancelled() => return,
                message = incoming.recv() => message,
            };
            let Some(message) = message else {
                break;
            };
            self.server_said(index, message).await;
        }
        self.member_ended(index).await;
    }

    /// Gives one message of a server's its place.
    async fn server_said(&self, index: usize, mut message: Value) {
        let member = &self.members[index];
        match kind(&message) {
            Kind::Response(id) => {
                let waiting = member.take_waiting(&id);
                member
                    .log
                    .inbound(&message, waiting.as_ref().map(|waiting| &waiting.asked));
                if let Some(waiting) = waiting {
                    self.server_answered(member, &id, waiting, message).await;
                }
                return;
            }
            // A request of the server's own: the agent answers it, and the id
            // says whose it was.
            Kind::Request(id) => {
                member.log.inbound(&message, None);
                message["id"] = ids::for_agent(index, &id);
            }
            Kind::Notification | Kind::Other => {
                member.log.inbound(&message, None);
                // A server that gives up on a request of its own names it by
                // the id it used. The agent knows it by the id it was sent.
                if message["method"] == "notifications/cancelled"
                    && let Some(request) = message["params"].get("requestId").cloned()
                {
                    message["params"]["requestId"] = ids::for_agent(index, &request);
                }
            }
        }
        self.streams.unsolicited(message).await;
    }

    /// Hands a server's response to whoever waited for it.
    async fn server_answered(&self, member: &Member, id: &Value, waiting: Waiting, message: Value) {
        match waiting.waiter {
            Waiter::Gateway(sender) => {
                let _ = sender.send(message);
            }
            Waiter::Agent => {
                if waiting.asked.is_for("tools/call")
                    && let Some(result) = message.get("result")
                {
                    self.lists.link(member.namespace(), result);
                }
                self.take_inflight(id);
                self.streams.answer(&id_key(id), message).await;
            }
        }
    }

    /// Answers what waited on a server that ended its session with an error.
    ///
    /// With no server left the root is over.
    async fn member_ended(&self, index: usize) {
        let member = &self.members[index];
        if !member.mark_down() {
            return;
        }
        member.log.closed("the server ended the session");
        if let Ok(mut inflight) = self.inflight.lock() {
            inflight.retain(|_, at| *at != index);
        }
        for key in member.abandon_waiting() {
            let id: Value = serde_json::from_str(&key).unwrap_or(Value::Null);
            let message = format!("the server `{}` went away", member.namespace());
            let answer = failure(&id, Refusal::new(INTERNAL_ERROR, message));
            self.streams.answer(&key, answer).await;
        }
        if self.members.up().next().is_none() {
            self.close("every server ended its session").await;
        }
    }

    /// Passes on what the agent sent that is no request.
    async fn agent_said(&self, message: Value) {
        match kind(&message) {
            Kind::Response(id) => self.answer_server(&id, message).await,
            Kind::Notification => self.agent_notified(message).await,
            Kind::Request(_) | Kind::Other => {}
        }
    }

    /// Hands the agent's answer to the server that asked, under its own id.
    async fn answer_server(&self, id: &Value, mut message: Value) {
        let Some((index, own)) = ids::from_agent(id) else {
            return;
        };
        if let Some(member) = self
            .members
            .all()
            .get(index)
            .filter(|member| member.is_up())
        {
            message["id"] = own;
            let _ = member.send(message).await;
        }
    }

    /// Passes a notification on to the servers it is for.
    async fn agent_notified(&self, message: Value) {
        match message["method"].as_str() {
            // Sent to every server already, at the handshake.
            Some("notifications/initialized") => {}
            // Only the server that has the request can stop it.
            Some("notifications/cancelled") => {
                let key = message["params"]
                    .get("requestId")
                    .map(id_key)
                    .unwrap_or_default();
                let index = self
                    .inflight
                    .lock()
                    .ok()
                    .and_then(|inflight| inflight.get(&key).copied());
                if let Some(index) = index {
                    let _ = self.members[index].send(message).await;
                }
            }
            _ => {
                for (_, member) in self.members.up() {
                    let _ = member.send(message.clone()).await;
                }
            }
        }
    }
}

/// Returns the result the root answers `initialize` with.
fn handshake_result(params: &Value, members: &[Member]) -> Value {
    let requested = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_VERSION);
    let versions: Vec<&str> = members
        .iter()
        .map(|member| member.version.as_str())
        .collect();
    json!({
        "protocolVersion": merge::negotiated(requested, &versions),
        "capabilities": merge::capabilities(members.iter().map(|member| &member.capabilities)),
        "serverInfo": {"name": NAME, "version": env!("CARGO_PKG_VERSION")},
    })
}

#[async_trait]
impl Session for Aggregate {
    fn id(&self) -> &str {
        &self.id
    }

    fn namespace(&self) -> &'static str {
        ""
    }

    fn is_closed(&self) -> bool {
        self.ended.is_cancelled()
    }

    fn is_idle(&self, limit: Duration) -> bool {
        self.streams.is_idle(limit)
    }

    async fn post(&self, frame: Frame, _context: &RequestContext) -> Result<Posted, UpstreamError> {
        if self.is_closed() {
            return Err(UpstreamError::Closed);
        }
        self.streams.touch();
        let Kind::Request(id) = kind(&frame.value) else {
            self.agent_said(frame.value).await;
            return Ok(Posted::Accepted);
        };
        let messages = self.streams.register(&id_key(&id));
        if let Some(me) = self.me.upgrade() {
            let place = self.places.clone().try_acquire_owned();
            tokio::spawn(async move {
                if let Ok(_place) = place {
                    let method = frame.value["method"].as_str().unwrap_or_default();
                    let params = frame.value.get("params").cloned().unwrap_or(Value::Null);
                    me.answer_agent(id, method.to_owned(), params).await;
                } else {
                    let busy = Refusal::new(INTERNAL_ERROR, "Too many requests at once");
                    me.streams.answer(&id_key(&id), failure(&id, busy)).await;
                }
            });
        }
        Ok(Posted::Stream(messages))
    }

    fn listen(&self) -> Option<mpsc::Receiver<Value>> {
        self.streams.listen()
    }

    async fn close(&self, reason: &str) {
        if self.is_closed() {
            return;
        }
        self.ended.cancel();
        for member in self.members.all() {
            member.close(reason).await;
        }
        self.streams.clear();
    }
}
