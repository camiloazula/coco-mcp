//! Which server a request of the agent's is for.

use serde_json::{Value, json};

use super::lists::MergedLists;
use super::members::Members;
use crate::merge;
use crate::rpc::{INTERNAL_ERROR, INVALID_PARAMS, RESOURCE_NOT_FOUND, Refusal};

/// The server a request goes to, and its params as that server knows them.
pub(super) struct Target {
    pub(super) index: usize,
    pub(super) params: Value,
}

/// Returns the target of `tools/call` or `prompts/get`: its name says which.
pub(super) fn by_name(members: &Members, mut params: Value) -> Result<Target, Refusal> {
    let Some(merged) = text(&params, "name") else {
        return Err(Refusal::new(INVALID_PARAMS, "No name was given"));
    };
    let unknown = || {
        format!(
            "Unknown name `{merged}`: names here are `<server>{}<name>`",
            merge::SEPARATOR
        )
    };
    let (index, name) = split_name(members, &merged, unknown)?;
    params["name"] = Value::String(name);
    Ok(Target { index, params })
}

/// Returns the target of a request about a resource: its URI says which.
pub(super) async fn by_uri(
    members: &Members,
    lists: &MergedLists,
    params: Value,
) -> Result<Target, Refusal> {
    let Some(uri) = text(&params, "uri") else {
        return Err(Refusal::new(INVALID_PARAMS, "No uri was given"));
    };
    match lists.owner_of(members, &uri).await {
        Some(index) => Ok(Target { index, params }),
        None => Err(Refusal {
            data: Some(json!({"uri": uri})),
            ..Refusal::new(RESOURCE_NOT_FOUND, "Resource not found")
        }),
    }
}

/// Returns the target of `completion/complete`.
///
/// A prompt is found by its name, and a resource by its URI.
pub(super) async fn by_reference(
    members: &Members,
    lists: &MergedLists,
    mut params: Value,
) -> Result<Target, Refusal> {
    let reference = params.get("ref").cloned().unwrap_or(Value::Null);
    match reference.get("type").and_then(Value::as_str) {
        Some("ref/prompt") => {
            let Some(merged) = text(&reference, "name") else {
                return Err(Refusal::new(INVALID_PARAMS, "No prompt name was given"));
            };
            let (index, name) = split_name(members, &merged, || "Unknown prompt".to_owned())?;
            params["ref"]["name"] = Value::String(name);
            Ok(Target { index, params })
        }
        Some("ref/resource") => {
            let Some(uri) = text(&reference, "uri") else {
                return Err(Refusal::new(INVALID_PARAMS, "No uri was given"));
            };
            match lists.owner_of(members, &uri).await {
                Some(index) => Ok(Target { index, params }),
                None => Err(Refusal::new(RESOURCE_NOT_FOUND, "Resource not found")),
            }
        }
        _ => Err(Refusal::new(INVALID_PARAMS, "Unknown reference")),
    }
}

/// Returns the server a merged name belongs to, and the name there.
fn split_name(
    members: &Members,
    merged: &str,
    unknown: impl Fn() -> String,
) -> Result<(usize, String), Refusal> {
    let Some((namespace, name)) = merge::split(merged, members.namespaces()) else {
        return Err(Refusal::new(INVALID_PARAMS, unknown()));
    };
    match members.index_of(namespace) {
        Some(index) => Ok((index, name.to_owned())),
        None => Err(Refusal::new(
            INTERNAL_ERROR,
            "The server is not here any more",
        )),
    }
}

/// Returns the text of `key` in `params`.
fn text(params: &Value, key: &str) -> Option<String> {
    params.get(key)?.as_str().map(str::to_owned)
}
