//! Generated argument form for a tool.
//!
//! One entity per selected tool holds the `FormModel`, its `FormState`
//! (structure), the input entities (leaf values) and the raw JSON editor. All
//! of it becomes the JSON argument object in `collect`, which `validate` checks
//! against the schema.

use std::collections::HashSet;

use gpui_kit::component::input::{Editor, EditorState};
use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    Styled, TestSupportExt as _, Window, div, px, relative,
};
use mcp_schema_form::{FormError, FormModel, FormState, validate};
use serde_json::{Map, Value};

use crate::theme::tokens;
use crate::views::muted;
use field_inputs::FieldInputs;
use nodes::groups::{fold_head, object_rows};
use nodes::{Node, node};
use paths::FieldPath;

mod field_inputs;
mod field_row;

mod nodes;
mod paths;

/// The form for one tool.
pub struct ToolForm {
    schema: Value,
    model: FormModel,
    state: FormState,
    fields: FieldInputs,
    raw: Entity<EditorState>,
    /// `Raw` tab active.
    pub raw_mode: bool,
    /// Validation or parse errors from the last `collect`.
    pub errors: Vec<String>,
    /// Folded nested object and array nodes, by form path.
    collapsed: HashSet<String>,
}

impl std::fmt::Debug for ToolForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolForm")
            .field("raw_mode", &self.raw_mode)
            .field("errors", &self.errors)
            .finish_non_exhaustive()
    }
}

impl ToolForm {
    /// Builds the form for `schema`.
    pub fn new(schema: &Value, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = FormModel::from_schema(schema);
        let state = FormState::unfilled(&model);
        let seed = serde_json::to_string_pretty(&model.default_json()).unwrap_or_default();
        let raw = cx.new(|cx| {
            let mut editor = EditorState::new(window, cx)
                .language("json")
                .line_number(false)
                .folding(false);
            editor.set_value(seed, window, cx);
            editor
        });
        Self {
            schema: schema.clone(),
            model,
            state,
            fields: FieldInputs::default(),
            raw,
            raw_mode: false,
            errors: Vec::new(),
            collapsed: HashSet::new(),
        }
    }

    /// Switches tabs, carrying the current values across.
    pub fn set_raw_mode(&mut self, raw: bool, window: &mut Window, cx: &mut Context<Self>) {
        if raw == self.raw_mode {
            return;
        }
        if raw {
            if let Ok(value) = self.collect_form(cx) {
                let text = serde_json::to_string_pretty(&value).unwrap_or_default();
                self.raw
                    .update(cx, |editor, cx| editor.set_value(text, window, cx));
            }
        } else {
            let text = self.raw.read(cx).value().to_string();
            if let Ok(value) = serde_json::from_str::<Value>(&text)
                && let Some(state) = FormState::from_value(&self.model, &value)
            {
                self.state = state;
                self.fields.clear();
            }
        }
        self.raw_mode = raw;
        self.errors.clear();
        cx.notify();
    }

    /// Replaces the form's values with `value` (history replay).
    ///
    /// Values that do not fit the model fall back to the Raw tab so nothing is
    /// lost: a value of another type, and an argument the schema does not name.
    pub fn load_value(&mut self, value: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let text = serde_json::to_string_pretty(value).unwrap_or_default();
        self.raw
            .update(cx, |editor, cx| editor.set_value(text, window, cx));
        let state = FormState::from_value(&self.model, value).filter(|state| {
            let shown = state.to_json(&self.model);
            shown.is_ok_and(|shown| holds_all_of(&shown, value))
        });
        match state {
            Some(state) => {
                self.state = state;
                self.fields.clear();
                self.raw_mode = false;
            }
            None => self.raw_mode = true,
        }
        self.errors.clear();
        cx.notify();
    }

    /// Returns the current JSON from whichever tab is active, without
    /// validating.
    ///
    /// It does not touch `errors`. Copying a request must not turn the form
    /// red, and an incomplete request is still worth copying.
    pub fn current_json(&self, cx: &Context<Self>) -> Value {
        let value = if self.raw_mode {
            serde_json::from_str(&self.raw.read(cx).value()).ok()
        } else {
            self.collect_form(cx).ok()
        };
        value.unwrap_or_else(|| Value::Object(Map::new()))
    }

