//! What a page will hold, and the gaps a reader would trip on, found before
//! anyone else reads it: a page is only as good as the text the server
//! ships, and the person exporting is often the one who can fix it.

use std::fmt::Write as _;

use mcp_core::{Snapshot, list_method};

use crate::Sections;
use crate::schema::params;

/// A kind of item the page documents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    /// A tool.
    Tool,
    /// A concrete resource.
    Resource,
    /// A resource template.
    Template,
    /// A prompt.
    Prompt,
}

impl ItemKind {
    /// The word for one of them.
    pub fn noun(self) -> &'static str {
        match self {
            Self::Tool => "tool",
            Self::Resource => "resource",
            Self::Template => "template",
            Self::Prompt => "prompt",
        }
    }
}

/// Something a reader of the page would miss.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gap {
    /// A list failed when the snapshot was taken, so its section is empty.
    ListFailed {
        /// `tools/list`, `resources/list`, ...
        method: String,
        /// The error's text.
        error: String,
    },
    /// Items with no description.
    Undescribed {
        /// What they are.
        kind: ItemKind,
        /// Their names, in server order.
        names: Vec<String>,
    },
    /// A tool's parameters with no description.
    UndescribedParams {
        /// The tool.
        tool: String,
        /// The parameters' paths.
        params: Vec<String>,
    },
}

impl Gap {
    /// One line for a person.
    pub fn text(&self) -> String {
        match self {
            Self::ListFailed { method, error } => {
                format!(
                    "{method} failed when this snapshot was taken, so its section is empty: {error}"
                )
            }
            Self::Undescribed { kind, names } => {
                let noun = kind.noun();
                let count = names.len();
                let (plural, verb) = if count == 1 {
                    ("", "has")
                } else {
                    ("s", "have")
                };
                format!(
                    "{count} {noun}{plural} {verb} no description: {}",
                    list(names)
                )
            }
            Self::UndescribedParams { tool, params } => {
                let count = params.len();
                let (plural, verb) = if count == 1 {
                    ("", "has")
                } else {
                    ("s", "have")
                };
                format!(
                    "{count} parameter{plural} of {tool} {verb} no description: {}",
                    list(params)
                )
            }
        }
    }
}

/// Names joined, the first few of a long list followed by how many more.
fn list(names: &[String]) -> String {
    const SHOWN: usize = 5;
    let mut out = names
        .iter()
        .take(SHOWN)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > SHOWN {
        let _ = write!(out, " and {} more", names.len() - SHOWN);
    }
    out
}

/// What a page will hold, and what it will be missing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Readiness {
    /// Tools documented.
    pub tools: usize,
    /// Resources documented.
    pub resources: usize,
    /// Templates documented.
    pub templates: usize,
    /// Prompts documented.
    pub prompts: usize,
    /// The gaps, most serious first.
    pub gaps: Vec<Gap>,
}

impl Readiness {
    /// "20 tools · 8 resources · 2 templates · 3 prompts", leaving out what is
    /// not documented.
    pub fn summary(&self) -> String {
        let parts: Vec<String> = [
            (self.tools, "tool"),
            (self.resources, "resource"),
            (self.templates, "template"),
            (self.prompts, "prompt"),
        ]
        .iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, noun)| format!("{count} {noun}{}", if *count == 1 { "" } else { "s" }))
        .collect();
        if parts.is_empty() {
            "Nothing to document".into()
        } else {
            parts.join(" · ")
        }
    }
}

fn undescribed<'a>(items: impl Iterator<Item = (&'a str, Option<&'a str>)>) -> Vec<String> {
    items
        .filter(|(_, description)| description.is_none_or(|d| d.trim().is_empty()))
        .map(|(name, _)| name.to_owned())
        .collect()
}

