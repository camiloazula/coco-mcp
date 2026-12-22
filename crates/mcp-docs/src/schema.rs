//! A JSON Schema read for a person.
//!
//! It gives the rows of a parameter table, and a value that fits the schema for
//! an example request.
//!
//! Only what a reader needs is read: properties, `required`, `type`, `format`,
//! `enum`, `const`, `default`, `items`, `oneOf`/`anyOf`/`allOf` and local
//! `$ref`s into `$defs` or `definitions`. A schema that nests deeper than
//! [`MAX_DEPTH`] or refers back to itself stops there rather than unrolling
//! forever.

use serde_json::{Map, Value, json};

/// How deep nested objects are followed.
const MAX_DEPTH: usize = 6;
/// The most variants a type label names before it says "…".
const MAX_VARIANTS: usize = 4;

/// One row of a parameter table.
#[derive(Debug, Clone, Default, PartialEq)]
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
    /// Its bounds, as the schema states them: `("Minimum", 0)`,
    /// `("Pattern", "^[a-z]+$")`.
    pub limits: Vec<(&'static str, Value)>,
    /// The variant this row opens, of a `oneOf`/`anyOf` of objects.
    ///
    /// It is named by its tag's constant, its `title` or its definition's name.
    /// The rows one level deeper that follow, up to the next variant, are its
    /// properties, with its own required flags.
    pub variant: Option<String>,
}

/// Returns the rows of `schema`'s properties, nested properties under their parent.
pub fn params(schema: &Value) -> Vec<Param> {
    let mut rows = Rows {
        root: schema,
        open: Vec::new(),
        rows: Vec::new(),
    };
    let top = Level {
        prefix: "",
        depth: 0,
    };
    rows.add_schema(schema, top);
    rows.rows
}

/// Returns a value that fits `schema`.
///
/// It is the schema's own example, default or first choice where it has one,
/// else a placeholder of its type. An object gets its required properties, or
/// all of them when none is required.
pub fn example_value(schema: &Value) -> Value {
    example(schema, schema, 0, &mut Vec::new())
}

/// Returns `schema` with a local `$ref` followed.
///
/// The name is that of the definition it pointed at.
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

/// Returns the object schemas whose properties count as `schema`'s own.
///
/// They are itself and its `allOf` parts. `oneOf`/`anyOf` variants are
/// [`variants`].
fn object_parts<'a>(root: &'a Value, schema: &'a Value) -> Vec<&'a Value> {
    let mut parts = vec![schema];
    if let Some(list) = schema.get("allOf").and_then(Value::as_array) {
        parts.extend(list.iter().map(|part| resolve(root, part).0));
    }
    parts
}

/// Returns the variants of `schema`'s `oneOf`/`anyOf` that are objects.
///
/// Each comes with the name of the definition it came from.
fn variants<'a>(root: &'a Value, schema: &'a Value) -> Vec<(&'a Value, Option<String>)> {
    ["oneOf", "anyOf"]
        .iter()
        .filter_map(|key| schema.get(*key).and_then(Value::as_array))
        .flatten()
        .map(|variant| resolve(root, variant))
        .filter(|(variant, _)| {
            object_parts(root, variant)
                .iter()
                .any(|part| part.get("properties").is_some())
        })
        .collect()
}

/// Returns what a variant is called.
///
/// The first of these it has: the constant of its tag property (`circle`), its
/// `title`, the definition it came from, its place.
fn variant_label(root: &Value, variant: &Value, reference: Option<String>, index: usize) -> String {
    let tag = variant
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .find_map(|(_, prop)| resolve(root, prop).0.get("const").and_then(Value::as_str));
    tag.map(str::to_owned)
        .or_else(|| text(variant, "title"))
        .or(reference)
        .unwrap_or_else(|| format!("variant {}", index + 1))
}

/// Where a group of rows stands: the path before their names, and how deep.
#[derive(Clone, Copy)]
struct Level<'a> {
    prefix: &'a str,
    depth: usize,
}

impl Level<'_> {
    /// Returns the path of the property `name` at this level.
    fn path_of(self, name: &str) -> String {
        if self.prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{}.{name}", self.prefix)
        }
    }
}

/// The rows of a schema, as they are collected from it and what it holds.
struct Rows<'a> {
    root: &'a Value,
    /// The schemas being read, outermost first: one that holds itself is
    /// not read again.
    open: Vec<*const Value>,
    rows: Vec<Param>,
}

