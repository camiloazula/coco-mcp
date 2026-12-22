//! What the tools `mistyped` and `declared` say about themselves.

use std::sync::Arc;

use crate::SERVER_NAME;

/// Returns `{"value": <number>}`: the output schema `mistyped` declares and breaks.
pub(crate) fn number_value_schema() -> Arc<rmcp::model::JsonObject> {
    let schema = serde_json::json!({
        "type": "object",
        "properties": {"value": {"type": "number"}},
        "required": ["value"],
    });
    Arc::new(schema.as_object().cloned().unwrap_or_default())
}

/// Returns the output schema `declared` declares.
///
/// It is a record with nested objects and an array of objects, long enough to
/// need a scroll of its own.
pub(crate) fn declared_schema() -> Arc<rmcp::model::JsonObject> {
    let schema = serde_json::json!({
        "type": "object",
        "title": "Declared record",
        "description": "Everything a record can carry.",
        "properties": {
            "id": {"type": "string", "description": "Unique id."},
            "name": {"type": "string", "description": "Display name."},
            "tags": {"type": "array", "items": {"type": "string"}, "description": "Free-form labels."},
            "address": {
                "type": "object",
                "properties": {
                    "street": {"type": "string"},
                    "city": {"type": "string"},
                    "postcode": {"type": "string", "pattern": "^[0-9]{5}$"},
                    "country": {"type": "string", "minLength": 2, "maxLength": 2}
                },
                "required": ["street", "city", "country"]
            },
            "items": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "sku": {"type": "string"},
                        "quantity": {"type": "integer", "minimum": 0},
                        "price": {"type": "number", "minimum": 0},
                        "currency": {"type": "string", "enum": ["EUR", "USD", "GBP"]},
                        "dimensions": {
                            "type": "object",
                            "properties": {
                                "width": {"type": "number"},
                                "height": {"type": "number"},
                                "depth": {"type": "number"},
                                "unit": {"type": "string", "enum": ["mm", "cm", "m"]}
                            }
                        }
                    },
                    "required": ["sku", "quantity"]
                }
            },
            "counts": {
                "type": "object",
                "properties": {
                    "read": {"type": "integer"},
                    "written": {"type": "integer"},
                    "failed": {"type": "integer"}
                },
                "required": ["read", "written", "failed"]
            }
        },
        "required": ["id", "name"],
    });
    Arc::new(schema.as_object().cloned().unwrap_or_default())
}

/// Returns the `_meta` `declared` carries.
pub(crate) fn declared_meta() -> rmcp::model::MetaObject {
    let meta = serde_json::json!({
        "vendor": SERVER_NAME,
        "since": "2026-09-24",
        "stable": true,
    });
    rmcp::model::MetaObject(meta.as_object().cloned().unwrap_or_default())
}
