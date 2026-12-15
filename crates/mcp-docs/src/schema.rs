//! A JSON Schema read for a person: the rows of a parameter table, and a
//! value that fits the schema for an example request.
//!
//! Only what a reader needs is read: properties, `required`, `type`,
//! `format`, `enum`, `const`, `default`, `items`, `oneOf`/`anyOf`/`allOf`
//! and local `$ref`s into `$defs` or `definitions`. A schema that nests
//! deeper than [`MAX_DEPTH`] or refers back to itself stops there rather
//! than unrolling forever.

use serde_json::{Map, Value, json};

/// How deep nested objects are followed.
const MAX_DEPTH: usize = 6;
/// The most variants a type label names before it says "…".
const MAX_VARIANTS: usize = 4;

/// One row of a parameter table.
#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    /// Dotted path from the top: `options.recursive`, `items[].id`.
    pub path: String,
    /// The last segment of the path, which the row shows.
    pub name: String,
    /// How many objects up the row sits; 0 for a top-level argument.
    pub depth: usize,
    /// The type as a person reads it: `string (date-time)`, `array<integer>`.
    pub ty: String,
    /// Whether the object it is in requires it.
    pub required: bool,
    /// Its description, if the schema gives one.
    pub description: Option<String>,
    /// Its default, if any.
    pub default: Option<Value>,
    /// The values it is limited to (`enum`, or a single `const`).
    pub choices: Vec<Value>,
}

/// The rows of `schema`'s properties, nested properties under their parent.
pub fn params(schema: &Value) -> Vec<Param> {
    let mut rows = Vec::new();
    let mut seen = Vec::new();
    properties(schema, schema, "", 0, &mut seen, &mut rows);
    rows
}

/// A value that fits `schema`: its own example, default or first choice
/// where it has one, else a placeholder of its type. An object gets its
/// required properties, or all of them when none is required.
pub fn example_value(schema: &Value) -> Value {
    example(schema, schema, 0, &mut Vec::new())
}

/// `schema` with a local `$ref` followed, and the name of the definition it
/// pointed at.
fn resolve<'a>(root: &'a Value, schema: &'a Value) -> (&'a Value, Option<String>) {
    let Some(reference) = schema.get("$ref").and_then(Value::as_str) else {
        return (schema, None);
    };
    let name = reference.rsplit('/').next().unwrap_or(reference).to_owned();
    let target = reference
        .strip_prefix('#')
        .and_then(|pointer| root.pointer(pointer));
    match target {
        Some(target) => (target, Some(name)),
        None => (schema, Some(name)),
    }
}

/// The object schemas whose properties count as `schema`'s own: itself and
/// its `allOf` parts, plus the variants of `oneOf`/`anyOf`, whose
/// properties are never required since only one variant applies.
fn object_parts<'a>(root: &'a Value, schema: &'a Value) -> Vec<(&'a Value, bool)> {
    let mut parts = vec![(schema, true)];
    for (key, binding) in [("allOf", true), ("oneOf", false), ("anyOf", false)] {
        if let Some(list) = schema.get(key).and_then(Value::as_array) {
            for part in list {
                parts.push((resolve(root, part).0, binding));
            }
        }
    }
    parts
}

fn properties(
    root: &Value,
    schema: &Value,
    prefix: &str,
    depth: usize,
    seen: &mut Vec<*const Value>,
    rows: &mut Vec<Param>,
) {
    let (schema, _) = resolve(root, schema);
    let here = std::ptr::from_ref(schema);
    if depth > MAX_DEPTH || seen.contains(&here) {
        return;
    }
    seen.push(here);
    let mut listed: Vec<String> = Vec::new();
    for (part, binding) in object_parts(root, schema) {
        let Some(props) = part.get("properties").and_then(Value::as_object) else {
            continue;
        };
        let required: Vec<&str> = part
            .get("required")
            .and_then(Value::as_array)
            .map(|r| r.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        for (name, prop) in props {
            if listed.contains(name) {
                // The same property in another variant: its values join
                // the row's, so a tag reads "circle" or "rect".
                let path = if prefix.is_empty() {
                    name.clone()
                } else {
                    format!("{prefix}.{name}")
                };
                let more = choices(resolve(root, prop).0);
                if let Some(row) = rows.iter_mut().find(|r| r.path == path) {
                    for value in more {
                        if !row.choices.contains(&value) {
                            row.choices.push(value);
                        }
                    }
                }
                continue;
            }
            listed.push(name.clone());
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}.{name}")
            };
            let (resolved, _) = resolve(root, prop);
            rows.push(Param {
                path: path.clone(),
                name: name.clone(),
                depth,
                ty: type_label(root, prop, 0),
                required: binding && required.contains(&name.as_str()),
                description: text(prop, "description").or_else(|| text(resolved, "description")),
                default: resolved.get("default").cloned(),
                choices: choices(resolved),
            });
            // An array of objects lists the item's properties as `path[].x`.
            let items = resolved.get("items").map(|i| resolve(root, i).0);
            match items {
                Some(items) if is_object(root, items) => {
                    properties(root, items, &format!("{path}[]"), depth + 1, seen, rows);
                }
                _ => properties(root, resolved, &path, depth + 1, seen, rows),
            }
        }
    }
    seen.pop();
}

