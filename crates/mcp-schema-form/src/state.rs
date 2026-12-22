//! Form state and its conversion to JSON.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::model::FormModel;

/// Error produced by [`FormState::to_json`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{path}: {message}")]
pub struct FormError {
    /// JSON path of the offending node (`$.user.tags[2]`).
    pub path: String,
    /// What went wrong.
    pub message: String,
}

/// The value a user has entered for one [`FormModel`] node.
///
/// Numbers keep the raw text so partially typed input can be shown; it is
/// parsed by [`FormState::to_json`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FormState {
    /// A string.
    Text(String),
    /// A number as typed.
    Number(String),
    /// An integer as typed.
    Integer(String),
    /// A boolean.
    Bool(bool),
    /// Index into the enum's options; `None` when nothing is selected.
    Enum(Option<usize>),
    /// Object fields in model order. `None` means the optional field is omitted.
    Object(Vec<Option<FormState>>),
    /// Array elements.
    Array(Vec<FormState>),
    /// Selected variant and the state of every variant.
    OneOf {
        /// Index of the chosen alternative.
        selected: usize,
        /// State kept per alternative so switching back loses nothing.
        states: Vec<FormState>,
    },
    /// Raw JSON text for [`FormModel::Unknown`].
    Raw(String),
    /// Explicit `null` for a nullable node.
    Null,
}

/// What a number holds at first, where the schema gives it no default.
#[derive(Clone, Copy)]
enum FirstNumber {
    /// Nothing, so the user types it.
    Empty,
    /// The number closest to `0` inside the schema's bounds.
    NearestZero,
}

impl FormState {
    /// Returns the state whose values are sent when nothing was changed.
    ///
    /// It holds schema defaults where present, otherwise the type's zero value.
    /// Optional object fields start omitted.
    pub fn initial(model: &FormModel) -> Self {
        Self::first(model, FirstNumber::NearestZero)
    }

    /// Returns the state a form shows before anything is typed in it.
    ///
    /// It is [`FormState::initial`], except that a number without a schema
    /// default is empty rather than a `0` nobody chose.
    pub fn unfilled(model: &FormModel) -> Self {
        Self::first(model, FirstNumber::Empty)
    }

    /// Returns the type's empty value, whatever the schema default.
    ///
    /// A nullable node holds it once the user turns its `null` into a value. An
    /// optional field whose default is `null` gets it when it is set.
    pub fn blank(model: &FormModel) -> Self {
        Self::without_default(model, FirstNumber::Empty)
    }

    fn first(model: &FormModel, number: FirstNumber) -> Self {
        if let Some(default) = &model.meta().default
            && let Some(state) = Self::from_value(model, default)
        {
            return state;
        }
        Self::without_default(model, number)
    }

    fn without_default(model: &FormModel, number: FirstNumber) -> Self {
        let nearest_zero = |bounds, integer| match number {
            FirstNumber::Empty => String::new(),
            FirstNumber::NearestZero => zero_within(bounds, integer),
        };
        match model {
            FormModel::Text { .. } => Self::Text(String::new()),
            FormModel::Number { bounds, .. } => Self::Number(nearest_zero(bounds, false)),
            FormModel::Integer { bounds, .. } => Self::Integer(nearest_zero(bounds, true)),
            FormModel::Bool { .. } => Self::Bool(false),
            FormModel::Enum { options, .. } => Self::Enum((!options.is_empty()).then_some(0)),
            FormModel::Object { fields, .. } => Self::Object(
                fields
                    .iter()
                    .map(|field| field.required.then(|| Self::first(&field.model, number)))
                    .collect(),
            ),
            FormModel::Array {
                items, min_items, ..
            } => Self::Array(
                (0..min_items.unwrap_or(0))
                    .map(|_| Self::first(items, number))
                    .collect(),
            ),
            FormModel::OneOf { variants, .. } => Self::OneOf {
                selected: 0,
                states: variants
                    .iter()
                    .map(|variant| Self::first(&variant.model, number))
                    .collect(),
            },
            FormModel::Unknown { .. } => Self::Raw("{}".into()),
        }
    }

    /// Builds a state that reproduces `value` (used for defaults and replay).
    ///
    /// Returns `None` when the value does not fit the model.
    pub fn from_value(model: &FormModel, value: &Value) -> Option<Self> {
        if value.is_null() {
            return model.meta().nullable.then_some(Self::Null);
        }
        match model {
            FormModel::Text { .. } => value.as_str().map(|text| Self::Text(text.to_owned())),
            FormModel::Number { .. } => value.as_f64().map(|_| Self::Number(value.to_string())),
            FormModel::Integer { .. } => value.as_i64().map(|_| Self::Integer(value.to_string())),
            FormModel::Bool { .. } => value.as_bool().map(Self::Bool),
            FormModel::Enum { options, .. } => options
                .iter()
                .position(|option| &option.value == value)
                .map(|i| Self::Enum(Some(i))),
            FormModel::Object { fields, .. } => {
                let obj = value.as_object()?;
                Some(Self::Object(
                    fields
                        .iter()
                        .map(|field| {
                            obj.get(&field.name)
                                .and_then(|value| Self::from_value(&field.model, value))
                        })
                        .collect(),
                ))
            }
            FormModel::Array { items, .. } => {
                let arr = value.as_array()?;
                arr.iter()
                    .map(|value| Self::from_value(items, value))
                    .collect::<Option<Vec<_>>>()
                    .map(Self::Array)
            }
            FormModel::OneOf { variants, .. } => {
                let selected = variants
                    .iter()
                    .position(|variant| Self::from_value(&variant.model, value).is_some())?;
                Some(Self::OneOf {
                    selected,
                    states: variants
                        .iter()
                        .enumerate()
                        .map(|(i, variant)| {
                            if i == selected {
                                Self::from_value(&variant.model, value)
                                    .unwrap_or_else(|| Self::unfilled(&variant.model))
                            } else {
                                Self::unfilled(&variant.model)
                            }
                        })
                        .collect(),
                })
            }
            FormModel::Unknown { .. } => Some(Self::Raw(serde_json::to_string_pretty(value).ok()?)),
        }
    }

