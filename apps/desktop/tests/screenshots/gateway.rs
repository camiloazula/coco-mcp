//! Headless flow for the gateway.
//!
//! An agent reaches the mock server through it. What it sends and gets back
//! lands in the server's log under its name, and what is changed in Settings
//! reaches the running gateway.

use std::time::Duration;

use coco_mcp::bridge::Bridge;
use coco_mcp::gateway::GatewayStatus;
use coco_mcp::state::{AppState, Dir, Status};
use mcp_store::{CallKind, CallRecord, CallStatus};
use reqwest::Method;
use serde_json::{Value, json};

use crate::protocol::{Live, live};

/// What an agent got back from the gateway.
struct Answer {
    status: u16,
    session: Option<String>,
    body: String,
}

/// An agent outside the app, which reaches the gateway over HTTP.
#[derive(Clone)]
struct Agent {
    /// Its side of the conversation runs on a runtime of its own.
    bridge: Bridge,
    port: u16,
    token: String,
    /// The gateway's path it asks: a server's, or the root for all of them.
    path: &'static str,
    /// The session the gateway gave it, once it said hello.
    session: Option<String>,
}

impl Agent {
    /// Sends one request, and waits for its answer.
    fn send(&self, method: Method, body: Option<Value>) -> Answer {
        let agent = self.clone();
        futures::executor::block_on(self.bridge.run(async move {
            let client = reqwest::Client::builder().no_proxy().build().unwrap();
            let url = format!("http://127.0.0.1:{}/{}", agent.port, agent.path);
            let mut request = client
                .request(method, url)
                .bearer_auth(agent.token)
                .header("accept", "application/json, text/event-stream");
            if let Some(session) = agent.session {
                request = request.header("mcp-session-id", session);
            }
            if let Some(body) = body {
                request = request.json(&body);
            }
            let response = request.send().await.unwrap();
            Answer {
                status: response.status().as_u16(),
                session: response
                    .headers()
                    .get("mcp-session-id")
                    .and_then(|id| id.to_str().ok())
                    .map(str::to_owned),
                body: response.text().await.unwrap(),
            }
        }))
        .unwrap()
    }

    /// Asks for `method`, as request `id`.
    fn request(&self, id: u64, method: &str, params: &Value) -> Answer {
        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.send(Method::POST, Some(message))
    }

    /// Says hello as `name`, outside any session.
    fn hello(&self, name: &str, version: &str) -> Answer {
        let newcomer = Self {
            session: None,
            ..self.clone()
        };
        let params = json!({
            "protocolVersion": "2025-11-25", "capabilities": {},
            "clientInfo": {"name": name, "version": version}});
        newcomer.request(1, "initialize", &params)
    }

    /// Ends its session.
    fn leave(&self) {
        assert_eq!(self.send(Method::DELETE, None).status, 204);
    }
}

/// The app with its gateway running, and the agent that reaches it.
struct Flow {
    live: Live,
    agent: Agent,
}

/// Follows an agent through the gateway, from its first request to the last.
pub(crate) fn gateway_flow() {
    let mut flow = Flow::start();
    flow.agent_connects();
    flow.agent_calls_a_tool();
    flow.replay_is_not_the_agents();
    flow.agent_makes_other_calls();
    flow.history_holds_the_calls();
    flow.root_answers_for_every_server();
    flow.agent_leaves();
    flow.path_is_renamed();
    flow.token_is_replaced();
    flow.gateway_stops();
}

impl Flow {
    /// Starts the gateway on a free port, over the mock server.
    fn start() -> Self {
        let mut live = live(&["--schema", "v1"], None);
        let port = {
            let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            free.local_addr().unwrap().port()
        };
        // A port below the unprivileged range is refused, and nothing starts.
        live.cx.update(|cx| {
            live.state.update(cx, |state, cx| {
                assert!(state.gateway_set_port(80, cx).is_err());
                assert_eq!(state.gateway.status, GatewayStatus::Off);
                state.gateway_set_port(port, cx).unwrap();
                state.gateway_set_on(true, cx);
            });
        });
        live.wait("the gateway listens", |state| {
            matches!(state.gateway.status, GatewayStatus::Running(_))
        });
        let token = live
            .cx
            .update(|cx| live.state.read(cx).gateway.token().map(str::to_owned))
            .expect("the gateway made its token");
        assert!(token.starts_with("coco_"));
        let agent = Agent {
            bridge: Bridge::new().unwrap(),
            port,
            token,
            path: "mock",
            session: None,
        };
        Self { live, agent }
    }

    /// Reads something off the model.
    fn read<R>(&mut self, read: impl FnOnce(&AppState) -> R) -> R {
        let state = self.live.state.clone();
        self.live.cx.update(|cx| read(state.read(cx)))
    }

    /// Returns the agent and the method of every row of an agent's traffic.
    fn agent_rows(&mut self) -> Vec<(String, String)> {
        self.read(|state| {
            state.servers[0]
                .log
                .rows()
                .iter()
                .filter_map(|row| Some((row.agent.clone()?, row.method.clone())))
                .collect()
        })
    }

