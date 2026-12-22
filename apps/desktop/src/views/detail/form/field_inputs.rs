//! The text inputs, selects and editors a form's fields are typed in.

use std::collections::HashMap;

use gpui_kit::component::IndexPath;
use gpui_kit::component::input::{EditorState, InputState};
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::SelectState;
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Window};
use mcp_schema_form::{FormModel, FormState};

use super::ToolForm;
use super::paths::FieldPath;

type EnumSelect = SelectState<SearchableVec<SharedString>>;

/// What is typed in each field, by the field's path.
#[derive(Default)]
pub(super) struct FieldInputs {
    pub(super) texts: HashMap<String, Entity<InputState>>,
    selects: HashMap<String, Entity<EnumSelect>>,
    editors: HashMap<String, Entity<EditorState>>,
}

impl FieldInputs {
    /// Forgets every field, so each is made again from the form's state.
    pub(super) fn clear(&mut self) {
        self.texts.clear();
        self.selects.clear();
        self.editors.clear();
    }

    /// Returns `state` with what was typed at `path` and below read into it.
    pub(super) fn read_into(
        &self,
        model: &FormModel,
        state: &FormState,
        path: &FieldPath,
        cx: &App,
    ) -> FormState {
        match (model, state) {
            (FormModel::Text { .. }, FormState::Text(text)) => {
                FormState::Text(self.text_at(path.text(), text, cx))
            }
            (FormModel::Number { .. }, FormState::Number(text)) => {
                FormState::Number(self.text_at(path.text(), text, cx))
            }
            (FormModel::Integer { .. }, FormState::Integer(text)) => {
                FormState::Integer(self.text_at(path.text(), text, cx))
            }
            (FormModel::Enum { .. }, FormState::Enum(index)) => {
                FormState::Enum(self.chosen_at(path.text(), cx).or(*index))
            }
            (FormModel::Object { fields, .. }, FormState::Object(values)) => FormState::Object(
                fields
                    .iter()
                    .zip(values)
                    .enumerate()
                    .map(|(i, (field, value))| {
                        let at = path.field(i, &field.name);
                        let value = value.as_ref()?;
                        Some(self.read_into(&field.model, value, &at, cx))
                    })
                    .collect(),
            ),
            (FormModel::Array { items, .. }, FormState::Array(values)) => FormState::Array(
                values
                    .iter()
                    .enumerate()
                    .map(|(i, state)| self.read_into(items, state, &path.item(i), cx))
                    .collect(),
            ),
            (FormModel::OneOf { variants, .. }, FormState::OneOf { selected, states }) => {
                FormState::OneOf {
                    selected: self.chosen_at(&path.choice_key(), cx).unwrap_or(*selected),
                    states: variants
                        .iter()
                        .zip(states)
                        .enumerate()
                        .map(|(i, (variant, state))| {
                            self.read_into(&variant.model, state, &path.variant(i), cx)
                        })
                        .collect(),
                }
            }
            (FormModel::Unknown { .. }, FormState::Raw(text)) => {
                FormState::Raw(self.editors.get(path.text()).map_or_else(
                    || text.clone(),
                    |editor| editor.read(cx).value().to_string(),
                ))
            }
            (_, other) => other.clone(),
        }
    }

    /// Returns the option chosen in the select at `key`, if there is one.
    fn chosen_at(&self, key: &str, cx: &App) -> Option<usize> {
        let select = self.selects.get(key)?;
        Some(select.read(cx).selected_index(cx)?.row)
    }

    /// Returns the text typed at `path`, or `fallback` where none was.
    fn text_at(&self, path: &str, fallback: &str, cx: &App) -> String {
        self.texts
            .get(path)
            .map_or_else(|| fallback.to_owned(), |i| i.read(cx).value().to_string())
    }

    /// Returns the text input at `path`, made with `initial` if it is new.
    pub(super) fn input_at(
        &mut self,
        path: &str,
        initial: &str,
        window: &mut Window,
        cx: &mut Context<ToolForm>,
    ) -> Entity<InputState> {
        if let Some(input) = self.texts.get(path) {
            return input.clone();
        }
        let initial = initial.to_owned();
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(initial, window, cx);
            state
        });
        self.texts.insert(path.to_owned(), input.clone());
        input
    }

    /// Returns the select at `path`, made of `labels` if it is new.
    pub(super) fn select_at(
        &mut self,
        path: &str,
        (labels, selected): (Vec<SharedString>, Option<usize>),
        window: &mut Window,
        cx: &mut Context<ToolForm>,
    ) -> Entity<EnumSelect> {
        if let Some(select) = self.selects.get(path) {
            return select.clone();
        }
        let select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(labels),
                selected.map(IndexPath::new),
                window,
                cx,
            )
        });
        self.selects.insert(path.to_owned(), select.clone());
        select
    }

    /// Returns the JSON editor at `path`, made with `initial` if it is new.
    pub(super) fn editor_at(
        &mut self,
        path: &str,
        initial: &str,
        window: &mut Window,
        cx: &mut Context<ToolForm>,
    ) -> Entity<EditorState> {
        if let Some(editor) = self.editors.get(path) {
            return editor.clone();
        }
        let initial = initial.to_owned();
        let editor = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .language("json")
                .line_number(false)
                .folding(false);
            state.set_value(initial, window, cx);
            state
        });
        self.editors.insert(path.to_owned(), editor.clone());
        editor
    }
}