fn is_object(root: &Value, schema: &Value) -> bool {
    object_parts(root, schema)
        .iter()
        .any(|(part, _)| part.get("properties").is_some())
}

fn text(schema: &Value, key: &str) -> Option<String> {
    schema
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// The values `schema` allows: its `enum`, its `const`, or the constants of
/// a `oneOf`/`anyOf` made of constants alone.
fn choices(schema: &Value) -> Vec<Value> {
    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        return values.clone();
    }
    if let Some(value) = schema.get("const") {
        return vec![value.clone()];
    }
    let variants = schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))
        .and_then(Value::as_array);
    variants
        .and_then(|variants| {
            variants
                .iter()
                .map(|v| v.get("const").cloned())
                .collect::<Option<Vec<Value>>>()
        })
        .unwrap_or_default()
}

/// The type of `schema` as a person reads it.
fn type_label(root: &Value, schema: &Value, depth: usize) -> String {
    let (resolved, reference) = resolve(root, schema);
    if depth > 2 {
        return reference.unwrap_or_else(|| "…".into());
    }
    let base = match resolved.get("type") {
        Some(Value::String(ty)) if ty == "array" => match resolved.get("items") {
            Some(items) => format!("array<{}>", type_label(root, items, depth + 1)),
            None => "array".into(),
        },
        Some(Value::String(ty)) => ty.clone(),
        Some(Value::Array(types)) => types
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" | "),
        _ => {
            let variants = resolved
                .get("oneOf")
                .or_else(|| resolved.get("anyOf"))
                .and_then(Value::as_array);
            if let Some(variants) = variants {
                let mut names: Vec<String> = variants
                    .iter()
                    .take(MAX_VARIANTS)
                    .map(|v| type_label(root, v, depth + 1))
                    .collect();
                names.dedup();
                if variants.len() > MAX_VARIANTS {
                    names.push("…".into());
                }
                names.join(" | ")
            } else if let Some(value) = resolved.get("const") {
                json_type(value).into()
            } else if let Some(first) = resolved
                .get("enum")
                .and_then(Value::as_array)
                .and_then(|e| e.first())
            {
                json_type(first).into()
            } else if resolved.get("properties").is_some() {
                "object".into()
            } else {
                reference.clone().unwrap_or_else(|| "any".into())
            }
        }
    };
    match resolved.get("format").and_then(Value::as_str) {
        Some(format) => format!("{base} ({format})"),
        None => base,
    }
}

fn json_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(n) if n.is_f64() => "number",
        Value::Number(_) => "integer",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn example(root: &Value, schema: &Value, depth: usize, seen: &mut Vec<*const Value>) -> Value {
    let (schema, _) = resolve(root, schema);
    let here = std::ptr::from_ref(schema);
    if depth > MAX_DEPTH || seen.contains(&here) {
        return Value::Null;
    }
    if let Some(first) = schema
        .get("examples")
        .and_then(Value::as_array)
        .and_then(|e| e.first())
    {
        return first.clone();
    }
    for key in ["example", "default", "const"] {
        if let Some(value) = schema.get(key) {
            return value.clone();
        }
    }
    if let Some(first) = schema
        .get("enum")
        .and_then(Value::as_array)
        .and_then(|e| e.first())
    {
        return first.clone();
    }
    seen.push(here);
    let value = by_type(root, schema, depth, seen);
    seen.pop();
    value
}