/// Read what a page of `snapshot` with `sections` will hold.
pub fn readiness(snapshot: &Snapshot, sections: Sections) -> Readiness {
    let mut out = Readiness::default();
    let wanted = [
        (sections.tools, list_method::TOOLS),
        (sections.resources, list_method::RESOURCES),
        (sections.templates, list_method::RESOURCE_TEMPLATES),
        (sections.prompts, list_method::PROMPTS),
    ];
    for failure in &snapshot.list_failures {
        if wanted
            .iter()
            .any(|(on, method)| *on && *method == failure.method)
        {
            out.gaps.push(Gap::ListFailed {
                method: failure.method.clone(),
                error: failure.error.clone(),
            });
        }
    }
    let mut params_gaps = Vec::new();
    if sections.tools {
        out.tools = snapshot.tools.len();
        let names = undescribed(
            snapshot
                .tools
                .iter()
                .map(|t| (t.name.as_str(), t.description.as_deref())),
        );
        if !names.is_empty() {
            out.gaps.push(Gap::Undescribed {
                kind: ItemKind::Tool,
                names,
            });
        }
        for tool in &snapshot.tools {
            // A variant's row is a heading, and a property two variants
            // share is one parameter.
            let mut missing: Vec<String> = Vec::new();
            for param in params(&tool.input_schema) {
                if param.variant.is_none()
                    && param.description.is_none()
                    && !missing.contains(&param.path)
                {
                    missing.push(param.path);
                }
            }
            if !missing.is_empty() {
                params_gaps.push(Gap::UndescribedParams {
                    tool: tool.name.clone(),
                    params: missing,
                });
            }
        }
    }
    if sections.resources {
        out.resources = snapshot.resources.len();
        let names = undescribed(
            snapshot
                .resources
                .iter()
                .map(|r| (r.name.as_str(), r.description.as_deref())),
        );
        if !names.is_empty() {
            out.gaps.push(Gap::Undescribed {
                kind: ItemKind::Resource,
                names,
            });
        }
    }
    if sections.templates {
        out.templates = snapshot.resource_templates.len();
        let names = undescribed(
            snapshot
                .resource_templates
                .iter()
                .map(|r| (r.name.as_str(), r.description.as_deref())),
        );
        if !names.is_empty() {
            out.gaps.push(Gap::Undescribed {
                kind: ItemKind::Template,
                names,
            });
        }
    }
    if sections.prompts {
        out.prompts = snapshot.prompts.len();
        let names = undescribed(
            snapshot
                .prompts
                .iter()
                .map(|p| (p.name.as_str(), p.description.as_deref())),
        );
        if !names.is_empty() {
            out.gaps.push(Gap::Undescribed {
                kind: ItemKind::Prompt,
                names,
            });
        }
    }
    out.gaps.extend(params_gaps);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcp_core::{ListFailure, Tool};
    use serde_json::{Map, json};
    use time::OffsetDateTime;

    fn tool(name: &str, description: Option<&str>, schema: serde_json::Value) -> Tool {
        Tool {
            name: name.into(),
            title: None,
            description: description.map(Into::into),
            input_schema: schema,
            output_schema: None,
            annotations: None,
            extra: Map::new(),
        }
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            protocol_version: "2025-11-25".into(),
            server_info: json!({"name": "s", "version": "1"}),
            capabilities: json!({"tools": {}}),
            instructions: None,
            tools: vec![
                tool(
                    "ok",
                    Some("Fine"),
                    json!({"type": "object", "properties": {
                        "a": {"type": "string", "description": "A"}
                    }}),
                ),
                tool(
                    "bare",
                    None,
                    json!({"type": "object", "properties": {
                        "x": {"type": "string"}, "y": {"type": "integer"}
                    }}),
                ),
            ],
            resources: vec![],
            resource_templates: vec![],
            prompts: vec![],
            list_failures: vec![ListFailure {
                method: list_method::PROMPTS.into(),
                error: "boom".into(),
            }],
            taken_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn finds_the_gaps_in_order() {
        let ready = readiness(&snapshot(), Sections::default());
        assert_eq!(ready.summary(), "2 tools");
        let lines: Vec<String> = ready.gaps.iter().map(Gap::text).collect();
        assert_eq!(
            lines,
            [
                "prompts/list failed when this snapshot was taken, so its section is empty: boom",
                "1 tool has no description: bare",
                "2 parameters of bare have no description: x, y",
            ]
        );
    }

    #[test]
    fn a_section_left_out_has_no_gaps() {
        let sections = Sections {
            tools: false,
            prompts: false,
            ..Sections::default()
        };
        let ready = readiness(&snapshot(), sections);
        assert!(ready.gaps.is_empty());
        assert_eq!(ready.summary(), "Nothing to document");
    }

    #[test]
    fn long_lists_are_cut() {
        let names: Vec<String> = (1..=7).map(|i| format!("t{i}")).collect();
        assert_eq!(list(&names), "t1, t2, t3, t4, t5 and 2 more");
    }
}
