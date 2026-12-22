//! Sending the selected call, and what the detail pane keeps for it.
//!
//! Each selection has its own tool form, or its own inputs for the arguments
//! of a prompt or the variables of a resource template.

use std::collections::HashMap;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{App, AppContext as _, Context, Entity, Window};
use mcp_exchange::{fill_template, template_variables};
use mcp_store::CallKind;
use serde_json::{Map, Value};

use super::form::ToolForm;
use crate::calls::ResponseKey;
use crate::state::{Mode, Screen, Status};
use crate::views::Workspace;
use crate::views::lists::item_list;
use completion::ArgCompletion;

mod completion;

/// Per-selection UI state owned by the workspace.
#[derive(Default)]
pub struct Selection {
    /// Key the entities below belong to.
    pub key: Option<ResponseKey>,
    /// Tool argument form.
    pub form: Option<Entity<ToolForm>>,
    /// String argument inputs (prompt arguments, template variables) by name.
    pub args: HashMap<String, Entity<InputState>>,
    /// `Schema` tab active instead of `Form` / `Raw`.
    pub schema_tab: bool,
    /// What the server suggests for each argument.
    pub completion: ArgCompletion,
}

impl std::fmt::Debug for Selection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Selection")
            .field("key", &self.key)
            .field("schema_tab", &self.schema_tab)
            .field("suggestions", &self.completion.suggestions)
            .finish_non_exhaustive()
    }
}

impl Workspace {
    /// Ensures the per-selection entities match the current selection.
    pub fn sync_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.state.read(cx).response_key();
        if self.selection.key == key {
            return;
        }
        self.selection = Selection {
            key: key.clone(),
            ..Selection::default()
        };
        let Some((_, mode, _)) = key else {
            return;
        };
        if mode == Mode::Tools
            && let Some(schema) = self
                .state
                .read(cx)
                .selected_tool()
                .map(|tool| tool.input_schema.clone())
        {
            self.selection.form = Some(cx.new(|cx| ToolForm::new(&schema, window, cx)));
        }
    }

    /// Gets or creates the input for a named string argument.
    pub fn arg_input(
        &mut self,
        name: &str,
        placeholder: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        if let Some(input) = self.selection.args.get(name) {
            return input.clone();
        }
        let placeholder = placeholder.to_owned();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        self.selection.args.insert(name.to_owned(), input.clone());
        // Each keystroke asks the server what could go here.
        let arg = name.to_owned();
        let changes = cx.subscribe_in(
            &input,
            window,
            move |this, input, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    let typed = input.read(cx).value().to_string();
                    this.request_completion(&arg, typed, cx);
                }
            },
        );
        self.selection.completion.typing.push(changes);
        input
    }

    /// Returns the URI of template `uri`, filled with what is typed.
    pub(crate) fn expand_template(&self, uri: &str, cx: &App) -> String {
        fill_template(uri, |name| {
            let typed = self.selection.args.get(name)?.read(cx).value();
            (!typed.is_empty()).then(|| typed.to_string())
        })
    }

    /// Runs the request for the current selection.
    ///
    /// Does nothing while the previous request for it is still waiting for its
    /// answer.
    pub fn perform_call(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.read(cx).form.screen != Screen::Detail {
            return;
        }
        self.sync_selection(window, cx);
        if self.state.read(cx).response_pending() {
            return;
        }
        let (mode, name) = {
            let state = self.state.read(cx);
            (state.listing.mode, state.selected_name())
        };
        let Some(name) = name else {
            return;
        };
        match mode {
            Mode::Tools => {
                let Some(form) = self.selection.form.clone() else {
                    return;
                };
                let args = form.update(cx, ToolForm::validated_json);
                if let Some(args) = args {
                    self.state
                        .update(cx, |state, cx| state.call_tool(name, args, cx));
                }
            }
            Mode::Resources => {
                let uri = self.expand_template(&name, cx);
                self.state
                    .update(cx, |state, cx| state.read_resource(name, uri, cx));
            }
            Mode::Prompts => {
                let arg_names: Vec<String> = self
                    .state
                    .read(cx)
                    .selected_prompt()
                    .map(|prompt| {
                        prompt
                            .arguments
                            .iter()
                            .map(|argument| argument.name.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                let mut args = Map::new();
                for arg in arg_names {
                    if let Some(input) = self.selection.args.get(&arg) {
                        let value = input.read(cx).value().to_string();
                        if !value.is_empty() {
                            args.insert(arg, Value::String(value));
                        }
                    }
                }
                self.state
                    .update(cx, |state, cx| state.get_prompt(name, args, cx));
            }
            // The Server view has nothing to send.
            Mode::Server => {}
            Mode::History => {
                let record = self.state.read(cx).selected_call().cloned();
                if let Some(record) = record {
                    self.state.update(cx, |state, cx| state.replay(&record, cx));
                }
            }
        }
    }

    /// Moves the keyboard into the selection's first field.
    ///
    /// It is the tool form's, or the first prompt argument or template
    /// variable. Typing starts there and ⌘⏎ sends.
    pub fn focus_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_selection(window, cx);
        if let Some(form) = self.selection.form.clone() {
            form.update(cx, |form, cx| form.focus_first(window, cx));
            return;
        }
        let first = {
            let state = self.state.read(cx);
            match state.listing.mode {
                Mode::Prompts => state
                    .selected_prompt()
                    .and_then(|prompt| prompt.arguments.first())
                    .map(|argument| argument.name.clone()),
                Mode::Resources => state
                    .selected_name()
                    .and_then(|name| template_variables(&name).into_iter().next())
                    .map(|variable| variable.name),
                _ => None,
            }
        };
        if let Some(name) = first {
            let input = self.arg_input(&name, "", window, cx);
            input.update(cx, |i, cx| i.focus(window, cx));
        }
    }

    /// Loads the selected history row so it can be edited before resending.
    ///
    /// A tool call goes into the tool form. For any other, the prompt or
    /// resource it came from is selected.
    pub fn open_call_in_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(record) = self.state.read(cx).selected_call().cloned() else {
            return;
        };
        // Without a session the pane shows the server's settings, and the
        // form would be filled out of sight.
        if self.state.read(cx).server().map(|server| &server.status) != Some(&Status::Connected) {
            return;
        }
        let mode = match record.kind {
            CallKind::Tool => Mode::Tools,
            CallKind::Resource => Mode::Resources,
            CallKind::Prompt => Mode::Prompts,
        };
        let found = self
            .state
            .update(cx, |state, cx| state.select_named(mode, &record.name, cx));
        if !found {
            return;
        }
        item_list::reveal_selection(self, cx);
        self.sync_selection(window, cx);
        match record.kind {
            CallKind::Tool => {
                if let Some(form) = self.selection.form.clone() {
                    form.update(cx, |form, cx| form.load_value(&record.args, window, cx));
                }
            }
            CallKind::Prompt => {
                if let Some(args) = record.args.as_object() {
                    for (name, value) in args {
                        if let Some(text) = value.as_str() {
                            let input = self.arg_input(name, "", window, cx);
                            input.update(cx, |i, cx| i.set_value(text.to_owned(), window, cx));
                        }
                    }
                }
            }
            CallKind::Resource => {}
        }
        cx.notify();
    }
}
