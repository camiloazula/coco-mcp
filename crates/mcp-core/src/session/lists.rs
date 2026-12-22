//! Reading the server's lists into a snapshot.

use std::time::Duration;

use rmcp::model::{
    ClientRequest, ErrorCode, ListPromptsRequest, ListResourceTemplatesRequest,
    ListResourcesRequest, ListToolsRequest, PaginatedRequestParams, Prompt, Resource,
    ResourceTemplate, ServerResult, Tool,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::RequestControl;
use super::requests::{Requests, unexpected_response};
use crate::event::ListKind;
use crate::snapshot::{ListFailure, Snapshot, list_method};
use crate::{Error, Result};

/// The most pages one list is read through before it is given up as endless.
///
/// A server that always answers with a `nextCursor` would otherwise keep a
/// snapshot from finishing, and grow it without bound.
pub const MAX_LIST_PAGES: usize = 1_000;

/// The items of one page of a list, and the next page's cursor.
type Page<T> = (Vec<T>, Option<String>);

/// Reads the lists of one snapshot, and keeps how they went.
struct Lists<'a> {
    requests: &'a Requests,
    failures: Vec<ListFailure>,
    /// The request timeout a list ran out of; no list is requested after it.
    timed_out: Option<Duration>,
}

/// Returns everything the server advertises.
pub(super) async fn snapshot(requests: &Requests) -> Result<Snapshot> {
    let info = requests
        .server_info()
        .ok_or_else(|| Error::Transport("no server info".into()))?;
    let said = |key: &str| info.get(key).cloned().unwrap_or(Value::Null);
    let mut lists = Lists::new(requests);
    let (mut tools, mut resources) = (Vec::new(), Vec::new());
    let (mut resource_templates, mut prompts) = (Vec::new(), Vec::new());
    if requests.has_capability("tools") {
        tools = lists.tools().await?;
    }
    if requests.has_capability("resources") {
        resources = lists.resources().await?;
        resource_templates = lists.resource_templates().await?;
    }
    if requests.has_capability("prompts") {
        prompts = lists.prompts().await?;
    }
    let taken_at = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|error| Error::Transport(error.to_string()))?;
    Ok(serde_json::from_value(json!({
        "protocolVersion": said("protocolVersion"),
        "serverInfo": said("serverInfo"),
        "capabilities": said("capabilities"),
        "instructions": said("instructions"),
        "tools": tools,
        "resources": resources,
        "resourceTemplates": resource_templates,
        "prompts": prompts,
        "listFailures": lists.failures,
        "takenAt": taken_at,
    }))?)
}

/// Returns `snapshot` with its lists of `kind` read again.
pub(super) async fn relist(
    requests: &Requests,
    snapshot: &Snapshot,
    kind: ListKind,
) -> Result<Snapshot> {
    let mut lists = Lists::new(requests);
    let mut next = snapshot.clone();
    let methods: &[&str] = match kind {
        ListKind::Tools => &[list_method::TOOLS],
        ListKind::Resources => &[list_method::RESOURCES, list_method::RESOURCE_TEMPLATES],
        ListKind::Prompts => &[list_method::PROMPTS],
    };
    next.list_failures
        .retain(|failure| !methods.contains(&failure.method.as_str()));
    match kind {
        ListKind::Tools if requests.has_capability("tools") => {
            next.tools = converted(lists.tools().await?)?;
        }
        ListKind::Resources if requests.has_capability("resources") => {
            let resources = lists.resources().await?;
            let templates = lists.resource_templates().await?;
            next.resources = converted(resources)?;
            next.resource_templates = converted(templates)?;
        }
        ListKind::Prompts if requests.has_capability("prompts") => {
            next.prompts = converted(lists.prompts().await?)?;
        }
        _ => {}
    }
    next.list_failures.extend(lists.failures);
    next.taken_at = OffsetDateTime::now_utc();
    Ok(next)
}

impl<'a> Lists<'a> {
    /// Creates a reader that no list has failed yet.
    fn new(requests: &'a Requests) -> Self {
        Self {
            requests,
            failures: Vec::new(),
            timed_out: None,
        }
    }

    /// Returns the tools, or none if their list failed.
    async fn tools(&mut self) -> Result<Vec<Tool>> {
        let pages = all_pages(
            self.requests,
            |params| ClientRequest::ListToolsRequest(ListToolsRequest::with_param(params)),
            |answer| match answer {
                ServerResult::ListToolsResult(page) => Some((page.tools, page.next_cursor)),
                _ => None,
            },
        );
        self.record(list_method::TOOLS, pages).await
    }

