//! Where a node is in the form: the steps to it from the root.

use mcp_schema_form::{FormModel, FormState};

/// One step down the form.
#[derive(Debug, Clone, Copy)]
enum Step {
    Field(usize),
    Item(usize),
    Variant(usize),
}

/// The place of one node, as steps to take and as text that names it.
///
/// The text is the node's element id and the key of what is typed in it. A
/// name that holds a `.`, `[` or `|` is quoted in it, so no two nodes share
/// one: `$.user.tags[2]`, `$["dry.run"]`.
#[derive(Debug, Clone)]
pub(super) struct FieldPath {
    steps: Vec<Step>,
    text: String,
}

impl FieldPath {
    /// Returns the path of the form's root.
    pub(super) fn root() -> Self {
        Self {
            steps: Vec::new(),
            text: "$".to_owned(),
        }
    }

    /// Returns the path of the object's field at `index`, called `name`.
    pub(super) fn field(&self, index: usize, name: &str) -> Self {
        if name.contains(['.', '[', '|']) {
            self.step(Step::Field(index), &format!("[{name:?}]"))
        } else {
            self.step(Step::Field(index), &format!(".{name}"))
        }
    }

    /// Returns the path of the array's item at `index`.
    pub(super) fn item(&self, index: usize) -> Self {
        self.step(Step::Item(index), &format!("[{index}]"))
    }

    /// Returns the path of the alternative at `index`.
    pub(super) fn variant(&self, index: usize) -> Self {
        self.step(Step::Variant(index), &format!("|{index}"))
    }

    fn step(&self, step: Step, text: &str) -> Self {
        let mut next = self.clone();
        next.steps.push(step);
        next.text.push_str(text);
        next
    }

    /// Returns the text that names the node.
    pub(super) fn text(&self) -> &str {
        &self.text
    }

    /// Returns the key of the select that says which alternative is chosen.
    pub(super) fn choice_key(&self) -> String {
        format!("{}|", self.text)
    }

    /// Returns the model of the node, in the form whose model is `root`.
    pub(super) fn model_in<'a>(&self, root: &'a FormModel) -> Option<&'a FormModel> {
        self.steps
            .iter()
            .try_fold(root, |model, step| match (step, model) {
                (Step::Field(index), FormModel::Object { fields, .. }) => {
                    Some(&fields.get(*index)?.model)
                }
                (Step::Item(_), FormModel::Array { items, .. }) => Some(&**items),
                (Step::Variant(index), FormModel::OneOf { variants, .. }) => {
                    Some(&variants.get(*index)?.model)
                }
                _ => None,
            })
    }

    /// Returns the value of the node, in the form whose state is `root`.
    pub(super) fn state_in<'a>(&self, root: &'a mut FormState) -> Option<&'a mut FormState> {
        state_at(&self.steps, root)
    }

    /// Replaces the value of the node, when it has one.
    pub(super) fn set(&self, root: &mut FormState, value: FormState) {
        if let Some(state) = self.state_in(root) {
            *state = value;
        }
    }

    /// Gives an object's field `value`, or takes its value away.
    pub(super) fn set_optional(&self, root: &mut FormState, value: Option<FormState>) {
        if let Some((Step::Field(index), parents)) = self.steps.split_last()
            && let Some(FormState::Object(values)) = state_at(parents, root)
            && let Some(slot) = values.get_mut(*index)
        {
            *slot = value;
        }
    }
}

/// Returns the value that `steps` lead to from `root`.
fn state_at<'a>(steps: &[Step], root: &'a mut FormState) -> Option<&'a mut FormState> {
    steps
        .iter()
        .try_fold(root, |state, step| match (step, state) {
            (Step::Field(index), FormState::Object(values)) => values.get_mut(*index)?.as_mut(),
            (Step::Item(index), FormState::Array(values)) => values.get_mut(*index),
            (Step::Variant(index), FormState::OneOf { states, .. }) => states.get_mut(*index),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_path_leads_to_a_model_and_a_value() {
        let model = FormModel::from_schema(&json!({
            "type": "object",
            "required": ["user"],
            "properties": {
                "user": {
                    "type": "object",
                    "required": ["name"],
                    "properties": {
                        "name": {"type": "string"},
                        "tags": {"type": "array", "items": {"type": "string"}}
                    }
                },
                "flag": {"type": "boolean"}
            }
        }));
        let mut state = FormState::initial(&model);
        let user = FieldPath::root().field(0, "user");
        let kind = |path: &FieldPath| path.model_in(&model).map(FormModel::kind);
        assert_eq!(kind(&user.field(0, "name")), Some("text"));
        assert_eq!(kind(&FieldPath::root().field(7, "nope")), None);

        let tags = user.field(1, "tags");
        assert!(tags.state_in(&mut state).is_none(), "optional and absent");
        let one_tag = FormState::Array(vec![FormState::Text("a".into())]);
        tags.set_optional(&mut state, Some(one_tag));
        tags.item(0).set(&mut state, FormState::Text("b".into()));
        let filled = json!({"user": {"name": "", "tags": ["b"]}});
        assert_eq!(state.to_json(&model).unwrap(), filled);
    }

    #[test]
    fn a_name_that_reads_as_steps_is_quoted() {
        let root = FieldPath::root();
        assert_eq!(root.field(0, "a").item(2).variant(1).text(), "$.a[2]|1");
        assert_eq!(root.field(0, "a.b").text(), r#"$["a.b"]"#);
        assert_ne!(
            root.field(0, "a.b").text(),
            root.field(0, "a").field(0, "b").text()
        );
    }
}
