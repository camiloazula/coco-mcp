//! The ids the gateway makes for itself.
//!
//! What a server asks of the agent carries `coco-<server>-<its own id>`, so
//! the agent's answer goes back to the server that asked.

use serde_json::Value;

/// Whether `id` is of the kind the gateway makes, which an agent may not use.
///
/// It would meet the answer to one of the gateway's own.
pub(super) fn is_reserved(id: &Value) -> bool {
    id.as_str()
        .is_some_and(|id| id.starts_with("coco:") || id.starts_with("coco-"))
}

/// Returns the id the agent sees for the request `id` of the server `index`.
pub(super) fn for_agent(index: usize, id: &Value) -> Value {
    Value::String(format!("coco-{index}-{id}"))
}

/// Returns which server made an id the agent saw, and the server's own id.
pub(super) fn from_agent(id: &Value) -> Option<(usize, Value)> {
    let (index, own) = id.as_str()?.strip_prefix("coco-")?.split_once('-')?;
    Some((index.parse().ok()?, serde_json::from_str(own).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_servers_id_comes_back_as_it_was() {
        for own in [json!(7), json!("7"), json!("a-b")] {
            let seen = for_agent(3, &own);
            assert!(is_reserved(&seen));
            assert_eq!(from_agent(&seen), Some((3, own)));
        }
    }

    #[test]
    fn an_id_of_the_agents_own_names_no_server() {
        for id in [json!(1), json!("coco"), json!("coco-x-1"), json!("coco-1")] {
            assert_eq!(from_agent(&id), None, "{id}");
        }
        assert!(!is_reserved(&json!("coconut")));
    }
}