    /// Lets the agent in by its token, and knows it by name.
    fn agent_connects(&mut self) {
        // Nobody gets in without the token.
        let stranger = Agent {
            token: "wrong".into(),
            ..self.agent.clone()
        };
        assert_eq!(stranger.send(Method::POST, None).status, 401);

        let answer = self.agent.hello("flow-agent", "1.0");
        assert_eq!(answer.status, 200);
        assert!(answer.body.contains("mcp-mockserver"), "{}", answer.body);
        self.agent.session = Some(answer.session.expect("a session id"));
        self.live.wait("the agent is known by name", |state| {
            state
                .gateway
                .traffic
                .agents
                .values()
                .any(|agent| agent.name == "flow-agent")
        });
        let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        let sent = self.agent.send(Method::POST, Some(note));
        assert_eq!(sent.status, 202);
    }

    /// Answers the agent's call, and logs it under its name.
    fn agent_calls_a_tool(&mut self) {
        let echo = json!({"name": "echo", "arguments": {"text": "through the gateway"}});
        let echoed = self.agent.request(2, "tools/call", &echo);
        assert!(
            echoed.body.contains("through the gateway"),
            "{}",
            echoed.body
        );
        self.live.wait("the traffic is in the log", |state| {
            let rows = state.servers[0].log.rows();
            rows.iter()
                .any(|row| row.agent.is_some() && row.method == "tools/call" && row.dir == Dir::Out)
                && rows
                    .iter()
                    .any(|row| row.agent.is_some() && row.body.contains("through the gateway"))
        });
        assert!(self.read(|state| state.servers[0].log.has_agents()));
        // Coco's own connection to the server is untouched.
        assert_eq!(
            self.read(|state| state.servers[0].status.clone()),
            Status::Connected
        );
        assert!(
            self.agent_rows()
                .iter()
                .all(|(agent, _)| agent == "flow-agent")
        );
    }

    /// Records the call under the agent's name, and a replay as Coco's own.
    fn replay_is_not_the_agents(&mut self) {
        self.live.wait("the agent's call is in History", |state| {
            is_in_history(state, "echo", "flow-agent")
        });
        let record = self.read(|state| agent_call(state, "echo").clone());
        assert_eq!(record.args, json!({"text": "through the gateway"}));
        assert_eq!(record.status, CallStatus::Ok);
        assert!(
            record
                .result
                .as_ref()
                .is_some_and(|result| result.to_string().contains("through the gateway"))
        );
        let before = self.read(|state| state.servers[0].history.calls().len());
        let live = &mut self.live;
        live.cx
            .update(|cx| live.state.update(cx, |state, cx| state.replay(&record, cx)));
        live.wait("the replay is recorded as Coco's own call", |state| {
            let calls = state.servers[0].history.calls();
            calls.len() == before + 1 && calls[0].agent.is_none() && calls[0].name == "echo"
        });
    }

    /// Records a resource read, a prompt and a read the server refuses.
    fn agent_makes_other_calls(&mut self) {
        let agent = &self.agent;
        agent.request(10, "resources/read", &json!({"uri": "mock://text/hello"}));
        let greet = json!({"name": "greet", "arguments": {"name": "Ada"}});
        agent.request(11, "prompts/get", &greet);
        agent.request(12, "resources/read", &json!({"uri": "mock://nope"}));
        self.live.wait(
            "the read, the prompt and the refusal are in History",
            |state| {
                ["mock://text/hello", "greet", "mock://nope"]
                    .iter()
                    .all(|name| is_in_history(state, name, "flow-agent"))
            },
        );
    }

    /// Records them as Coco records its own calls.
    ///
    /// The arguments of a read are its URI. A refusal is a failure with its
    /// code and message.
    fn history_holds_the_calls(&mut self) {
        self.read(|state| {
            let hello = agent_call(state, "mock://text/hello");
            assert_eq!(hello.kind, CallKind::Resource);
            assert_eq!(hello.args, json!("mock://text/hello"));
            assert_eq!(hello.status, CallStatus::Ok);
            let greet = agent_call(state, "greet");
            assert_eq!(greet.kind, CallKind::Prompt);
            assert_eq!(greet.args, json!({"name": "Ada"}));
            let refused = agent_call(state, "mock://nope");
            assert_eq!(refused.status, CallStatus::Failed);
            assert!(
                refused
                    .error
                    .as_deref()
                    .is_some_and(|error| error.starts_with("server error -")),
                "{:?}",
                refused.error
            );
            // Not a call: the agent's handshake and its notifications.
            let calls = state.servers[0].history.calls();
            assert!(calls.iter().all(|call| call.name != "initialize"));
        });
    }

