//! JSON Schema -> [`FormModel`].
//!
//! Hand-written: no maintained crate turns an arbitrary JSON Schema into a
//! form tree with graceful fallback. Validation is delegated to `jsonschema`;
//! this module only classifies schemas for rendering.

use serde_json::{Map, Value};

use crate::model::{EnumOption, Field, FormModel, Meta, NumberBounds, Variant};

/// Maximum `$ref` hops followed for one node before giving up.
const MAX_REF_DEPTH: usize = 32;

struct Builder<'a> {
    root: &'a Value,
}

/// Returns the form model of `schema`.
pub(crate) fn from_schema(schema: &Value) -> FormModel {
    Builder { root: schema }.build(schema, &mut Vec::new())
}

impl Builder<'_> {
    fn build(&self, schema: &Value, ref_stack: &mut Vec<String>) -> FormModel {
        match schema {
            Value::Bool(true) => unknown(Meta::default(), schema),
            Value::Object(obj) => self.build_object(obj, schema, ref_stack),
            _ => unknown(Meta::default(), schema),
        }
    }

    /// Returns the model of an object schema.
    ///
    /// The first of these it has decides: a `$ref`, alternatives, `allOf`,
    /// listed values, a type.
    fn build_object(
        &self,
        obj: &Map<String, Value>,
        raw: &Value,
        ref_stack: &mut Vec<String>,
    ) -> FormModel {
        if let Some(Value::String(reference)) = obj.get("$ref") {
            return self.build_reference(obj, reference, raw, ref_stack);
        }
        for key in ["anyOf", "oneOf"] {
            if let Some(Value::Array(alternatives)) = obj.get(key) {
                return self.build_union(obj, alternatives, raw, ref_stack);
            }
        }
        if let Some(Value::Array(parts)) = obj.get("allOf") {
            return self.build_all_of(obj, parts, raw, ref_stack);
        }
        if let Some(Value::Array(values)) = obj.get("enum") {
            return choice_of(obj, values);
        }
        if let Some(value) = obj.get("const") {
            return FormModel::Enum {
                meta: meta_of(obj, false),
                options: vec![option_of(value)],
            };
        }
        self.build_by_type(obj, raw, ref_stack)
    }

    /// Returns the model of what `reference` points at.
    ///
    /// The keywords beside the `$ref`, such as a title, win over its own.
    fn build_reference(
        &self,
        obj: &Map<String, Value>,
        reference: &str,
        raw: &Value,
        ref_stack: &mut Vec<String>,
    ) -> FormModel {
        let is_followed = ref_stack.iter().any(|followed| followed == reference);
        let target = self.resolve_ref(reference);
        let Some(target) = target.filter(|_| !is_followed && ref_stack.len() < MAX_REF_DEPTH)
        else {
            return unknown(meta_of(obj, false), raw);
        };
        ref_stack.push(reference.to_owned());
        let mut model = self.build(target, ref_stack);
        ref_stack.pop();
        overlay_meta(model.meta_mut(), obj);
        model
    }

    /// Returns the model of an `anyOf` or a `oneOf`.
    ///
    /// An alternative that is `null` makes the others nullable. One that is
    /// left is the model itself.
    fn build_union(
        &self,
        obj: &Map<String, Value>,
        alternatives: &[Value],
        raw: &Value,
        ref_stack: &mut Vec<String>,
    ) -> FormModel {
        let (nulls, others): (Vec<&Value>, Vec<&Value>) = alternatives
            .iter()
            .partition(|alternative| is_null_schema(alternative));
        let is_nullable = !nulls.is_empty();
        match others.as_slice() {
            [] => unknown(meta_of(obj, is_nullable), raw),
            [only] => {
                let mut model = self.build(only, ref_stack);
                overlay_meta(model.meta_mut(), obj);
                model.meta_mut().nullable |= is_nullable;
                model
            }
            many => self.build_alternatives(obj, many, is_nullable, ref_stack),
        }
    }

    /// Returns the model of the schema's `type`, inferred when it has none.
    ///
    /// With several types, each is an alternative.
    fn build_by_type(
        &self,
        obj: &Map<String, Value>,
        raw: &Value,
        ref_stack: &mut Vec<String>,
    ) -> FormModel {
        let types = declared_types(obj);
        let non_null: Vec<&str> = types
            .iter()
            .copied()
            .filter(|name| *name != "null")
            .collect();
        let is_nullable = types.len() != non_null.len();
        let only = match non_null.as_slice() {
            [] => infer_type(obj),
            [only] => Some(*only),
            many => {
                let alternatives: Vec<Value> =
                    many.iter().map(|name| with_type(obj, name)).collect();
                let alternatives: Vec<&Value> = alternatives.iter().collect();
                return self.build_alternatives(obj, &alternatives, is_nullable, ref_stack);
            }
        };
        let meta = meta_of(obj, is_nullable);
        match only {
            Some("string") => FormModel::Text {
                meta,
                format: str_of(obj, "format"),
                min_length: u64_of(obj, "minLength"),
                max_length: u64_of(obj, "maxLength"),
                pattern: str_of(obj, "pattern"),
            },
            Some("number") => FormModel::Number {
                meta,
                bounds: bounds_of(obj),
            },
            Some("integer") => FormModel::Integer {
                meta,
                bounds: bounds_of(obj),
            },
            Some("boolean") => FormModel::Bool { meta },
            Some("object") => self.build_properties(obj, meta, raw, ref_stack),
            Some("array") => match obj.get("items") {
                Some(items @ (Value::Object(_) | Value::Bool(true))) => FormModel::Array {
                    meta,
                    items: Box::new(self.build(items, ref_stack)),
                    min_items: u64_of(obj, "minItems"),
                    max_items: u64_of(obj, "maxItems"),
                },
                // Tuple validation (`items: [...]`, `prefixItems`) or untyped arrays.
                _ => unknown(meta, raw),
            },
            _ => unknown(meta, raw),
        }
    }

    fn build_properties(
        &self,
        obj: &Map<String, Value>,
        meta: Meta,
        raw: &Value,
        ref_stack: &mut Vec<String>,
    ) -> FormModel {
        let required: Vec<&str> = obj
            .get("required")
            .and_then(Value::as_array)
            .map(|required| required.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        match obj.get("properties") {
            Some(Value::Object(props)) => FormModel::Object {
                meta,
                fields: props
                    .iter()
                    .map(|(name, schema)| Field {
                        name: name.clone(),
                        required: required.contains(&name.as_str()),
                        model: self.build(schema, ref_stack),
                    })
                    .collect(),
            },
            // No properties at all: an empty object is a legitimate form
            // (tools with no arguments). Anything map-like is raw JSON.
            None if !obj.contains_key("additionalProperties")
                && !obj.contains_key("patternProperties") =>
            {
                FormModel::Object {
                    meta,
                    fields: Vec::new(),
                }
            }
            _ => unknown(meta, raw),
        }
    }

    fn build_alternatives(
        &self,
        obj: &Map<String, Value>,
        alts: &[&Value],
        nullable: bool,
        ref_stack: &mut Vec<String>,
    ) -> FormModel {
        let models: Vec<FormModel> = alts
            .iter()
            .map(|alternative| self.build(alternative, ref_stack))
            .collect();
        // A union of consts is an enum.
        if models
            .iter()
            .all(|model| matches!(model, FormModel::Enum { .. }))
        {
            let options = models
                .into_iter()
                .flat_map(|model| match model {
                    FormModel::Enum { options, meta } => options
                        .into_iter()
                        .map(move |mut option| {
                            if let Some(title) = &meta.title {
                                option.label.clone_from(title);
                            }
                            option
                        })
                        .collect::<Vec<_>>(),
                    _ => Vec::new(),
                })
                .collect();
            return FormModel::Enum {
                meta: meta_of(obj, nullable),
                options,
            };
        }
        let labels: Vec<String> = models.iter().map(variant_label).collect();
        // Two alternatives that read the same are told apart by their place.
        let repeated: Vec<bool> = labels
            .iter()
            .map(|label| labels.iter().filter(|other| *other == label).count() > 1)
            .collect();
        FormModel::OneOf {
            meta: meta_of(obj, nullable),
            variants: models
                .into_iter()
                .zip(labels)
                .zip(repeated)
                .enumerate()
                .map(|(i, ((model, label), repeated))| Variant {
                    label: if repeated {
                        format!("{label} {}", i + 1)
                    } else {
                        label
                    },
                    model,
                })
                .collect(),
        }
    }

    fn build_all_of(
        &self,
        obj: &Map<String, Value>,
        parts: &[Value],
        raw: &Value,
        ref_stack: &mut Vec<String>,
    ) -> FormModel {
        // Merge the object parts into the properties beside `allOf`; any
        // other part is raw.
        let own = |key: &str| obj.get(key).cloned();
        let mut merged = match own("properties") {
            Some(Value::Object(properties)) => properties,
            _ => Map::new(),
        };
        let mut required = match own("required") {
            Some(Value::Array(names)) => names,
            _ => Vec::new(),
        };
        for part in parts {
            let resolved = match part.get("$ref").and_then(Value::as_str) {
                Some(reference) => self.resolve_ref(reference),
                None => Some(part),
            };
            let Some(Value::Object(properties)) = resolved else {
                return unknown(meta_of(obj, false), raw);
            };
            let is_object = properties.get("type").and_then(Value::as_str) == Some("object")
                || properties.contains_key("properties");
            if !is_object {
                return unknown(meta_of(obj, false), raw);
            }
            if let Some(Value::Object(props)) = properties.get("properties") {
                for (name, value) in props {
                    merged.insert(name.clone(), value.clone());
                }
            }
            if let Some(Value::Array(names)) = properties.get("required") {
                required.extend(names.iter().cloned());
            }
        }
        let mut synthetic = obj.clone();
        synthetic.remove("allOf");
        synthetic.insert("type".into(), Value::String("object".into()));
        synthetic.insert("properties".into(), Value::Object(merged));
        synthetic.insert("required".into(), Value::Array(required));
        let meta = meta_of(&synthetic, false);
        self.build_properties(&synthetic, meta, raw, ref_stack)
    }

    /// Resolves a local reference (`#/$defs/X`, `#/definitions/X`, any `#/...` pointer).
    fn resolve_ref(&self, reference: &str) -> Option<&Value> {
        let pointer = reference.strip_prefix('#')?;
        if pointer.is_empty() {
            return Some(self.root);
        }
        // JSON Pointer unescaping is handled by serde_json.
        self.root.pointer(pointer)
    }
}