impl Rows<'_> {
    /// Adds the rows of the properties of `schema`, and of its variants.
    fn add_schema(&mut self, schema: &Value, level: Level<'_>) {
        let (schema, _) = resolve(self.root, schema);
        let here = std::ptr::from_ref(schema);
        if level.depth > MAX_DEPTH || self.open.contains(&here) {
            return;
        }
        self.open.push(here);
        let mut listed: Vec<String> = Vec::new();
        self.add_parts(schema, level, &mut listed);
        let variants = variants(self.root, schema);
        match variants.as_slice() {
            [] => {}
            // One object or nothing (`anyOf: [Address, null]`): when it is
            // given, its own required flags hold.
            [(only, _)] => self.add_parts(only, level, &mut listed),
            // Several shapes: each under a row of its own, with its own flags.
            many => {
                for (index, (variant, reference)) in many.iter().enumerate() {
                    let label = variant_label(self.root, variant, reference.clone(), index);
                    self.rows.push(Param {
                        path: level.prefix.to_owned(),
                        name: label.clone(),
                        depth: level.depth,
                        ty: "object".into(),
                        description: text(variant, "description"),
                        variant: Some(label),
                        ..Param::default()
                    });
                    let depth = level.depth + 1;
                    self.add_parts(variant, Level { depth, ..level }, &mut Vec::new());
                }
            }
        }
        self.open.pop();
    }

    /// Adds the rows of each part of the object `schema`.
    ///
    /// `listed` holds the names that already have a row at this level.
    fn add_parts(&mut self, schema: &Value, level: Level<'_>, listed: &mut Vec<String>) {
        for part in object_parts(self.root, schema) {
            let Some(properties) = part.get("properties").and_then(Value::as_object) else {
                continue;
            };
            let required = part.get("required").and_then(Value::as_array);
            for (name, property) in properties {
                let is_required =
                    required.is_some_and(|names| names.iter().any(|known| known == name.as_str()));
                if listed.contains(name) {
                    self.add_choices(property, &level.path_of(name));
                } else {
                    listed.push(name.clone());
                    self.add_property(name, property, is_required, level);
                }
            }
        }
    }

    /// Adds the values of a property met again to the row it has.
    fn add_choices(&mut self, property: &Value, path: &str) {
        let (property, _) = resolve(self.root, property);
        if let Some(row) = self.rows.iter_mut().rev().find(|row| row.path == path) {
            for value in choices(property) {
                if !row.choices.contains(&value) {
                    row.choices.push(value);
                }
            }
        }
    }

    /// Adds the row of one property, then those of what it holds.
    fn add_property(&mut self, name: &str, property: &Value, required: bool, level: Level<'_>) {
        let (resolved, _) = resolve(self.root, property);
        let path = level.path_of(name);
        self.rows.push(Param {
            path: path.clone(),
            name: name.to_owned(),
            depth: level.depth,
            ty: type_label(self.root, property, 0),
            required,
            description: text(property, "description").or_else(|| text(resolved, "description")),
            default: resolved.get("default").cloned(),
            choices: choices(resolved),
            limits: limits(resolved),
            variant: None,
        });
        let depth = level.depth + 1;
        // An array of objects lists the item's properties as `path[].x`.
        let items = resolved
            .get("items")
            .map(|items| resolve(self.root, items).0)
            .filter(|items| is_object(self.root, items));
        let (inner, prefix) = match items {
            Some(items) => (items, format!("{path}[]")),
            None => (resolved, path),
        };
        let prefix = &prefix;
        self.add_schema(inner, Level { prefix, depth });
    }
}

/// Returns the bounds `schema` states, in the order a person checks them.
fn limits(schema: &Value) -> Vec<(&'static str, Value)> {
    [
        ("minimum", "Minimum"),
        ("exclusiveMinimum", "Above"),
        ("maximum", "Maximum"),
        ("exclusiveMaximum", "Below"),
        ("multipleOf", "Multiple of"),
        ("minLength", "Min length"),
        ("maxLength", "Max length"),
        ("pattern", "Pattern"),
        ("minItems", "Min items"),
        ("maxItems", "Max items"),
    ]
    .into_iter()
    .filter_map(|(key, label)| {
        schema
            .get(key)
            .filter(|value| value.is_number() || value.is_string())
            .map(|value| (label, value.clone()))
    })
    .collect()
}

fn is_object(root: &Value, schema: &Value) -> bool {
    object_parts(root, schema)
        .iter()
        .any(|part| part.get("properties").is_some())
        || !variants(root, schema).is_empty()
}

fn text(schema: &Value, key: &str) -> Option<String> {
    schema
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// Returns the values `schema` allows.
///
/// They are its `enum`, its `const`, or the constants of a `oneOf`/`anyOf` made
/// of constants alone.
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
                .map(|value| value.get("const").cloned())
                .collect::<Option<Vec<Value>>>()
        })
        .unwrap_or_default()
}

/// Returns the type of `schema` as a person reads it.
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
                    .map(|value| type_label(root, value, depth + 1))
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
                .and_then(|examples| examples.first())
            {
                json_type(first).into()
            } else if resolved.get("properties").is_some() {
                "object".into()
            } else {
                reference.unwrap_or_else(|| "any".into())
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
        .and_then(|examples| examples.first())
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
        .and_then(|examples| examples.first())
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
            .find(|name| *name != "null"),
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
                        .and_then(|values| values.first())
                    {
                        return example(root, first, depth + 1, seen);
                    }
                }
            }
            let mut object = Map::new();
            let mut all = Map::new();
            for part in parts {
                let Some(props) = part.get("properties").and_then(Value::as_object) else {
                    continue;
                };
                let required: Vec<&str> = part
                    .get("required")
                    .and_then(Value::as_array)
                    .map(|required| required.iter().filter_map(Value::as_str).collect())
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
mod tests;
