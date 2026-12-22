//! The variables of an RFC 6570 URI template (`mock://item/{id}{?q*}`), for
//! a template's table and its example. Hand-written: reading the names out
//! of `{…}` is a few lines, where a URI template crate would expand them
//! too, which the page never does.

/// One variable of a template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Variable {
    /// Its name: `id`, `q`.
    pub name: String,
    /// How it is expanded, in words.
    pub role: &'static str,
    /// Whether it takes a list or a map (`{q*}`).
    pub explode: bool,
}

/// The variables of `template`, in order, each once.
pub(crate) fn variables(template: &str) -> Vec<Variable> {
    let mut out: Vec<Variable> = Vec::new();
    for (operator, names) in expressions(template) {
        for spec in names.split(',') {
            let explode = spec.ends_with('*');
            let name = spec.trim_end_matches('*');
            let name = name.split(':').next().unwrap_or(name).trim();
            if name.is_empty() || out.iter().any(|v| v.name == name) {
                continue;
            }
            out.push(Variable {
                name: name.to_owned(),
                role: role(operator),
                explode,
            });
        }
    }
    out
}

/// `template` with each expression filled from `value`, as a client would
/// send it once it has values.
pub(crate) fn fill(template: &str, value: impl Fn(&str) -> String) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let Some(len) = rest[start..].find('}') else {
            break;
        };
        out.push_str(&rest[..start]);
        let inner = &rest[start + 1..start + len];
        let (operator, names) = split(inner);
        let names: Vec<&str> = names
            .split(',')
            .map(|n| n.trim_end_matches('*'))
            .map(|n| n.split(':').next().unwrap_or(n))
            .filter(|n| !n.is_empty())
            .collect();
        let (first, separator, named) = match operator {
            Some('+') => ("", ",", false),
            Some('#') => ("#", ",", false),
            Some('.') => (".", ".", false),
            Some('/') => ("/", "/", false),
            Some(';') => (";", ";", true),
            Some('?') => ("?", "&", true),
            Some('&') => ("&", "&", true),
            _ => ("", ",", false),
        };
        out.push_str(first);
        let parts: Vec<String> = names
            .iter()
            .map(|n| {
                if named {
                    format!("{n}={}", value(n))
                } else {
                    value(n)
                }
            })
            .collect();
        out.push_str(&parts.join(separator));
        rest = &rest[start + len + 1..];
    }
    out.push_str(rest);
    out
}

/// Each `{…}` of `template`: its operator and its variable list.
fn expressions(template: &str) -> Vec<(Option<char>, &str)> {
    let mut out = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let Some(len) = rest[start..].find('}') else {
            break;
        };
        out.push(split(&rest[start + 1..start + len]));
        rest = &rest[start + len + 1..];
    }
    out
}

fn split(inner: &str) -> (Option<char>, &str) {
    match inner.chars().next() {
        Some(c @ ('+' | '#' | '.' | '/' | ';' | '?' | '&')) => (Some(c), &inner[1..]),
        _ => (None, inner),
    }
}

fn role(operator: Option<char>) -> &'static str {
    match operator {
        Some('+') => "Inserted as is, reserved characters kept.",
        Some('#') => "A fragment, after `#`.",
        Some('.') => "A label, after `.`.",
        Some('/') => "A path segment, after `/`.",
        Some(';') => "A path parameter, `;name=value`.",
        Some('?' | '&') => "A query parameter, `name=value`.",
        _ => "Inserted with reserved characters encoded.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_kind_of_expression() {
        let vars = variables("other://{id}/x{/seg}{?q*,page}{&lang:2}{+path}{id}");
        let names: Vec<&str> = vars.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["id", "seg", "q", "page", "lang", "path"]);
        assert!(vars[2].explode);
        assert!(!vars[3].explode);
        assert!(vars[3].role.contains("query"));
    }

    #[test]
    fn fills_a_template_as_a_client_would() {
        let uri = fill("mock://big/{kind}/{kilobytes}{?q,r}", |n| format!("<{n}>"));
        assert_eq!(uri, "mock://big/<kind>/<kilobytes>?q=<q>&r=<r>");
        assert_eq!(fill("plain://x", ToOwned::to_owned), "plain://x");
    }
}