fn by_type(root: &Value, schema: &Value, depth: usize, seen: &mut Vec<*const Value>) -> Value {
    let ty = match schema.get("type") {
        Some(Value::String(ty)) => Some(ty.as_str()),
        Some(Value::Array(types)) => types
            .iter()
            .filter_map(Value::as_str)
            .find(|t| *t != "null"),
        _ => None,
    };
    match ty {
        Some("string") => Value::String(
            match schema.get("format").and_then(Value::as_str) {
                Some("date-time") => "2026-01-01T09:00:00Z",
                Some("date") => "2026-01-01",
                Some("time") => "09:00:00",
                Some("email") => "name@example.com",
                Some("uri" | "url" | "iri") => "https://example.com",
                Some("uuid") => "00000000-0000-0000-0000-000000000000",
                _ => "string",
            }
            .into(),
        ),
        Some("integer") => json!(schema.get("minimum").and_then(Value::as_i64).unwrap_or(0)),
        Some("number") => schema.get("minimum").cloned().unwrap_or(json!(0)),
        Some("boolean") => Value::Bool(false),
        Some("null") => Value::Null,
        Some("array") => match schema.get("items") {
            Some(items) => Value::Array(vec![example(root, items, depth + 1, seen)]),
            None => Value::Array(vec![]),
        },
        Some("object") | None => {
            let parts = object_parts(root, schema);
            // A union with no properties of its own: its first variant.
            if schema.get("properties").is_none() && ty.is_none() {
                for key in ["oneOf", "anyOf"] {
                    if let Some(first) = schema
                        .get(key)
                        .and_then(Value::as_array)
                        .and_then(|v| v.first())
                    {
                        return example(root, first, depth + 1, seen);
                    }
                }
            }
            let mut object = Map::new();
            let mut all = Map::new();
            for (part, binding) in parts {
                if !binding {
                    continue;
                }
                let Some(props) = part.get("properties").and_then(Value::as_object) else {
                    continue;
                };
                let required: Vec<&str> = part
                    .get("required")
                    .and_then(Value::as_array)
                    .map(|r| r.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                for (name, prop) in props {
                    let value = example(root, prop, depth + 1, seen);
                    if required.contains(&name.as_str()) {
                        object.insert(name.clone(), value.clone());
                    }
                    all.insert(name.clone(), value);
                }
            }
            if object.is_empty() && ty.is_none() && all.is_empty() {
                return Value::Null;
            }
            Value::Object(if object.is_empty() { all } else { object })
        }
        Some(_) => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "Where to look"},
                "when": {"type": "string", "format": "date-time"},
                "mode": {"type": "string", "enum": ["fast", "full"], "default": "fast"},
                "options": {
                    "type": "object",
                    "properties": {
                        "recursive": {"type": "boolean"},
                        "depth": {"type": "integer", "minimum": 1}
                    },
                    "required": ["depth"]
                },
                "tags": {"type": "array", "items": {"type": "string"}},
                "rows": {"type": "array", "items": {"$ref": "#/$defs/Row"}},
                "node": {"$ref": "#/$defs/Node"}
            },
            "required": ["path", "options"],
            "$defs": {
                "Row": {"type": "object", "properties": {"id": {"type": "integer"}}, "required": ["id"]},
                "Node": {"type": "object", "properties": {"child": {"$ref": "#/$defs/Node"}}}
            }
        })
    }

    #[test]
    fn rows_nest_under_their_parent() {
        let rows = params(&schema());
        let paths: Vec<&str> = rows.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "path",
                "when",
                "mode",
                "options",
                "options.recursive",
                "options.depth",
                "tags",
                "rows",
                "rows[].id",
                "node",
                "node.child",
            ]
        );
        let row = |path: &str| rows.iter().find(|r| r.path == path).unwrap();
        assert!(row("path").required);
        assert!(!row("when").required);
        assert_eq!(row("when").ty, "string (date-time)");
        assert_eq!(row("mode").choices, vec![json!("fast"), json!("full")]);
        assert_eq!(row("mode").default, Some(json!("fast")));
        assert!(row("options.depth").required);
        assert_eq!(row("options.depth").depth, 1);
        assert_eq!(row("tags").ty, "array<string>");
        assert_eq!(row("rows").ty, "array<object>");
        assert_eq!(row("path").description.as_deref(), Some("Where to look"));
    }

    #[test]
    fn a_schema_that_refers_to_itself_stops() {
        let rows = params(&schema());
        assert_eq!(
            rows.iter().filter(|r| r.path.starts_with("node")).count(),
            2
        );
        assert_eq!(
            example_value(&json!({"$ref": "#/$defs/Node", "$defs": schema()["$defs"]})),
            json!({"child": null})
        );
    }

    #[test]
    fn examples_fill_required_properties() {
        assert_eq!(
            example_value(&schema()),
            json!({"path": "string", "options": {"depth": 1}})
        );
    }

    #[test]
    fn examples_use_what_the_schema_offers() {
        let schema = json!({
            "type": "object",
            "properties": {
                "a": {"type": "string", "examples": ["Paris"]},
                "b": {"type": "integer", "default": 3},
                "c": {"oneOf": [{"type": "string"}, {"type": "integer"}]}
            }
        });
        assert_eq!(
            example_value(&schema),
            json!({"a": "Paris", "b": 3, "c": "string"})
        );
    }

    #[test]
    fn constants_are_the_choices() {
        let schema = json!({"type": "object", "properties": {
            "role": {"oneOf": [{"const": "admin"}, {"const": "user"}]},
            "shape": {"oneOf": [
                {"type": "object", "properties": {"kind": {"const": "circle"}}},
                {"type": "object", "properties": {"kind": {"const": "rect"}}}
            ]}
        }});
        let rows = params(&schema);
        assert_eq!(rows[0].choices, vec![json!("admin"), json!("user")]);
        assert_eq!(rows[2].path, "shape.kind");
        assert_eq!(rows[2].choices, vec![json!("circle"), json!("rect")]);
    }

    #[test]
    fn union_types_are_named() {
        let schema = json!({"type": "object", "properties": {
            "v": {"anyOf": [{"type": "string"}, {"type": "null"}]},
            "w": {"type": ["integer", "null"]}
        }});
        let rows = params(&schema);
        assert_eq!(rows[0].ty, "string | null");
        assert_eq!(rows[1].ty, "integer | null");
    }
}
