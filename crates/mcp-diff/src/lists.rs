//! How the server and each of its lists are compared, item by item.

use mcp_core::Snapshot;
use serde_json::Value;

use crate::change::{Change, ItemKind, Severity, change};
use crate::schema;
use crate::schema::Direction;

pub(crate) fn diff_server(a: &Snapshot, b: &Snapshot, out: &mut Vec<Change>) {
    let kind = ItemKind::Server;
    if a.protocol_version != b.protocol_version {
        out.push(change(
            Severity::Compatible,
            kind,
            "server",
            "protocolVersion",
            format!(
                "protocol version {} → {}",
                a.protocol_version, b.protocol_version
            ),
            Some(Value::String(a.protocol_version.clone())),
            Some(Value::String(b.protocol_version.clone())),
        ));
    }
    if a.server_info != b.server_info {
        out.push(change(
            Severity::Cosmetic,
            kind,
            "server",
            "serverInfo",
            "server info changed",
            Some(a.server_info.clone()),
            Some(b.server_info.clone()),
        ));
    }
    if a.instructions != b.instructions {
        out.push(change(
            Severity::Cosmetic,
            kind,
            "server",
            "instructions",
            "instructions changed",
            a.instructions.clone().map(Value::String),
            b.instructions.clone().map(Value::String),
        ));
    }
    let caps = |s: &Snapshot| -> Vec<String> {
        s.capabilities
            .as_object()
            .map(|o| o.keys().cloned().collect())
            .unwrap_or_default()
    };
    let (ca, cb) = (caps(a), caps(b));
    for removed in ca.iter().filter(|c| !cb.contains(c)) {
        out.push(change(
            Severity::Breaking,
            kind,
            "server",
            &format!("capabilities.{removed}"),
            format!("capability `{removed}` removed"),
            a.capabilities.get(removed).cloned(),
            None,
        ));
    }
    for added in cb.iter().filter(|c| !ca.contains(c)) {
        out.push(change(
            Severity::Compatible,
            kind,
            "server",
            &format!("capabilities.{added}"),
            format!("capability `{added}` added"),
            None,
            b.capabilities.get(added).cloned(),
        ));
    }
}

pub(crate) fn diff_tools(a: &Snapshot, b: &Snapshot, out: &mut Vec<Change>) {
    let kind = ItemKind::Tool;
    for old in &a.tools {
        match b.tool(&old.name) {
            None => out.push(change(
                Severity::Breaking,
                kind,
                &old.name,
                "",
                "tool removed",
                None,
                None,
            )),
            Some(new) => {
                if old.description != new.description || old.title != new.title {
                    out.push(change(
                        Severity::Cosmetic,
                        kind,
                        &old.name,
                        "description",
                        "description changed",
                        old.description.clone().map(Value::String),
                        new.description.clone().map(Value::String),
                    ));
                }
                if old.annotations != new.annotations {
                    out.push(change(
                        Severity::Cosmetic,
                        kind,
                        &old.name,
                        "annotations",
                        "annotations changed",
                        old.annotations.clone(),
                        new.annotations.clone(),
                    ));
                }
                schema::compare(
                    &old.input_schema,
                    &new.input_schema,
                    Direction::Input,
                    kind,
                    &old.name,
                    "inputSchema",
                    out,
                );
                match (&old.output_schema, &new.output_schema) {
                    (Some(o), Some(n)) => schema::compare(
                        o,
                        n,
                        Direction::Output,
                        kind,
                        &old.name,
                        "outputSchema",
                        out,
                    ),
                    (None, Some(n)) => out.push(change(
                        Severity::Compatible,
                        kind,
                        &old.name,
                        "outputSchema",
                        "output schema declared",
                        None,
                        Some(n.clone()),
                    )),
                    (Some(o), None) => out.push(change(
                        Severity::Breaking,
                        kind,
                        &old.name,
                        "outputSchema",
                        "output schema removed",
                        Some(o.clone()),
                        None,
                    )),
                    (None, None) => {}
                }
            }
        }
    }
    for new in b.tools.iter().filter(|t| a.tool(&t.name).is_none()) {
        out.push(change(
            Severity::Compatible,
            kind,
            &new.name,
            "",
            "tool added",
            None,
            None,
        ));
    }
}

