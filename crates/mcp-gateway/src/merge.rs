//! What merging several servers into one takes that needs no I/O: the names
//! an agent sees, which server a name or a URI belongs to, and the
//! capabilities of the whole.

use std::collections::HashMap;

use serde_json::{Map, Value, json};

/// Between a namespace and a tool or prompt name.
pub(crate) const SEPARATOR: &str = "__";
/// The longest tool name the protocol allows; a longer merged one is left out.
pub(crate) const MAX_NAME: usize = 128;

/// `namespace__name`, or `None` when that is longer than a name may be.
pub(crate) fn prefixed(namespace: &str, name: &str) -> Option<String> {
    let merged = format!("{namespace}{SEPARATOR}{name}");
    (merged.len() <= MAX_NAME).then_some(merged)
}

/// Which namespace a merged name belongs to, and the name there. A namespace
/// may hold `_` and a name `__`, so every namespace is tried and the longest
/// that fits wins: `a_b__t` is `t` of `a_b`, not `b__t` of `a`.
pub(crate) fn split<'a>(
    merged: &'a str,
    namespaces: impl IntoIterator<Item = &'a str>,
) -> Option<(&'a str, &'a str)> {
    namespaces
        .into_iter()
        .filter_map(|namespace| {
            let rest = merged.strip_prefix(namespace)?.strip_prefix(SEPARATOR)?;
            Some((namespace, rest))
        })
        .max_by_key(|(namespace, _)| namespace.len())
}

/// The protocol version the root tells the agent: the one it asked for when
/// every server agreed to it, else the oldest any server settled on, which
/// every one of them speaks.
pub(crate) fn negotiated(requested: &str, servers: &[&str]) -> String {
    if servers.iter().all(|version| *version == requested) {
        return requested.to_owned();
    }
    servers
        .iter()
        .min()
        .map_or_else(|| requested.to_owned(), |version| (*version).to_owned())
}

/// Whether `uri` is what `template` (RFC 6570) expands to for some values.
///
/// Its literal parts are there in order. Each expression between them stands
/// for one character at least, or for none when it has an operator: a client
/// leaves `{?q}` out when it has no `q`.
pub(crate) fn template_matches(template: &str, uri: &str) -> bool {
    let mut parts = template.split('{');
    let Some(mut rest) = parts.next().and_then(|start| uri.strip_prefix(start)) else {
        return false;
    };
    let mut parts = parts.peekable();
    if parts.peek().is_none() {
        return rest.is_empty();
    }
    while let Some(part) = parts.next() {
        let Some((expression, literal)) = part.split_once('}') else {
            return false;
        };
        let after = if expression.starts_with(['#', '.', '/', ';', '?', '&']) {
            rest
        } else {
            let mut characters = rest.chars();
            if characters.next().is_none() {
                return false;
            }
            characters.as_str()
        };
        if parts.peek().is_none() {
            return after.ends_with(literal);
        }
        match after.split_once(literal) {
            Some((_, tail)) => rest = tail,
            None => return false,
        }
    }
    false
}

/// The resource URIs a tool result points at: `resource_link` blocks and
/// embedded `resource` blocks, which the server will serve reads of.
pub(crate) fn uris_in_result(result: &Value) -> Vec<String> {
    let mut found = Vec::new();
    let blocks = result
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("resource_link") => {
                if let Some(uri) = block.get("uri").and_then(Value::as_str) {
                    found.push(uri.to_owned());
                }
            }
            Some("resource") => {
                if let Some(uri) = block
                    .get("resource")
                    .and_then(|resource| resource.get("uri"))
                    .and_then(Value::as_str)
                {
                    found.push(uri.to_owned());
                }
            }
            _ => {}
        }
    }
    found
}

/// What the gateway tells an agent it can do: what any server can, with a
/// flag set when any server sets it.
pub(crate) fn capabilities<'a>(servers: impl IntoIterator<Item = &'a Value>) -> Value {
    let mut merged: Map<String, Value> = Map::new();
    for capabilities in servers {
        let Some(object) = capabilities.as_object() else {
            continue;
        };
        for key in ["tools", "resources", "prompts", "logging", "completions"] {
            let Some(value) = object.get(key) else {
                continue;
            };
            let entry = merged.entry(key).or_insert_with(|| json!({}));
            if let (Some(entry), Some(flags)) = (entry.as_object_mut(), value.as_object()) {
                for (flag, on) in flags {
                    if on.as_bool() == Some(true) {
                        entry.insert(flag.clone(), Value::Bool(true));
                    } else {
                        entry.entry(flag.clone()).or_insert_with(|| on.clone());
                    }
                }
            }
        }
    }
    Value::Object(merged)
}