/// Returns the model of a schema that no form fits.
fn unknown(meta: Meta, schema: &Value) -> FormModel {
    FormModel::Unknown {
        meta,
        raw: schema.clone(),
    }
}

/// Returns the model of an `enum`: its values, but for `null`.
fn choice_of(obj: &Map<String, Value>, values: &[Value]) -> FormModel {
    let is_nullable = values.iter().any(Value::is_null);
    FormModel::Enum {
        meta: meta_of(obj, is_nullable),
        options: values
            .iter()
            .filter(|value| !value.is_null())
            .map(option_of)
            .collect(),
    }
}

fn option_of(value: &Value) -> EnumOption {
    EnumOption {
        value: value.clone(),
        label: label_of(value),
    }
}

/// Returns the schema `obj` with `name` as its only type.
fn with_type(obj: &Map<String, Value>, name: &str) -> Value {
    let mut schema = obj.clone();
    schema.insert("type".into(), Value::String(name.to_owned()));
    Value::Object(schema)
}

fn is_null_schema(schema: &Value) -> bool {
    schema.get("type").and_then(Value::as_str) == Some("null")
        || schema.get("const").is_some_and(Value::is_null)
}

fn declared_types(obj: &Map<String, Value>) -> Vec<&str> {
    match obj.get("type") {
        Some(Value::String(name)) => vec![name.as_str()],
        Some(Value::Array(names)) => names.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

fn infer_type(obj: &Map<String, Value>) -> Option<&'static str> {
    if obj.contains_key("properties") || obj.contains_key("required") {
        Some("object")
    } else if obj.contains_key("items") {
        Some("array")
    } else if ["minLength", "maxLength", "pattern", "format"]
        .iter()
        .any(|key| obj.contains_key(*key))
    {
        Some("string")
    } else if ["minimum", "maximum", "multipleOf"]
        .iter()
        .any(|key| obj.contains_key(*key))
    {
        Some("number")
    } else {
        None
    }
}

fn meta_of(obj: &Map<String, Value>, nullable: bool) -> Meta {
    Meta {
        title: str_of(obj, "title"),
        description: str_of(obj, "description"),
        default: obj.get("default").cloned(),
        nullable: nullable || obj.get("default").is_some_and(Value::is_null),
        deprecated: obj
            .get("deprecated")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        examples: obj
            .get("examples")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    }
}

/// Keywords next to a `$ref` (or wrapping a combinator) win over the target's.
fn overlay_meta(meta: &mut Meta, obj: &Map<String, Value>) {
    if let Some(title) = str_of(obj, "title") {
        meta.title = Some(title);
    }
    if let Some(description) = str_of(obj, "description") {
        meta.description = Some(description);
    }
    if let Some(default) = obj.get("default") {
        meta.default = Some(default.clone());
        if default.is_null() {
            meta.nullable = true;
        }
    }
    if obj.get("deprecated").and_then(Value::as_bool) == Some(true) {
        meta.deprecated = true;
    }
}

fn str_of(obj: &Map<String, Value>, key: &str) -> Option<String> {
    obj.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn u64_of(obj: &Map<String, Value>, key: &str) -> Option<u64> {
    obj.get(key).and_then(Value::as_u64)
}

fn f64_of(obj: &Map<String, Value>, key: &str) -> Option<f64> {
    obj.get(key).and_then(Value::as_f64)
}

fn bounds_of(obj: &Map<String, Value>) -> NumberBounds {
    NumberBounds {
        minimum: f64_of(obj, "minimum"),
        maximum: f64_of(obj, "maximum"),
        exclusive_minimum: f64_of(obj, "exclusiveMinimum"),
        exclusive_maximum: f64_of(obj, "exclusiveMaximum"),
        multiple_of: f64_of(obj, "multipleOf"),
    }
}

/// Returns what an alternative is called in the selector.
///
/// Its `title` comes first. An object without one is called by the one value of
/// its tag field (`kind: {const: "circle"}`, the way tagged unions are
/// written). Anything else is called by its kind, as `string` or `integer`.
fn variant_label(model: &FormModel) -> String {
    if let Some(title) = &model.meta().title {
        return title.clone();
    }
    if let FormModel::Object { fields, .. } = model
        && let Some(tag) = fields.iter().find_map(|field| match &field.model {
            FormModel::Enum { options, .. } if options.len() == 1 => Some(options[0].label.clone()),
            _ => None,
        })
    {
        return tag;
    }
    model.kind_label().to_owned()
}

fn label_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests;