    /// Returns the resources, or none if their list failed.
    async fn resources(&mut self) -> Result<Vec<Resource>> {
        let pages = all_pages(
            self.requests,
            |params| ClientRequest::ListResourcesRequest(ListResourcesRequest::with_param(params)),
            |answer| match answer {
                ServerResult::ListResourcesResult(page) => Some((page.resources, page.next_cursor)),
                _ => None,
            },
        );
        self.record(list_method::RESOURCES, pages).await
    }

    /// Returns the resource templates, or none if their list failed.
    async fn resource_templates(&mut self) -> Result<Vec<ResourceTemplate>> {
        let pages = all_pages(
            self.requests,
            |params| {
                ClientRequest::ListResourceTemplatesRequest(
                    ListResourceTemplatesRequest::with_param(params),
                )
            },
            |answer| match answer {
                ServerResult::ListResourceTemplatesResult(page) => {
                    Some((page.resource_templates, page.next_cursor))
                }
                _ => None,
            },
        );
        self.record(list_method::RESOURCE_TEMPLATES, pages).await
    }

    /// Returns the prompts, or none if their list failed.
    async fn prompts(&mut self) -> Result<Vec<Prompt>> {
        let pages = all_pages(
            self.requests,
            |params| ClientRequest::ListPromptsRequest(ListPromptsRequest::with_param(params)),
            |answer| match answer {
                ServerResult::ListPromptsResult(page) => Some((page.prompts, page.next_cursor)),
                _ => None,
            },
        );
        self.record(list_method::PROMPTS, pages).await
    }

    /// Returns the items `pages` reads, and records why it could not.
    ///
    /// A server that answers method-not-found does not implement the list,
    /// which is an empty list rather than a fault. Any other error leaves
    /// the list empty, so one broken list does not hide the others. Only a
    /// closed connection fails, since nothing further can be listed.
    ///
    /// After a list timed out, `pages` is dropped unpolled, so its request
    /// is never sent, and the list is recorded as not requested. A server
    /// that stopped answering would otherwise hold the snapshot for one full
    /// timeout per list.
    async fn record<T>(
        &mut self,
        method: &'static str,
        pages: impl Future<Output = Result<Vec<T>>>,
    ) -> Result<Vec<T>> {
        let error = match self.timed_out {
            Some(limit) => {
                format!("not requested: an earlier list timed out after {limit:?}")
            }
            None => match pages.await {
                Ok(items) => return Ok(items),
                Err(Error::Server { code, .. })
                    if code == i64::from(ErrorCode::METHOD_NOT_FOUND.0) =>
                {
                    return Ok(Vec::new());
                }
                Err(Error::Closed) => return Err(Error::Closed),
                Err(error) => {
                    if let Error::Timeout(limit) = error {
                        self.timed_out = Some(limit);
                    }
                    error.to_string()
                }
            },
        };
        self.failures.push(ListFailure {
            method: method.to_owned(),
            error,
        });
        Ok(Vec::new())
    }
}

/// Returns every page of one list, as the server has it now.
///
/// `rmcp`'s own list helpers answer from a cache, and hand back a stale copy
/// when the server fails. A debugger shows what the server says now, so the
/// pages are asked for directly.
async fn all_pages<T>(
    requests: &Requests,
    request: fn(PaginatedRequestParams) -> ClientRequest,
    page: fn(ServerResult) -> Option<Page<T>>,
) -> Result<Vec<T>> {
    let mut items = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_LIST_PAGES {
        let params = PaginatedRequestParams::default().with_cursor(cursor.clone());
        let answer = requests
            .send(request(params), &RequestControl::new())
            .await?;
        let (more, next) = page(answer).ok_or_else(unexpected_response)?;
        items.extend(more);
        match next {
            Some(next) if cursor.as_deref() == Some(next.as_str()) => {
                return Err(Error::Transport(
                    "the server answered a page with its own cursor".into(),
                ));
            }
            Some(next) => cursor = Some(next),
            None => return Ok(items),
        }
    }
    Err(Error::Transport(format!(
        "the list did not end after {MAX_LIST_PAGES} pages"
    )))
}

/// Converts rmcp's list items to the snapshot's own, through their JSON.
fn converted<T: Serialize, U: DeserializeOwned>(items: Vec<T>) -> Result<Vec<U>> {
    Ok(serde_json::from_value(serde_json::to_value(items)?)?)
}