/// URIs remembered from tool results, at most: the oldest are dropped.
const MAX_LINKED: usize = 4096;

/// Where each resource URI, template and prompt a server listed belongs.
#[derive(Debug, Default)]
pub(crate) struct Owners {
    /// A listed URI, by the namespaces that listed it.
    uris: HashMap<String, Vec<String>>,
    /// A URI a tool result pointed at, oldest first, with the namespace of
    /// the tool. Apart from the listed ones: listing again does not forget
    /// what a result linked.
    linked: std::collections::VecDeque<(String, String)>,
    /// A listed template, by the namespace that served it.
    templates: Vec<(String, String)>,
}

impl Owners {
    /// A concrete resource of `namespace`.
    pub(crate) fn uri(&mut self, namespace: &str, uri: &str) {
        let owners = self.uris.entry(uri.to_owned()).or_default();
        if !owners.iter().any(|n| n == namespace) {
            owners.push(namespace.to_owned());
        }
    }

    /// A resource a tool of `namespace` pointed at in a result.
    pub(crate) fn link(&mut self, namespace: &str, uri: &str) {
        let entry = (namespace.to_owned(), uri.to_owned());
        if self.linked.contains(&entry) {
            return;
        }
        if self.linked.len() >= MAX_LINKED {
            self.linked.pop_front();
        }
        self.linked.push_back(entry);
    }

    /// A resource template of `namespace`.
    pub(crate) fn template(&mut self, namespace: &str, template: &str) {
        let entry = (namespace.to_owned(), template.to_owned());
        if !self.templates.contains(&entry) {
            self.templates.push(entry);
        }
    }

    /// Forget the resources `namespace` listed, before it lists them again.
    pub(crate) fn forget_uris(&mut self, namespace: &str) {
        for owners in self.uris.values_mut() {
            owners.retain(|owner| owner != namespace);
        }
        self.uris.retain(|_, owners| !owners.is_empty());
    }

    /// Forget the templates `namespace` listed, before it lists them again.
    pub(crate) fn forget_templates(&mut self, namespace: &str) {
        self.templates.retain(|(owner, _)| owner != namespace);
    }

    /// The namespace that serves `uri`: the one that listed it or linked to
    /// it, else the first whose template it matches. `order` is the order
    /// servers are tried in, which is how a URI two servers hold is settled.
    pub(crate) fn owner<'a>(&'a self, uri: &str, order: &[&'a str]) -> Option<&'a str> {
        if let Some(owners) = self.uris.get(uri)
            && let Some(first) = order
                .iter()
                .copied()
                .find(|n| owners.iter().any(|owner| owner == n))
        {
            return Some(first);
        }
        if let Some(first) = order.iter().copied().find(|namespace| {
            self.linked
                .iter()
                .any(|(owner, linked)| owner == namespace && linked == uri)
        }) {
            return Some(first);
        }
        order.iter().copied().find(|namespace| {
            self.templates
                .iter()
                .any(|(owner, template)| owner == namespace && template_matches(template, uri))
        })
    }

    /// For each URI more than one server lists, the servers after the first
    /// to list it: the ones that do not serve it, to be told so.
    pub(crate) fn clashes(listed: &[(String, Vec<String>)]) -> Vec<(String, String)> {
        let mut first: HashMap<&str, &str> = HashMap::new();
        let mut clashes = Vec::new();
        for (namespace, uris) in listed {
            for uri in uris {
                match first.get(uri.as_str()) {
                    Some(owner) if *owner != namespace.as_str() => {
                        let clash = (uri.clone(), namespace.clone());
                        if !clashes.contains(&clash) {
                            clashes.push(clash);
                        }
                    }
                    Some(_) => {}
                    None => {
                        first.insert(uri, namespace);
                    }
                }
            }
        }
        clashes
    }
}

#[cfg(test)]
mod tests;
