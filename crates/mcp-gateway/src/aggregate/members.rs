//! The servers behind the root, and the gateway's own questions to them.

use std::ops::Index;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use super::lists::ListKind;
use super::member::{AskError, Member, Waiter, result_of};

/// How long a server may take to answer a question of the gateway's.
const ASK_TIMEOUT: Duration = Duration::from_secs(30);

/// Pages of one list read before giving up on it.
const MAX_PAGES: usize = 100;

/// The servers one agent reaches at the root, in the order they are tried.
pub(super) struct Members {
    all: Vec<Member>,
    /// The number of the gateway's next question.
    next: AtomicU64,
    /// Cancelled when the agent's connection ends.
    ended: CancellationToken,
}

impl Index<usize> for Members {
    type Output = Member;

    fn index(&self, index: usize) -> &Member {
        &self.all[index]
    }
}

impl Members {
    /// Creates the members of a connection that `ended` ends.
    pub(super) fn new(all: Vec<Member>, ended: CancellationToken) -> Self {
        Self {
            all,
            next: AtomicU64::new(1),
            ended,
        }
    }

    /// Returns every server, also those that are gone.
    pub(super) fn all(&self) -> &[Member] {
        &self.all
    }

    /// Returns the servers that can still be asked, each with its index.
    pub(super) fn up(&self) -> impl Iterator<Item = (usize, &Member)> {
        self.all
            .iter()
            .enumerate()
            .filter(|(_, member)| member.is_up())
    }

    /// Returns the namespaces of the servers that can still be asked.
    pub(super) fn namespaces(&self) -> Vec<&str> {
        self.up().map(|(_, member)| member.namespace()).collect()
    }

    /// Returns the index of the server called `namespace`.
    pub(super) fn index_of(&self, namespace: &str) -> Option<usize> {
        self.all
            .iter()
            .position(|member| member.namespace() == namespace)
    }

    /// Asks one server a question of the gateway's own.
    pub(super) async fn ask(
        &self,
        index: usize,
        method: &str,
        params: &Value,
    ) -> Result<Value, AskError> {
        let member = &self.all[index];
        let id = json!(format!("coco:{}", self.next.fetch_add(1, Ordering::SeqCst)));
        let (sender, answer) = oneshot::channel();
        member
            .ask(&id, method, params, Waiter::Gateway(sender))
            .await?;
        let answered = tokio::select! {
            () = self.ended.cancelled() => Err(AskError::AgentLeft),
            answer = tokio::time::timeout(ASK_TIMEOUT, answer) => {
                answer.map_err(|_| AskError::NoAnswer)
            }
        };
        match answered {
            Ok(answer) => result_of(&answer.map_err(|_| AskError::WentAway)?, "it refused"),
            Err(error) => {
                member.take_waiting(&id);
                Err(error)
            }
        }
    }

    /// Returns every page of one server's list of `kind`.
    pub(super) async fn all_pages(
        &self,
        index: usize,
        kind: ListKind,
    ) -> Result<Vec<Value>, AskError> {
        let mut items = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let params = match &cursor {
                Some(cursor) => json!({"cursor": cursor}),
                None => json!({}),
            };
            let page = self.ask(index, kind.method(), &params).await?;
            if let Some(found) = page.get(kind.field()).and_then(Value::as_array) {
                items.extend(found.iter().cloned());
            }
            cursor = page
                .get("nextCursor")
                .and_then(Value::as_str)
                .map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        Ok(items)
    }
}