    /// Returns the current JSON from whichever tab is active, validated against
    /// the schema.
    ///
    /// Errors are stored in `errors` and returned as `None`.
    pub fn validated_json(&mut self, cx: &mut Context<Self>) -> Option<Value> {
        let value = if self.raw_mode {
            serde_json::from_str::<Value>(&self.raw.read(cx).value()).map_err(|error| FormError {
                path: "$".into(),
                message: error.to_string(),
            })
        } else {
            self.collect_form(cx)
        };
        match value {
            Ok(value) => {
                let issues = validate(&self.schema, &value);
                self.errors = issues.iter().map(ToString::to_string).collect();
                cx.notify();
                self.errors.is_empty().then_some(value)
            }
            Err(error) => {
                self.errors = vec![error.to_string()];
                cx.notify();
                None
            }
        }
    }

    /// Reads every field into a fresh state and converts it.
    fn collect_form(&self, cx: &Context<Self>) -> Result<Value, FormError> {
        let state = self
            .fields
            .read_into(&self.model, &self.state, &FieldPath::root(), cx);
        state.to_json(&self.model)
    }

    /// Changes the form's structure with `change`, keeping what was typed.
    fn restructure(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut FormState, &FormModel),
    ) {
        self.state = self
            .fields
            .read_into(&self.model, &self.state, &FieldPath::root(), cx);
        change(&mut self.state, &self.model);
        self.fields.clear();
        cx.notify();
    }

    /// Returns the raw editor (for the `Raw` tab), filling the height it is given.
    pub fn render_raw(&self, cx: &Context<Self>) -> AnyElement {
        let theme = *tokens(cx);
        div()
            .id("raw-editor")
            .key_context(crate::actions::CODE_EDITOR)
            .flex_1()
            .min_h_0()
            .rounded(px(3.))
            .bg(theme.field)
            .border_1()
            .border_color(theme.hair)
            .px(px(4.))
            .py(px(6.))
            .child(
                Editor::new(&self.raw)
                    .h(relative(1.))
                    .appearance(false)
                    .bordered(false),
            )
            .test_support()
            .into_any_element()
    }

    /// Returns the generated fields (for the `Form` tab).
    pub fn render_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let model = self.model.clone();
        let state = self.state.clone();
        let path = FieldPath::root();
        let root = Node {
            model: &model,
            state: &state,
            path: &path,
            label: "value",
        };
        let rows = match (&model, &state) {
            (FormModel::Object { fields, .. }, FormState::Object(_)) if fields.is_empty() => {
                vec![muted(cx, 12., "No arguments").into_any_element()]
            }
            (FormModel::Object { fields, .. }, FormState::Object(values)) => {
                // The root folds like every nested object does.
                let is_open = !self.collapsed.contains(path.text());
                let summary = format!("{{ … {} keys }}", fields.len());
                let mut rows = vec![fold_head(path.text(), is_open, &summary, cx)];
                if is_open {
                    rows.extend(object_rows(self, fields, values, &path, window, cx));
                }
                rows
            }
            _ => vec![node(self, root, window, cx)],
        };
        v_flex().gap(px(10.)).children(rows).into_any_element()
    }

    /// Focus the input of the first top-level field that has one.
    pub fn focus_first(&self, window: &mut Window, cx: &mut Context<Self>) {
        let FormModel::Object { fields, .. } = &self.model else {
            return;
        };
        let first = fields.iter().enumerate().find_map(|(i, field)| {
            let path = FieldPath::root().field(i, &field.name);
            self.fields.texts.get(path.text())
        });
        if let Some(input) = first {
            input.update(cx, |i, cx| i.focus(window, cx));
        }
    }

    /// Returns the set of leaf paths that have inputs (tests).
    pub fn input_paths(&self) -> HashSet<String> {
        self.fields.texts.keys().cloned().collect()
    }
}

/// Whether every member of `value`, at any depth, is in `shown` too.
fn holds_all_of(shown: &Value, value: &Value) -> bool {
    match (shown, value) {
        (Value::Object(shown), Value::Object(value)) => value.iter().all(|(name, inner)| {
            let kept = shown.get(name);
            kept.is_some_and(|kept| holds_all_of(kept, inner))
        }),
        (Value::Array(shown), Value::Array(value)) => shown
            .iter()
            .zip(value)
            .all(|(shown, inner)| holds_all_of(shown, inner)),
        _ => true,
    }
}

#[cfg(test)]
mod tests;
