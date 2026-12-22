//! What the mock answers to each request of the protocol.

use std::borrow::Cow;
use std::sync::atomic::Ordering;

use rmcp::model::{
    CompleteRequestParams, CompleteResult, CompletionInfo, DiscoverRequestMethod, DiscoverResult,
    ErrorCode, ErrorData, Implementation, ListResourceTemplatesResult, ListResourcesResult,
    PaginatedRequestParams, ProtocolVersion, ReadResourceRequestParams, ReadResourceResponse,
    ReadResourceResult, Reference, Resource, ResourceTemplate, ServerCapabilities, ServerInfo,
    SetLevelRequestParams, SubscribeRequestParams, SubscriptionFilter, UnsubscribeRequestParams,
};
use rmcp::service::{RequestContext, SubscriptionContext};
use rmcp::{RoleServer, ServerHandler, prompt_handler, tool_handler};

use crate::big::{BIG_KINDS, BIG_PREFIX};
use crate::server::{MockServer, level_rank};
use crate::{PAGE_SIZE, SERVER_NAME};

#[tool_handler(router = self.tool_router)]
#[prompt_handler(router = self.prompt_router)]
impl ServerHandler for MockServer {
    fn get_info(&self) -> ServerInfo {
        let schema = self.schema.as_str();
        // The version a handshake falls back to must be one the server
        // supports, or `modern_only` would still agree to a handshake.
        let version = if self.faults.modern_only {
            ProtocolVersion::V_2026_07_28
        } else {
            ProtocolVersion::V_2025_11_25
        };
        ServerInfo::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_tool_list_changed()
                .enable_resources()
                .enable_resources_subscribe()
                .enable_resources_list_changed()
                .enable_prompts()
                .enable_logging()
                .enable_completions()
                .build(),
        )
        .with_server_info(Implementation::new(SERVER_NAME, env!("CARGO_PKG_VERSION")))
        .with_instructions(format!(
            "Hermetic mock server (schema {schema}) for testing MCP clients."
        ))
        .with_protocol_version(version)
    }

    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        if self.faults.modern_only {
            Cow::Owned(vec![ProtocolVersion::V_2026_07_28])
        } else if self.faults.legacy_only || self.faults.legacy_versions {
            Cow::Borrowed(ProtocolVersion::known_up_to(&ProtocolVersion::V_2025_11_25))
        } else {
            Cow::Borrowed(ProtocolVersion::KNOWN_VERSIONS)
        }
    }

    /// Answers discovery as `rmcp` does, or refuses it under `legacy_only`.
    ///
    /// Over stdio [`RefuseDiscover`](crate::legacy::RefuseDiscover) answers
    /// first, so this matters to HTTP.
    async fn discover(
        &self,
        _context: RequestContext<RoleServer>,
    ) -> Result<DiscoverResult, ErrorData> {
        if self.faults.legacy_only {
            return Err(ErrorData::method_not_found::<DiscoverRequestMethod>());
        }
        Ok(DiscoverResult::from_server_info(
            self.supported_protocol_versions().into_owned(),
            self.get_info(),
        ))
    }

    async fn list_resources(
        &self,
        request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        if self.faults.broken_resources {
            return Err(ErrorData::internal_error("resources are unavailable", None));
        }
        if self.faults.stalled_resources {
            std::future::pending::<()>().await;
        }
        let all = self.resources();
        if !self.faults.paged_resources {
            return Ok(ListResourcesResult::with_all_items(all));
        }
        let start = match request.and_then(|request| request.cursor) {
            None => 0,
            Some(cursor) => cursor.parse::<usize>().map_err(|_| {
                ErrorData::invalid_params(format!("unknown cursor `{cursor}`"), None)
            })?,
        };
        let end = start.saturating_add(PAGE_SIZE).min(all.len());
        let page = all
            .get(start..end)
            .map(<[Resource]>::to_vec)
            .unwrap_or_default();
        let mut result = ListResourcesResult::with_all_items(page);
        result.next_cursor = (end < all.len()).then(|| end.to_string());
        Ok(result)
    }

    async fn list_resource_templates(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, ErrorData> {
        if self.faults.no_templates {
            return Err(ErrorData::new(
                ErrorCode::METHOD_NOT_FOUND,
                "resources/templates/list is not implemented",
                None,
            ));
        }
        Ok(ListResourceTemplatesResult::with_all_items(vec![
            ResourceTemplate::new("mock://item/{id}", "item")
                .with_description("An item by id")
                .with_mime_type("text/plain"),
            ResourceTemplate::new(format!("{BIG_PREFIX}{{kind}}/{{kilobytes}}"), "big")
                .with_description(
                    "About `kilobytes` of `json`, `text` or `markdown`, to try a large read",
                ),
        ]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        match self.read(&request.uri) {
            Some(contents) => Ok(ReadResourceResult::new(vec![contents]).into()),
            // `rmcp` turns the code into -32602 for a 2026-07-28 client, which
            // finds the URI in the data.
            None => Err(ErrorData::resource_not_found(
                format!("unknown resource `{}`", request.uri),
                Some(serde_json::json!({ "uri": request.uri })),
            )),
        }
    }

    async fn subscribe(
        &self,
        request: SubscribeRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<(), ErrorData> {
        if let Ok(mut subs) = self.subscriptions.lock() {
            subs.insert(request.uri);
        }
        Ok(())
    }

    async fn unsubscribe(
        &self,
        request: UnsubscribeRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<(), ErrorData> {
        if let Ok(mut subs) = self.subscriptions.lock() {
            subs.remove(&request.uri);
        }
        Ok(())
    }

    fn accepted_subscription_filter(
        &self,
        requested: &SubscriptionFilter,
    ) -> Option<SubscriptionFilter> {
        Some(requested.clone())
    }

    /// Keeps the stream's sink while it is open, for `bump` and
    /// `add_resource` to notify through.
    async fn listen(&self, context: SubscriptionContext) -> Result<(), ErrorData> {
        let id = self.next_listener.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut open) = self.listeners.lock() {
            open.push((id, context.sink().clone()));
        }
        context.cancelled().await;
        if let Ok(mut open) = self.listeners.lock() {
            open.retain(|(listening, _)| *listening != id);
        }
        Ok(())
    }

    async fn ping(&self, _context: RequestContext<RoleServer>) -> Result<(), ErrorData> {
        if self.faults.ignore_pings {
            std::future::pending::<()>().await;
        }
        Ok(())
    }

    async fn set_level(
        &self,
        request: SetLevelRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<(), ErrorData> {
        self.log_floor
            .store(level_rank(request.level), Ordering::Relaxed);
        Ok(())
    }

    /// Suggests values for an argument, filtered by what is typed.
    ///
    /// It knows the `greet` prompt's `name`, the `summarize` prompt's `style`,
    /// the item template's `id` and the kind of a large answer.
    async fn complete(
        &self,
        request: CompleteRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CompleteResult, ErrorData> {
        let candidates: &[&str] = match (&request.r#ref, request.argument.name.as_str()) {
            (Reference::Prompt(prompt), "name") if prompt.name == "greet" => {
                &["Ada", "Alan", "Grace", "Guido"]
            }
            (Reference::Prompt(prompt), "style") if prompt.name == "summarize" => {
                &["brief", "detailed"]
            }
            (Reference::Resource(template), "id") if template.uri == "mock://item/{id}" => {
                &["1", "2", "42"]
            }
            (Reference::Prompt(prompt), "kind") if prompt.name == "long" => &BIG_KINDS,
            (Reference::Resource(template), "kind") if template.uri.starts_with(BIG_PREFIX) => {
                &BIG_KINDS
            }
            _ => &[],
        };
        let typed = request.argument.value.to_lowercase();
        let values = candidates
            .iter()
            .filter(|choice| choice.to_lowercase().starts_with(&typed))
            .map(|choice| (*choice).to_owned())
            .collect();
        let info =
            CompletionInfo::new(values).map_err(|error| ErrorData::internal_error(error, None))?;
        Ok(CompleteResult::new(info))
    }
}
