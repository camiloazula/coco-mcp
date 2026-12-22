//! How the server and each of its lists are compared, item by item.

use mcp_core::{Prompt, PromptArgument, Resource, ResourceTemplate, Snapshot, Tool};

use crate::change::{Change, Item, ItemKind, Severity};
use crate::schema;
use crate::schema::Direction;

/// Compares what the two servers say of themselves.
pub(crate) fn diff_server(before: &Snapshot, after: &Snapshot, changes: &mut Vec<Change>) {
    let server = Item {
        kind: ItemKind::Server,
        name: "server",
    };
    let (old, new) = (&before.protocol_version, &after.protocol_version);
    if old != new {
        let summary = format!("protocol version {old} → {new}");
        changes.push(
            server
                .change(Severity::Compatible, "protocolVersion", summary)
                .between_texts(Some(old), Some(new)),
        );
    }
    let (old, new) = (&before.server_info, &after.server_info);
    if old != new {
        changes.push(
            server
                .change(Severity::Cosmetic, "serverInfo", "server info changed")
                .between(Some(old), Some(new)),
        );
    }
    let (old, new) = (&before.instructions, &after.instructions);
    if old != new {
        changes.push(
            server
                .change(Severity::Cosmetic, "instructions", "instructions changed")
                .between_texts(old.as_deref(), new.as_deref()),
        );
    }
    let (old, new) = (capability_names(before), capability_names(after));
    for removed in old.iter().filter(|name| !new.contains(name)) {
        let path = format!("capabilities.{removed}");
        let summary = format!("capability `{removed}` removed");
        changes.push(
            server
                .change(Severity::Breaking, &path, summary)
                .between(before.capabilities.get(removed), None),
        );
    }
    for added in new.iter().filter(|name| !old.contains(name)) {
        let path = format!("capabilities.{added}");
        let summary = format!("capability `{added}` added");
        changes.push(
            server
                .change(Severity::Compatible, &path, summary)
                .between(None, after.capabilities.get(added)),
        );
    }
}

fn capability_names(snapshot: &Snapshot) -> Vec<&str> {
    let capabilities = snapshot.capabilities.as_object();
    capabilities
        .into_iter()
        .flatten()
        .map(|(name, _)| name.as_str())
        .collect()
}

/// Compares the two lists of tools.
pub(crate) fn diff_tools(before: &Snapshot, after: &Snapshot, changes: &mut Vec<Change>) {
    let item = |name| Item {
        kind: ItemKind::Tool,
        name,
    };
    for old in &before.tools {
        match after.tool(&old.name) {
            None => {
                let tool = item(&old.name);
                changes.push(tool.change(Severity::Breaking, "", "tool removed"));
            }
            Some(new) => diff_tool(item(&old.name), old, new, changes),
        }
    }
    let is_new = |tool: &&Tool| before.tool(&tool.name).is_none();
    for new in after.tools.iter().filter(is_new) {
        changes.push(item(&new.name).change(Severity::Compatible, "", "tool added"));
    }
}

fn diff_tool(item: Item<'_>, old: &Tool, new: &Tool, changes: &mut Vec<Change>) {
    if old.description != new.description || old.title != new.title {
        changes.push(
            item.change(Severity::Cosmetic, "description", "description changed")
                .between_texts(old.description.as_deref(), new.description.as_deref()),
        );
    }
    if old.annotations != new.annotations {
        changes.push(
            item.change(Severity::Cosmetic, "annotations", "annotations changed")
                .between(old.annotations.as_ref(), new.annotations.as_ref()),
        );
    }
    changes.extend(schema::compare(
        item,
        Direction::Input,
        "inputSchema",
        (&old.input_schema, &new.input_schema),
    ));
    let path = "outputSchema";
    let declared = (old.output_schema.as_ref(), new.output_schema.as_ref());
    match declared {
        (Some(old), Some(new)) => {
            changes.extend(schema::compare(item, Direction::Output, path, (old, new)));
        }
        (None, Some(_)) => changes.push(
            item.change(Severity::Compatible, path, "output schema declared")
                .between(declared.0, declared.1),
        ),
        (Some(_), None) => changes.push(
            item.change(Severity::Breaking, path, "output schema removed")
                .between(declared.0, declared.1),
        ),
        (None, None) => {}
    }
}

/// Compares the two lists of resources.
pub(crate) fn diff_resources(before: &Snapshot, after: &Snapshot, changes: &mut Vec<Change>) {
    let item = |name| Item {
        kind: ItemKind::Resource,
        name,
    };
    for old in &before.resources {
        let resource = item(&old.uri);
        match after.resource(&old.uri) {
            None => changes.push(resource.change(Severity::Breaking, "", "resource removed")),
            Some(new) => {
                diff_mime_type(
                    resource,
                    old.mime_type.as_ref(),
                    new.mime_type.as_ref(),
                    changes,
                );
                let described = |resource: &Resource| {
                    (
                        resource.name.clone(),
                        resource.title.clone(),
                        resource.description.clone(),
                    )
                };
                if described(old) != described(new) {
                    changes.push(description_changed(resource));
                }
            }
        }
    }
    let is_new = |resource: &&Resource| before.resource(&resource.uri).is_none();
    for new in after.resources.iter().filter(is_new) {
        changes.push(item(&new.uri).change(Severity::Compatible, "", "resource added"));
    }
}

