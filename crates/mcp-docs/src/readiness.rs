//! What a page will hold, and the gaps a reader would trip on.
//!
//! They are found before anyone else reads it. A page is only as good as the
//! text the server ships, and the person exporting is often the one who can fix
//! it.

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
    /// Returns the word for one of them.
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
    /// Returns one line for a person.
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

/// Returns the names joined.
///
/// A long list gives its first few names, then how many more there are.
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
    /// Returns "20 tools · 8 resources · 2 templates · 3 prompts".
    ///
    /// What is not documented is left out.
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
        .filter(|(_, description)| description.is_none_or(|text| text.trim().is_empty()))
        .map(|(name, _)| name.to_owned())
        .collect()
}

/// Reads what a page of `snapshot` with `sections` will hold.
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
                .map(|tool| (tool.name.as_str(), tool.description.as_deref())),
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
                .map(|resource| (resource.name.as_str(), resource.description.as_deref())),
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
                .map(|template| (template.name.as_str(), template.description.as_deref())),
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
                .map(|prompt| (prompt.name.as_str(), prompt.description.as_deref())),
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
mod tests;