    /// Answers for every server as one at the root, names in front.
    fn root_answers_for_every_server(&mut self) {
        let mut root = Agent {
            path: "",
            session: None,
            ..self.agent.clone()
        };
        let answer = root.hello("root-agent", "2.0");
        assert_eq!(answer.status, 200, "{}", answer.body);
        assert!(answer.body.contains("coco-mcp-gateway"), "{}", answer.body);
        root.session = Some(answer.session.expect("a root session"));
        let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
        let tools = root.send(Method::POST, Some(list));
        assert!(tools.body.contains("mock__echo"), "{}", tools.body);
        let echo = json!({"name": "mock__echo", "arguments": {"text": "through the root"}});
        let echoed = root.request(3, "tools/call", &echo);
        assert!(echoed.body.contains("through the root"), "{}", echoed.body);
        self.live
            .wait("the root agent is in the log under its name", |state| {
                state.servers[0].log.rows().iter().any(|row| {
                    row.agent.as_deref() == Some("root-agent") && row.method == "tools/call"
                })
            });
        self.live.wait(
            "the root agent's call is in History as the server knows it",
            |state| is_in_history(state, "echo", "root-agent"),
        );
        // Two connections, whatever the number of servers each reaches.
        assert_eq!(self.read(|state| state.gateway.agent_count()), 2);
        root.leave();
        self.live.wait("the root agent is gone", |state| {
            state.gateway.agent_count() == 1
        });
    }

    /// Logs the end of the agent's session.
    fn agent_leaves(&mut self) {
        self.agent.leave();
        self.agent.session = None;
        self.live.wait("the agent is gone", |state| {
            state.gateway.traffic.agents.is_empty()
        });
        assert!(
            self.agent_rows()
                .iter()
                .any(|(_, method)| method == "relay disconnected")
        );
    }

    /// Moves a server to another path while the gateway runs.
    fn path_is_renamed(&mut self) {
        let id = self.read(|state| state.servers[0].record.id.clone());
        let live = &mut self.live;
        live.cx.update(|cx| {
            live.state.update(cx, |state, cx| {
                assert!(
                    state
                        .gateway_set_server(&id, None, Some("not a path!"), cx)
                        .is_err()
                );
                state
                    .gateway_set_server(&id, None, Some("renamed"), cx)
                    .unwrap();
            });
        });
        let old = self.agent.clone();
        self.agent.path = "renamed";
        let mut status = 0;
        for _ in 0..80 {
            status = self.agent.hello("flow-agent", "1.0").status;
            if status == 200 {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(status, 200, "the new path answers");
        let status = old.hello("flow-agent", "1.0").status;
        assert_eq!(status, 404, "the old one does not");
    }

    /// Replaces the token while an agent is connected.
    ///
    /// The gateway comes back on the same port, and only the new token gets
    /// in. The agent is the one that just said hello on the new path.
    fn token_is_replaced(&mut self) {
        let old = self.agent.clone();
        let live = &mut self.live;
        live.cx.update(|cx| {
            live.state.update(cx, AppState::gateway_regenerate_token);
        });
        live.wait("the gateway restarts with a new token", |state| {
            matches!(state.gateway.status, GatewayStatus::Running(_))
                && state
                    .gateway
                    .token()
                    .is_some_and(|token| token != old.token)
        });
        self.agent.token = self
            .read(|state| state.gateway.token().map(str::to_owned))
            .unwrap();
        let stale = old.hello("flow-agent", "1.0");
        assert_eq!(stale.status, 401, "the old token is turned away");
        let fresh = self.agent.hello("flow-agent", "1.0");
        assert_eq!(fresh.status, 200, "{}", fresh.body);
        let status = self.read(|state| state.gateway.status.clone());
        let port = self.agent.port;
        assert!(
            matches!(status, GatewayStatus::Running(addr) if addr.port() == port),
            "{status:?}"
        );
    }

    /// Stops the gateway, after which nothing listens.
    fn gateway_stops(&mut self) {
        let live = &mut self.live;
        live.cx.update(|cx| {
            live.state
                .update(cx, |state, cx| state.gateway_set_on(false, cx));
        });
        assert_eq!(
            self.read(|state| state.gateway.status.clone()),
            GatewayStatus::Off
        );
        let port = self.agent.port;
        let refused = futures::executor::block_on(self.agent.bridge.run(async move {
            let client = reqwest::Client::builder().no_proxy().build().unwrap();
            for _ in 0..80 {
                let request = client.get(format!("http://127.0.0.1:{port}/mock"));
                if request.send().await.is_err() {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            false
        }));
        assert_eq!(refused, Some(true), "the port is closed");
    }
}

/// Whether the call `name` is in History as made by `agent`.
fn is_in_history(state: &AppState, name: &str, agent: &str) -> bool {
    state.servers[0]
        .history
        .calls()
        .iter()
        .any(|call| call.name == name && call.agent.as_deref() == Some(agent))
}

/// Returns the call `name` that an agent made.
fn agent_call<'a>(state: &'a AppState, name: &str) -> &'a CallRecord {
    state.servers[0]
        .history
        .calls()
        .iter()
        .find(|call| call.name == name && call.agent.is_some())
        .unwrap()
}