    /// Converts the state of `model` into the JSON value to send.
    pub fn to_json(&self, model: &FormModel) -> Result<Value, FormError> {
        self.to_json_at(model, "$")
    }

    fn to_json_at(&self, model: &FormModel, path: &str) -> Result<Value, FormError> {
        let err = |message: String| FormError {
            path: path.to_owned(),
            message,
        };
        if let Self::Null = self {
            return if model.meta().nullable {
                Ok(Value::Null)
            } else {
                Err(err("null is not allowed here".into()))
            };
        }
        match (model, self) {
            (FormModel::Text { .. }, Self::Text(text)) => Ok(Value::String(text.clone())),
            (FormModel::Number { .. }, Self::Number(text)) => {
                if text.trim().is_empty() {
                    return Err(err("enter a number".into()));
                }
                let n: f64 = text
                    .trim()
                    .parse()
                    .map_err(|_| err(format!("`{text}` is not a number")))?;
                serde_json::Number::from_f64(n)
                    .map(Value::Number)
                    .ok_or_else(|| err(format!("`{text}` is not a finite number")))
            }
            (FormModel::Integer { .. }, Self::Integer(text)) => {
                if text.trim().is_empty() {
                    return Err(err("enter an integer".into()));
                }
                text.trim()
                    .parse::<i64>()
                    .map(Value::from)
                    .map_err(|_| err(format!("`{text}` is not an integer")))
            }
            (FormModel::Bool { .. }, Self::Bool(value)) => Ok(Value::Bool(*value)),
            (FormModel::Enum { options, .. }, Self::Enum(selected)) => selected
                .and_then(|i| options.get(i))
                .map(|option| option.value.clone())
                .ok_or_else(|| err("no option selected".into())),
            (FormModel::Object { fields, .. }, Self::Object(values)) => {
                let mut out = Map::new();
                for (field, value) in fields.iter().zip(values) {
                    let child = format!("{path}.{}", field.name);
                    match value {
                        Some(chosen) => {
                            out.insert(
                                field.name.clone(),
                                chosen.to_json_at(&field.model, &child)?,
                            );
                        }
                        None if field.required => {
                            return Err(FormError {
                                path: child,
                                message: "required".into(),
                            });
                        }
                        None => {}
                    }
                }
                Ok(Value::Object(out))
            }
            (FormModel::Array { items, .. }, Self::Array(values)) => values
                .iter()
                .enumerate()
                .map(|(i, item)| item.to_json_at(items, &format!("{path}[{i}]")))
                .collect::<Result<Vec<_>, _>>()
                .map(Value::Array),
            (FormModel::OneOf { variants, .. }, Self::OneOf { selected, states }) => {
                let variant = variants
                    .get(*selected)
                    .ok_or_else(|| err("no variant selected".into()))?;
                let state = states
                    .get(*selected)
                    .ok_or_else(|| err("variant state missing".into()))?;
                state.to_json_at(&variant.model, path)
            }
            (FormModel::Unknown { .. }, Self::Raw(text)) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    return Ok(Value::Null);
                }
                serde_json::from_str(trimmed).map_err(|error| err(format!("invalid JSON: {error}")))
            }
            (model, state) => Err(err(format!(
                "state {} does not match {} model",
                state_kind(state),
                model.kind()
            ))),
        }
    }
}

fn state_kind(state: &FormState) -> &'static str {
    match state {
        FormState::Text(_) => "text",
        FormState::Number(_) => "number",
        FormState::Integer(_) => "integer",
        FormState::Bool(_) => "bool",
        FormState::Enum(_) => "enum",
        FormState::Object(_) => "object",
        FormState::Array(_) => "array",
        FormState::OneOf { .. } => "one_of",
        FormState::Raw(_) => "raw",
        FormState::Null => "null",
    }
}

/// Returns the number closest to `0` inside the schema's bounds, as text.
fn zero_within(bounds: &crate::model::NumberBounds, integer: bool) -> String {
    let (least, most) = if integer {
        (
            [
                bounds.minimum.map(f64::ceil),
                bounds.exclusive_minimum.map(|bound| bound.floor() + 1.0),
            ],
            [
                bounds.maximum.map(f64::floor),
                bounds.exclusive_maximum.map(|bound| bound.ceil() - 1.0),
            ],
        )
    } else {
        // The next number up or down: adding EPSILON leaves any bound past 1
        // unchanged.
        (
            [bounds.minimum, bounds.exclusive_minimum.map(f64::next_up)],
            [bounds.maximum, bounds.exclusive_maximum.map(f64::next_down)],
        )
    };
    let raised = least.into_iter().flatten().fold(0.0, f64::max);
    let number = most.into_iter().flatten().fold(raised, f64::min);
    // Adding zero turns `-0` into `0`.
    (number + 0.0).to_string()
}

#[cfg(test)]
mod tests;
