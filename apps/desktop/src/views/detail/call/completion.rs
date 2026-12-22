//! What the server suggests for an argument, as it is typed.

use std::collections::{BTreeMap, HashMap};

use gpui_kit::{Context, Subscription, Window};
use mcp_core::CompletionTarget;

use crate::features::Feature;
use crate::state::Mode;
use crate::views::Workspace;

/// The suggestions of one selection, and the question they answer.
#[derive(Debug, Default)]
pub struct ArgCompletion {
    /// Values the server suggested for each argument input, by name.
    pub suggestions: HashMap<String, Vec<String>>,
    /// Bumped per completion request, so an answer to an older keystroke is
    /// dropped.
    asked: u64,
    /// A suggestion just put into an input, whose own change event asks for
    /// nothing.
    chosen: Option<(String, String)>,
    /// The inputs' change subscriptions, dropped with the selection.
    pub(super) typing: Vec<Subscription>,
}

impl Workspace {
    /// Asks the server for values of argument `arg` (`completion/complete`).
    ///
    /// The argument is the selected prompt's or resource template's. The server
    /// is given what is typed and the other arguments filled in. The answer
    /// replaces the suggestions under that input, unless a later keystroke
    /// asked again first.
    pub(super) fn request_completion(&mut self, arg: &str, typed: String, cx: &mut Context<Self>) {
        if self
            .selection
            .completion
            .chosen
            .take_if(|(argument, value)| argument == arg && *value == typed)
            .is_some()
        {
            return;
        }
        let asked = {
            let state = self.state.read(cx);
            let offered = state.features().get(Feature::Completions).is_available();
            let target = match (state.listing.mode, state.selected_name()) {
                (Mode::Prompts, Some(name)) => Some(CompletionTarget::Prompt(name)),
                (Mode::Resources, Some(name)) if state.selected_template().is_some() => {
                    Some(CompletionTarget::ResourceTemplate(name))
                }
                _ => None,
            };
            let session = state.server().and_then(|server| server.session.clone());
            match (offered, target, session, state.bridge.clone()) {
                (true, Some(target), Some(session), Some(bridge)) => {
                    Some((target, session, bridge))
                }
                _ => None,
            }
        };
        let Some((target, session, bridge)) = asked else {
            return;
        };
        let filled: BTreeMap<String, String> = self
            .selection
            .args
            .iter()
            .filter(|(name, _)| name.as_str() != arg)
            .map(|(name, input)| (name.clone(), input.read(cx).value().to_string()))
            .filter(|(_, value)| !value.is_empty())
            .collect();
        self.selection.completion.asked += 1;
        let seq = self.selection.completion.asked;
        let key = self.selection.key.clone();
        let arg = arg.to_owned();
        let name = arg.clone();
        let run =
            bridge.run(async move { session.complete(&target, &name, &typed, &filled).await });
        cx.spawn(async move |this, cx| {
            let answer = run.await;
            let _ = this.update(cx, |workspace, cx| {
                if workspace.selection.key != key || workspace.selection.completion.asked != seq {
                    return;
                }
                match answer {
                    Some(Ok(completion)) if !completion.values.is_empty() => {
                        workspace
                            .selection
                            .completion
                            .suggestions
                            .insert(arg, completion.values);
                    }
                    _ => {
                        workspace.selection.completion.suggestions.remove(&arg);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts suggestion `value` into argument `arg`'s input.
    pub fn choose_suggestion(
        &mut self,
        arg: &str,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(input) = self.selection.args.get(arg).cloned() else {
            return;
        };
        self.selection.completion.suggestions.remove(arg);
        self.selection.completion.chosen = Some((arg.to_owned(), value.clone()));
        input.update(cx, |i, cx| i.set_value(value, window, cx));
        cx.notify();
    }
}
