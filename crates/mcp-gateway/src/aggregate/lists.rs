//! The lists of every server put together, and whose each resource is.

use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use futures::future::join_all;
use serde_json::Value;

use super::member::Member;
use super::members::Members;
use crate::merge::{self, Owners};

/// Which list is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ListKind {
    Tools,
    Prompts,
    Resources,
    ResourceTemplates,
}

impl ListKind {
    /// Returns the kind that `method` lists, if it lists one.
    pub(super) fn of_method(method: &str) -> Option<Self> {
        [
            Self::Tools,
            Self::Prompts,
            Self::Resources,
            Self::ResourceTemplates,
        ]
        .into_iter()
        .find(|kind| kind.method() == method)
    }

    /// Returns the method that asks for the list.
    pub(super) fn method(self) -> &'static str {
        match self {
            Self::Tools => "tools/list",
            Self::Prompts => "prompts/list",
            Self::Resources => "resources/list",
            Self::ResourceTemplates => "resources/templates/list",
        }
    }

    /// Returns the field of the result that holds the items.
    pub(super) fn field(self) -> &'static str {
        match self {
            Self::Tools => "tools",
            Self::Prompts => "prompts",
            Self::Resources => "resources",
            Self::ResourceTemplates => "resourceTemplates",
        }
    }

    /// Returns the capability of a server that has the list.
    fn capability(self) -> &'static str {
        match self {
            Self::Tools => "tools",
            Self::Prompts => "prompts",
            Self::Resources | Self::ResourceTemplates => "resources",
        }
    }
}

/// Whose each resource is, as far as the servers' lists have said.
#[derive(Default)]
pub(super) struct MergedLists {
    owners: Mutex<Owners>,
    /// Whether the resource lists were read since the agent connected.
    ///
    /// A read of a URI the agent never listed looks for its server there. It
    /// is held while they are read, so reads that arrive together wait.
    read: tokio::sync::Mutex<bool>,
    /// Whether a list failed while the lists were read; they are read again.
    failed: AtomicBool,
}

impl MergedLists {
    /// Returns the list of every server that can have one, put together.
    ///
    /// A server that fails is left out of the list, and told so in its log.
    pub(super) async fn read(&self, members: &Members, kind: ListKind) -> Vec<Value> {
        let asking = members
            .up()
            .filter(|(_, member)| member.has_capability(kind.capability()))
            .map(|(index, member)| async move { (member, members.all_pages(index, kind).await) });
        let mut merged = Vec::new();
        let mut listed: Vec<(String, Vec<String>)> = Vec::new();
        // What a server before already listed: a URI or template two servers
        // hold is the first one's to serve, and is listed once.
        let mut seen = HashSet::new();
        for (member, pages) in join_all(asking).await {
            let items = match pages {
                Ok(items) => items,
                Err(why) => {
                    self.failed.store(true, Ordering::SeqCst);
                    member.log.line(&format!(
                        "{} failed, so this server is left out of the list: {why}",
                        kind.method()
                    ));
                    continue;
                }
            };
            self.forget(member.namespace(), kind);
            if kind == ListKind::Resources {
                let uris = items
                    .iter()
                    .filter_map(|item| Some(item.get("uri")?.as_str()?.to_owned()));
                listed.push((member.namespace().to_owned(), uris.collect()));
            }
            merged.extend(
                items
                    .into_iter()
                    .filter_map(|item| self.at_the_root(member, kind, item, &mut seen)),
            );
        }
        for (uri, namespace) in Owners::clashes(&listed) {
            if let Some(index) = members.index_of(&namespace) {
                members[index].log.line(&format!(
                    "{uri} is also listed by a server before this one, which serves it at the root"
                ));
            }
        }
        merged
    }

    /// Forgets what `namespace` listed, before it lists it again.
    fn forget(&self, namespace: &str, kind: ListKind) {
        if let Ok(mut owners) = self.owners.lock() {
            match kind {
                ListKind::Resources => owners.forget_uris(namespace),
                ListKind::ResourceTemplates => owners.forget_templates(namespace),
                ListKind::Tools | ListKind::Prompts => {}
            }
        }
    }

    /// Returns one item of `member`'s as the root lists it.
    ///
    /// It is `None` for an item with no name, or a name too long for the
    /// root, and for one in `seen`: a server before lists it already.
    fn at_the_root(
        &self,
        member: &Member,
        kind: ListKind,
        mut item: Value,
        seen: &mut HashSet<String>,
    ) -> Option<Value> {
        let namespace = member.namespace();
        let is_new = match kind {
            ListKind::Tools | ListKind::Prompts => {
                let name = item.get("name")?.as_str()?;
                let Some(merged) = merge::prefixed(namespace, name) else {
                    member
                        .log
                        .line(&format!("a name is too long to list at the root: {name}"));
                    return None;
                };
                item["name"] = Value::String(merged);
                true
            }
            ListKind::Resources => item.get("uri").and_then(Value::as_str).is_none_or(|uri| {
                if let Ok(mut owners) = self.owners.lock() {
                    owners.uri(namespace, uri);
                }
                seen.insert(uri.to_owned())
            }),
            ListKind::ResourceTemplates => item
                .get("uriTemplate")
                .and_then(Value::as_str)
                .is_none_or(|template| {
                    if let Ok(mut owners) = self.owners.lock() {
                        owners.template(namespace, template);
                    }
                    seen.insert(template.to_owned())
                }),
        };
        is_new.then_some(item)
    }

    /// Reads the resource lists once, so an owner can be found for a URI.
    async fn ensure_read(&self, members: &Members) {
        let mut read = self.read.lock().await;
        if *read {
            return;
        }
        self.failed.store(false, Ordering::SeqCst);
        self.read(members, ListKind::Resources).await;
        self.read(members, ListKind::ResourceTemplates).await;
        // A list that failed is asked again by the next read that needs it.
        *read = !self.failed.load(Ordering::SeqCst);
    }

    /// Returns the server that serves `uri`.
    ///
    /// The lists are read once to look for it when nothing listed it yet.
    pub(super) async fn owner_of(&self, members: &Members, uri: &str) -> Option<usize> {
        if let Some(index) = self.known_owner(members, uri) {
            return Some(index);
        }
        self.ensure_read(members).await;
        self.known_owner(members, uri)
    }

    /// Returns the server that serves `uri`, as far as is known now.
    fn known_owner(&self, members: &Members, uri: &str) -> Option<usize> {
        let owners = self.owners.lock().ok()?;
        members.index_of(owners.owner(uri, &members.namespaces())?)
    }

    /// Notes the resources a tool of `namespace` pointed at in its result.
    pub(super) fn link(&self, namespace: &str, result: &Value) {
        if let Ok(mut owners) = self.owners.lock() {
            for uri in merge::uris_in_result(result) {
                owners.link(namespace, &uri);
            }
        }
    }
}