pub(crate) fn diff_resources(a: &Snapshot, b: &Snapshot, out: &mut Vec<Change>) {
    let kind = ItemKind::Resource;
    for old in &a.resources {
        match b.resource(&old.uri) {
            None => out.push(change(
                Severity::Breaking,
                kind,
                &old.uri,
                "",
                "resource removed",
                None,
                None,
            )),
            Some(new) => {
                if old.mime_type != new.mime_type {
                    out.push(change(
                        Severity::Breaking,
                        kind,
                        &old.uri,
                        "mimeType",
                        "mime type changed",
                        old.mime_type.clone().map(Value::String),
                        new.mime_type.clone().map(Value::String),
                    ));
                }
                if old.name != new.name
                    || old.title != new.title
                    || old.description != new.description
                {
                    out.push(change(
                        Severity::Cosmetic,
                        kind,
                        &old.uri,
                        "description",
                        "name or description changed",
                        None,
                        None,
                    ));
                }
            }
        }
    }
    for new in b.resources.iter().filter(|r| a.resource(&r.uri).is_none()) {
        out.push(change(
            Severity::Compatible,
            kind,
            &new.uri,
            "",
            "resource added",
            None,
            None,
        ));
    }
}

pub(crate) fn diff_templates(a: &Snapshot, b: &Snapshot, out: &mut Vec<Change>) {
    let kind = ItemKind::ResourceTemplate;
    let find = |s: &Snapshot, t: &str| {
        s.resource_templates
            .iter()
            .find(|x| x.uri_template == t)
            .cloned()
    };
    for old in &a.resource_templates {
        match find(b, &old.uri_template) {
            None => out.push(change(
                Severity::Breaking,
                kind,
                &old.uri_template,
                "",
                "resource template removed",
                None,
                None,
            )),
            Some(new) => {
                if old.mime_type != new.mime_type {
                    out.push(change(
                        Severity::Breaking,
                        kind,
                        &old.uri_template,
                        "mimeType",
                        "mime type changed",
                        old.mime_type.clone().map(Value::String),
                        new.mime_type.clone().map(Value::String),
                    ));
                }
                if old.name != new.name
                    || old.title != new.title
                    || old.description != new.description
                {
                    out.push(change(
                        Severity::Cosmetic,
                        kind,
                        &old.uri_template,
                        "description",
                        "name or description changed",
                        None,
                        None,
                    ));
                }
            }
        }
    }
    for new in b
        .resource_templates
        .iter()
        .filter(|t| find(a, &t.uri_template).is_none())
    {
        out.push(change(
            Severity::Compatible,
            kind,
            &new.uri_template,
            "",
            "resource template added",
            None,
            None,
        ));
    }
}

pub(crate) fn diff_prompts(a: &Snapshot, b: &Snapshot, out: &mut Vec<Change>) {
    let kind = ItemKind::Prompt;
    for old in &a.prompts {
        match b.prompt(&old.name) {
            None => out.push(change(
                Severity::Breaking,
                kind,
                &old.name,
                "",
                "prompt removed",
                None,
                None,
            )),
            Some(new) => {
                if old.description != new.description || old.title != new.title {
                    out.push(change(
                        Severity::Cosmetic,
                        kind,
                        &old.name,
                        "description",
                        "description changed",
                        None,
                        None,
                    ));
                }
                for arg in &old.arguments {
                    match new.arguments.iter().find(|n| n.name == arg.name) {
                        None => out.push(change(
                            Severity::Compatible,
                            kind,
                            &old.name,
                            &format!("arguments.{}", arg.name),
                            "argument removed (extra arguments are ignored)",
                            None,
                            None,
                        )),
                        Some(n) => {
                            let was = arg.required == Some(true);
                            let is = n.required == Some(true);
                            if !was && is {
                                out.push(change(
                                    Severity::Breaking,
                                    kind,
                                    &old.name,
                                    &format!("arguments.{}", arg.name),
                                    "argument is now required",
                                    None,
                                    None,
                                ));
                            } else if was && !is {
                                out.push(change(
                                    Severity::Compatible,
                                    kind,
                                    &old.name,
                                    &format!("arguments.{}", arg.name),
                                    "argument is now optional",
                                    None,
                                    None,
                                ));
                            }
                            if arg.description != n.description {
                                out.push(change(
                                    Severity::Cosmetic,
                                    kind,
                                    &old.name,
                                    &format!("arguments.{}", arg.name),
                                    "argument description changed",
                                    None,
                                    None,
                                ));
                            }
                        }
                    }
                }
                for added in new
                    .arguments
                    .iter()
                    .filter(|n| !old.arguments.iter().any(|o| o.name == n.name))
                {
                    let severity = if added.required == Some(true) {
                        Severity::Breaking
                    } else {
                        Severity::Compatible
                    };
                    out.push(change(
                        severity,
                        kind,
                        &old.name,
                        &format!("arguments.{}", added.name),
                        if severity == Severity::Breaking {
                            "required argument added"
                        } else {
                            "optional argument added"
                        },
                        None,
                        None,
                    ));
                }
            }
        }
    }
    for new in b.prompts.iter().filter(|p| a.prompt(&p.name).is_none()) {
        out.push(change(
            Severity::Compatible,
            kind,
            &new.name,
            "",
            "prompt added",
            None,
            None,
        ));
    }
}
