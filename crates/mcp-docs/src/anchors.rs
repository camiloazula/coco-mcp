//! Where each item lives on the page: one slug per entry.
//!
//! The slug is both the entry's `id` and every link to it, so a link never
//! depends on how a browser encodes a server's raw name or URI.
//!
//! A slug is the kind and the name with everything outside `A-Z a-z 0-9 _ .`
//! turned into `-` (`tool-search_files`, `resource-hello.txt`). A second item
//! that would take the same slug gets `-2`, `-3`, ... The prefix keeps item
//! slugs apart from the page's own ids (`tools`, `overview`, `filter`).

use std::collections::{HashMap, HashSet};

use mcp_core::Snapshot;

use crate::ItemKind;
use crate::text::escape;

/// The slugs of a page's items.
///
/// It also knows the items a name in a description can link to.
#[derive(Debug, Default)]
pub(crate) struct Anchors {
    /// Slugs by kind, in server order.
    tools: Vec<String>,
    resources: Vec<String>,
    templates: Vec<String>,
    prompts: Vec<String>,
    /// An item's escaped name to its slug.
    ///
    /// The first item in page order with a name keeps it.
    by_name: HashMap<String, String>,
    /// `kind/name`, with the name escaped, to the item's slug.
    ///
    /// A link to an item took this form before slugs.
    by_path: HashMap<String, String>,
}

/// The page's own ids a link in a description may name.
const PAGE_IDS: [&str; 8] = [
    "top",
    "overview",
    "capabilities",
    "instructions",
    "tools",
    "resources",
    "templates",
    "prompts",
];

impl Anchors {
    /// Returns the slugs of every item in `snapshot`, in page order.
    pub(crate) fn of(snapshot: &Snapshot) -> Self {
        let mut taken = HashSet::new();
        let mut anchors = Self::default();
        let mut add = |anchors: &mut Self, kind: ItemKind, name: &str| {
            let slug = unique(&mut taken, &slug(kind.noun(), name));
            anchors
                .by_name
                .entry(escape(name))
                .or_insert_with(|| slug.clone());
            anchors
                .by_path
                .entry(format!("{}/{}", kind.noun(), escape(name)))
                .or_insert_with(|| slug.clone());
            slug
        };
        for tool in &snapshot.tools {
            let slug = add(&mut anchors, ItemKind::Tool, &tool.name);
            anchors.tools.push(slug);
        }
        for resource in &snapshot.resources {
            let slug = add(&mut anchors, ItemKind::Resource, &resource.name);
            anchors.resources.push(slug);
        }
        for template in &snapshot.resource_templates {
            let slug = add(&mut anchors, ItemKind::Template, &template.name);
            anchors.templates.push(slug);
        }
        for prompt in &snapshot.prompts {
            let slug = add(&mut anchors, ItemKind::Prompt, &prompt.name);
            anchors.prompts.push(slug);
        }
        anchors
    }

    /// Returns the slug of the `index`th item of `kind`.
    pub(crate) fn slug(&self, kind: ItemKind, index: usize) -> &str {
        let list = match kind {
            ItemKind::Tool => &self.tools,
            ItemKind::Resource => &self.resources,
            ItemKind::Template => &self.templates,
            ItemKind::Prompt => &self.prompts,
        };
        list.get(index).map_or("", String::as_str)
    }

    /// Returns where a link to `#fragment` lands, or `None`.
    ///
    /// `fragment` is as written in the page's HTML. It lands on itself when it
    /// is an id on the page, and `kind/name` lands on the item's slug.
    pub(crate) fn fragment(&self, fragment: &str) -> Option<&str> {
        let slugs = [&self.tools, &self.resources, &self.templates, &self.prompts];
        if let Some(id) = PAGE_IDS.iter().find(|id| **id == fragment) {
            return Some(id);
        }
        if let Some(slug) = slugs
            .iter()
            .flat_map(|taken| taken.iter())
            .find(|slug| *slug == fragment)
        {
            return Some(slug);
        }
        self.by_path.get(fragment).map(String::as_str)
    }

