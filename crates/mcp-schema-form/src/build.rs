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
            Value::Bool(true) => FormModel::Unknown {
                meta: Meta::default(),
                raw: schema.clone(),
            },
            Value::Object(obj) => self.build_object(obj, schema, ref_stack),
            _ => FormModel::Unknown {
                meta: Meta::default(),
                raw: schema.clone(),
            },
        }
    }

    fn build_object(
        &self,
        obj: &Map<String, Value>,
        raw: &Value,
        ref_stack: &mut Vec<String>,
    ) -> FormModel {
        // $ref: resolve, then merge sibling keywords (title/description/default) over it.
        if let Some(Value::String(reference)) = obj.get("$ref") {
            if ref_stack.len() >= MAX_REF_DEPTH || ref_stack.iter().any(|r| r == reference) {
                return FormModel::Unknown {
                    meta: meta_of(obj, false),
                    raw: raw.clone(),
                };
            }
            let Some(target) = self.resolve_ref(reference) else {
                return FormModel::Unknown {
                    meta: meta_of(obj, false),
                    raw: raw.clone(),
                };
            };
            ref_stack.push(reference.clone());
            let mut model = self.build(target, ref_stack);
            ref_stack.pop();
            overlay_meta(model.meta_mut(), obj);
            return model;
        }

        let mut nullable = false;

        // Combinators.
        for key in ["anyOf", "oneOf"] {
            if let Some(Value::Array(alts)) = obj.get(key) {
                let (nulls, others): (Vec<&Value>, Vec<&Value>) =
                    alts.iter().partition(|alt| is_null_schema(alt));
                nullable |= !nulls.is_empty();
                return match others.len() {
                    0 => FormModel::Unknown {
                        meta: meta_of(obj, nullable),
                        raw: raw.clone(),
                    },
                    1 => {
                        let mut model = self.build(others[0], ref_stack);
                        overlay_meta(model.meta_mut(), obj);
                        model.meta_mut().nullable |= nullable;
                        model
                    }
                    _ => self.build_alternatives(obj, &others, nullable, ref_stack),
                };
            }
        }
        if let Some(Value::Array(parts)) = obj.get("allOf") {
            return self.build_all_of(obj, parts, raw, ref_stack);
        }

        // enum / const.
        if let Some(Value::Array(values)) = obj.get("enum") {
            let non_null: Vec<&Value> = values.iter().filter(|v| !v.is_null()).collect();
            nullable |= non_null.len() != values.len();
            return FormModel::Enum {
                meta: meta_of(obj, nullable),
                options: non_null
                    .into_iter()
                    .map(|v| EnumOption {
                        value: v.clone(),
                        label: label_of(v),
                    })
                    .collect(),
            };
        }
        if let Some(value) = obj.get("const") {
            return FormModel::Enum {
                meta: meta_of(obj, nullable),
                options: vec![EnumOption {
                    value: value.clone(),
                    label: label_of(value),
                }],
            };
        }

        // type: string | [string, "null"] | absent (inferred from keywords).
        let types = declared_types(obj);
        let non_null: Vec<&str> = types.iter().copied().filter(|t| *t != "null").collect();
        nullable |= types.len() != non_null.len();
        let inferred;
        let ty = match non_null.as_slice() {
            [single] => *single,
            [] => {
                inferred = infer_type(obj);
                match inferred {
                    Some(t) => t,
                    None => {
                        return FormModel::Unknown {
                            meta: meta_of(obj, nullable),
                            raw: raw.clone(),
                        };
                    }
                }
            }
            many => {
                // Several concrete types: offer each as an alternative.
                let alts: Vec<Value> = many
                    .iter()
                    .map(|t| {
                        let mut sub = obj.clone();
                        sub.insert("type".into(), Value::String((*t).to_owned()));
                        Value::Object(sub)
                    })
                    .collect();
                let refs: Vec<&Value> = alts.iter().collect();
                return self.build_alternatives(obj, &refs, nullable, ref_stack);
            }
        };

        let meta = meta_of(obj, nullable);
        match ty {
            "string" => FormModel::Text {
                meta,
                format: str_of(obj, "format"),
                min_length: u64_of(obj, "minLength"),
                max_length: u64_of(obj, "maxLength"),
                pattern: str_of(obj, "pattern"),
            },
            "number" => FormModel::Number {
                meta,
                bounds: bounds_of(obj),
            },
            "integer" => FormModel::Integer {
                meta,
                bounds: bounds_of(obj),
            },
            "boolean" => FormModel::Bool { meta },
            "object" => self.build_properties(obj, meta, raw, ref_stack),
            "array" => match obj.get("items") {
                Some(items @ (Value::Object(_) | Value::Bool(true))) => FormModel::Array {
                    meta,
                    items: Box::new(self.build(items, ref_stack)),
                    min_items: u64_of(obj, "minItems"),
                    max_items: u64_of(obj, "maxItems"),
                },
                // Tuple validation (`items: [...]`, `prefixItems`) or untyped arrays.
                _ => FormModel::Unknown {
                    meta,
                    raw: raw.clone(),
                },
            },
            _ => FormModel::Unknown {
                meta,
                raw: raw.clone(),
            },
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
            .map(|r| r.iter().filter_map(Value::as_str).collect())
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
            _ => FormModel::Unknown {
                meta,
                raw: raw.clone(),
            },
        }
    }

    fn build_alternatives(
        &self,
        obj: &Map<String, Value>,
        alts: &[&Value],
        nullable: bool,
        ref_stack: &mut Vec<String>,
    ) -> FormModel {
        let models: Vec<FormModel> = alts.iter().map(|a| self.build(a, ref_stack)).collect();
        // A union of consts is an enum.
        if models.iter().all(|m| matches!(m, FormModel::Enum { .. })) {
            let options = models
                .into_iter()
                .flat_map(|m| match m {
                    FormModel::Enum { options, meta } => options
                        .into_iter()
                        .map(move |mut o| {
                            if let Some(title) = &meta.title {
                                o.label.clone_from(title);
                            }
                            o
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
            .map(|l| labels.iter().filter(|other| *other == l).count() > 1)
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
                Some(r) => self.resolve_ref(r),
                None => Some(part),
            };
            let Some(Value::Object(p)) = resolved else {
                return FormModel::Unknown {
                    meta: meta_of(obj, false),
                    raw: raw.clone(),
                };
            };
            let is_object = p.get("type").and_then(Value::as_str) == Some("object")
                || p.contains_key("properties");
            if !is_object {
                return FormModel::Unknown {
                    meta: meta_of(obj, false),
                    raw: raw.clone(),
                };
            }
            if let Some(Value::Object(props)) = p.get("properties") {
                for (k, v) in props {
                    merged.insert(k.clone(), v.clone());
                }
            }
            if let Some(Value::Array(req)) = p.get("required") {
                required.extend(req.iter().cloned());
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

    /// Resolve a local reference (`#/$defs/X`, `#/definitions/X`, any `#/...` pointer).
    fn resolve_ref(&self, reference: &str) -> Option<&Value> {
        let pointer = reference.strip_prefix('#')?;
        if pointer.is_empty() {
            return Some(self.root);
        }
        // JSON Pointer unescaping is handled by serde_json.
        self.root.pointer(pointer)
    }
}

fn is_null_schema(schema: &Value) -> bool {
    schema.get("type").and_then(Value::as_str) == Some("null")
        || schema.get("const").is_some_and(Value::is_null)
}

fn declared_types(obj: &Map<String, Value>) -> Vec<&str> {
    match obj.get("type") {
        Some(Value::String(t)) => vec![t.as_str()],
        Some(Value::Array(ts)) => ts.iter().filter_map(Value::as_str).collect(),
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
        .any(|k| obj.contains_key(*k))
    {
        Some("string")
    } else if ["minimum", "maximum", "multipleOf"]
        .iter()
        .any(|k| obj.contains_key(*k))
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
    if let Some(t) = str_of(obj, "title") {
        meta.title = Some(t);
    }
    if let Some(d) = str_of(obj, "description") {
        meta.description = Some(d);
    }
    if let Some(d) = obj.get("default") {
        meta.default = Some(d.clone());
        if d.is_null() {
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

/// What an alternative is called in the selector: its `title`; for an
/// object, the one value of its tag field (`kind: {const: "circle"}`, the
/// way tagged unions are written); otherwise its kind, as `string` or
/// `integer`.
fn variant_label(model: &FormModel) -> String {
    if let Some(title) = &model.meta().title {
        return title.clone();
    }
    if let FormModel::Object { fields, .. } = model
        && let Some(tag) = fields.iter().find_map(|f| match &f.model {
            FormModel::Enum { options, .. } if options.len() == 1 => Some(options[0].label.clone()),
            _ => None,
        })
    {
        return tag;
    }
    model.kind_label().to_owned()
}

fn label_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests;