/// Compares the two lists of resource templates.
pub(crate) fn diff_templates(before: &Snapshot, after: &Snapshot, changes: &mut Vec<Change>) {
    let item = |name| Item {
        kind: ItemKind::ResourceTemplate,
        name,
    };
    for old in &before.resource_templates {
        let template = item(&old.uri_template);
        match template_of(after, &old.uri_template) {
            None => {
                let removed = "resource template removed";
                changes.push(template.change(Severity::Breaking, "", removed));
            }
            Some(new) => {
                diff_mime_type(
                    template,
                    old.mime_type.as_ref(),
                    new.mime_type.as_ref(),
                    changes,
                );
                let described = |template: &ResourceTemplate| {
                    (
                        template.name.clone(),
                        template.title.clone(),
                        template.description.clone(),
                    )
                };
                if described(old) != described(new) {
                    changes.push(description_changed(template));
                }
            }
        }
    }
    let is_new =
        |template: &&ResourceTemplate| template_of(before, &template.uri_template).is_none();
    for new in after.resource_templates.iter().filter(is_new) {
        let template = item(&new.uri_template);
        changes.push(template.change(Severity::Compatible, "", "resource template added"));
    }
}

fn template_of<'a>(snapshot: &'a Snapshot, uri_template: &str) -> Option<&'a ResourceTemplate> {
    snapshot
        .resource_templates
        .iter()
        .find(|template| template.uri_template == uri_template)
}

/// Adds the change of a resource's or a template's MIME type, if there is one.
fn diff_mime_type(
    item: Item<'_>,
    old: Option<&String>,
    new: Option<&String>,
    changes: &mut Vec<Change>,
) {
    if old != new {
        changes.push(
            item.change(Severity::Breaking, "mimeType", "mime type changed")
                .between_texts(old.map(String::as_str), new.map(String::as_str)),
        );
    }
}

fn description_changed(item: Item<'_>) -> Change {
    let summary = "name or description changed";
    item.change(Severity::Cosmetic, "description", summary)
}

/// Compares the two lists of prompts.
pub(crate) fn diff_prompts(before: &Snapshot, after: &Snapshot, changes: &mut Vec<Change>) {
    let item = |name| Item {
        kind: ItemKind::Prompt,
        name,
    };
    for old in &before.prompts {
        let prompt = item(&old.name);
        match after.prompt(&old.name) {
            None => changes.push(prompt.change(Severity::Breaking, "", "prompt removed")),
            Some(new) => diff_prompt(prompt, old, new, changes),
        }
    }
    let is_new = |prompt: &&Prompt| before.prompt(&prompt.name).is_none();
    for new in after.prompts.iter().filter(is_new) {
        changes.push(item(&new.name).change(Severity::Compatible, "", "prompt added"));
    }
}

fn diff_prompt(item: Item<'_>, old: &Prompt, new: &Prompt, changes: &mut Vec<Change>) {
    if old.description != new.description || old.title != new.title {
        changes.push(item.change(Severity::Cosmetic, "description", "description changed"));
    }
    for argument in &old.arguments {
        diff_argument(item, argument, argument_of(new, &argument.name), changes);
    }
    for added in &new.arguments {
        if argument_of(old, &added.name).is_some() {
            continue;
        }
        let (severity, summary) = if is_required(added) {
            (Severity::Breaking, "required argument added")
        } else {
            (Severity::Compatible, "optional argument added")
        };
        changes.push(item.change(severity, &format!("arguments.{}", added.name), summary));
    }
}

/// Compares one argument of a prompt with the one `new` has by its name.
fn diff_argument(
    item: Item<'_>,
    old: &PromptArgument,
    new: Option<&PromptArgument>,
    changes: &mut Vec<Change>,
) {
    let path = format!("arguments.{}", old.name);
    let Some(new) = new else {
        let summary = "argument removed (extra arguments are ignored)";
        changes.push(item.change(Severity::Compatible, &path, summary));
        return;
    };
    match (is_required(old), is_required(new)) {
        (false, true) => {
            changes.push(item.change(Severity::Breaking, &path, "argument is now required"));
        }
        (true, false) => {
            changes.push(item.change(Severity::Compatible, &path, "argument is now optional"));
        }
        _ => {}
    }
    if old.description != new.description {
        changes.push(item.change(Severity::Cosmetic, &path, "argument description changed"));
    }
}

fn argument_of<'a>(prompt: &'a Prompt, name: &str) -> Option<&'a PromptArgument> {
    prompt
        .arguments
        .iter()
        .find(|argument| argument.name == name)
}

fn is_required(argument: &PromptArgument) -> bool {
    argument.required == Some(true)
}