    /// Returns the slug of the item called `escaped`, if there is one.
    ///
    /// `escaped` is a name as it reads in the page's HTML.
    pub(crate) fn named(&self, escaped: &str) -> Option<&str> {
        self.by_name.get(escaped).map(String::as_str)
    }
}

/// Returns `kind-name`, with only the characters a slug may hold.
///
/// Every character of the name outside `A-Za-z0-9_.` becomes a `-`. A run of
/// them becomes one `-`, and the ends of the name get none.
pub(crate) fn slug(kind: &str, name: &str) -> String {
    let mut stem = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' {
            stem.push(ch);
        } else if !stem.is_empty() && !stem.ends_with('-') {
            stem.push('-');
        }
    }
    let stem = stem.trim_end_matches('-');
    if stem.is_empty() {
        kind.to_owned()
    } else {
        format!("{kind}-{stem}")
    }
}

/// Returns `slug`, or `slug-2`, `slug-3`, ... when it is taken.
fn unique(taken: &mut HashSet<String>, slug: &str) -> String {
    let mut candidate = slug.to_owned();
    let mut n = 2;
    while taken.contains(&candidate) {
        candidate = format!("{slug}-{n}");
        n += 1;
    }
    taken.insert(candidate.clone());
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn slugs_keep_only_safe_characters() {
        assert_eq!(slug("tool", "search_files"), "tool-search_files");
        assert_eq!(slug("resource", "hello.txt"), "resource-hello.txt");
        assert_eq!(slug("tool", "has space"), "tool-has-space");
        assert_eq!(slug("tool", "bad%zz"), "tool-bad-zz");
        assert_eq!(slug("tool", "a/b:c{d}"), "tool-a-b-c-d");
        assert_eq!(slug("tool", "quote\"'<x>"), "tool-quote-x");
        assert_eq!(slug("tool", "日本"), "tool");
    }

    #[test]
    fn a_taken_slug_gets_a_number() {
        let snapshot: Snapshot = serde_json::from_value(json!({
            "protocolVersion": "2025-11-25",
            "serverInfo": {"name": "s"},
            "capabilities": {},
            "tools": [
                {"name": "add", "inputSchema": {"type": "object"}},
                {"name": "a d", "inputSchema": {"type": "object"}},
                {"name": "a-d", "inputSchema": {"type": "object"}},
                {"name": "日本", "inputSchema": {"type": "object"}}
            ],
            "resources": [
                {"name": "dup", "uri": "mock://a"},
                {"name": "dup", "uri": "mock://b"}
            ],
            "prompts": [{"name": "add"}],
            "takenAt": "2026-09-11T12:00:00Z"
        }))
        .unwrap();
        let anchors = Anchors::of(&snapshot);
        assert_eq!(anchors.slug(ItemKind::Tool, 0), "tool-add");
        assert_eq!(anchors.slug(ItemKind::Tool, 1), "tool-a-d");
        assert_eq!(anchors.slug(ItemKind::Tool, 2), "tool-a-d-2");
        assert_eq!(anchors.slug(ItemKind::Tool, 3), "tool");
        assert_eq!(anchors.slug(ItemKind::Resource, 0), "resource-dup");
        assert_eq!(anchors.slug(ItemKind::Resource, 1), "resource-dup-2");
        assert_eq!(anchors.slug(ItemKind::Prompt, 0), "prompt-add");
        // A name links to the first item that has it, a tool before a prompt.
        assert_eq!(anchors.named("add"), Some("tool-add"));
        assert_eq!(anchors.named("nothing"), None);
        // A link in a description lands on an id, or on the item it names.
        assert_eq!(anchors.fragment("tools"), Some("tools"));
        assert_eq!(anchors.fragment("resource-dup-2"), Some("resource-dup-2"));
        assert_eq!(anchors.fragment("prompt/add"), Some("prompt-add"));
        assert_eq!(anchors.fragment("tool/nothing"), None);
    }
}
