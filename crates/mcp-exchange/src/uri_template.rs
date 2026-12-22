//! RFC 6570 URI templates (`mock://item/{id}{?q*}`).
//!
//! It reads their variables, and gives the URI one becomes once they have
//! values.
//!
//! Written by hand, for one text per variable: the lists and maps that a URI
//! template crate also expands are nothing a person types in one field.

/// One variable of a template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateVariable {
    /// Its name: `id`, `q`.
    pub name: String,
    /// How it is expanded, in words.
    pub role: &'static str,
    /// Whether it takes a list or a map (`{q*}`).
    pub explode: bool,
}

/// Returns the variables of `template`, in order, each once.
pub fn template_variables(template: &str) -> Vec<TemplateVariable> {
    let mut variables: Vec<TemplateVariable> = Vec::new();
    for piece in pieces(template) {
        let Piece::Expression(expression) = piece else {
            continue;
        };
        for spec in &expression.variables {
            if variables.iter().all(|known| known.name != spec.name) {
                variables.push(TemplateVariable {
                    name: spec.name.to_owned(),
                    role: role(expression.operator),
                    explode: spec.explode,
                });
            }
        }
    }
    variables
}

/// Returns `template` with each expression filled from `value_of`.
///
/// A variable without a value is left out, with the separator and the name
/// that would stand beside it. Values are percent-encoded as the RFC says:
/// all but unreserved characters, except in `{+x}` and `{#x}`.
pub fn fill_template(template: &str, value_of: impl Fn(&str) -> Option<String>) -> String {
    pieces(template)
        .into_iter()
        .map(|piece| match piece {
            Piece::Literal(text) => text.to_owned(),
            Piece::Expression(expression) => expression.fill(&value_of),
        })
        .collect()
}

/// A run of a template: text to keep, or an expression to fill.
enum Piece<'a> {
    Literal(&'a str),
    Expression(Expression<'a>),
}

/// What stands between two braces: `{?q,page:3}`.
struct Expression<'a> {
    operator: Option<char>,
    variables: Vec<VariableSpec<'a>>,
}

/// One variable as an expression names it, with its modifier.
struct VariableSpec<'a> {
    name: &'a str,
    /// The `*` of `{q*}`.
    explode: bool,
    /// The `3` of `{page:3}`: how many characters of the value are used.
    max_length: Option<usize>,
}

impl Expression<'_> {
    /// Returns what the expression becomes with the values it has.
    fn fill(&self, value_of: impl Fn(&str) -> Option<String>) -> String {
        let (first, separator, is_named) = match self.operator {
            Some('#') => ("#", ",", false),
            Some('.') => (".", ".", false),
            Some('/') => ("/", "/", false),
            Some(';') => (";", ";", true),
            Some('?') => ("?", "&", true),
            Some('&') => ("&", "&", true),
            _ => ("", ",", false),
        };
        let keeps_reserved = matches!(self.operator, Some('+' | '#'));
        let values: Vec<String> = self
            .variables
            .iter()
            .filter_map(|variable| {
                let value = value_of(variable.name)?;
                let length = variable.max_length.unwrap_or(usize::MAX);
                let used: String = value.chars().take(length).collect();
                let encoded = percent_encode(&used, keeps_reserved);
                Some(if is_named {
                    format!("{}={encoded}", variable.name)
                } else {
                    encoded
                })
            })
            .collect();
        if values.is_empty() {
            return String::new();
        }
        format!("{first}{}", values.join(separator))
    }
}

/// Splits `template` into its texts and its expressions.
///
/// A brace that is never closed is text, like all that follows it.
fn pieces(template: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    let mut rest = template;
    while let Some((text, opened)) = rest.split_once('{')
        && let Some((inner, after)) = opened.split_once('}')
    {
        pieces.push(Piece::Literal(text));
        pieces.push(Piece::Expression(expression(inner)));
        rest = after;
    }
    pieces.push(Piece::Literal(rest));
    pieces
}

/// Reads the expression written between two braces.
fn expression(inner: &str) -> Expression<'_> {
    let operator = inner
        .chars()
        .next()
        .filter(|first| "+#./;?&".contains(*first));
    let names = if operator.is_some() {
        &inner[1..]
    } else {
        inner
    };
    let variables = names
        .split(',')
        .map(|spec| {
            let name = spec.trim_end_matches('*');
            let (name, length) = name.split_once(':').unwrap_or((name, ""));
            VariableSpec {
                name: name.trim(),
                explode: spec.ends_with('*'),
                max_length: length.parse().ok(),
            }
        })
        .filter(|variable| !variable.name.is_empty())
        .collect();
    Expression {
        operator,
        variables,
    }
}

/// Returns `value` with what a URI cannot hold written as `%XX`.
///
/// With `keeps_reserved`, the characters that delimit a URI's parts stay,
/// and so does a `%XX` the value already holds.
fn percent_encode(value: &str, keeps_reserved: bool) -> String {
    use std::fmt::Write as _;

    let mut encoded = String::with_capacity(value.len());
    for (at, byte) in value.bytes().enumerate() {
        let is_kept = match byte {
            b'-' | b'.' | b'_' | b'~' => true,
            b'%' => keeps_reserved && is_escape(&value.as_bytes()[at..]),
            _ => {
                byte.is_ascii_alphanumeric()
                    || keeps_reserved && b":/?#[]@!$&'()*+,;=".contains(&byte)
            }
        };
        if is_kept {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

/// Whether `bytes` start with a `%` and two hexadecimal digits.
fn is_escape(bytes: &[u8]) -> bool {
    matches!(bytes, [b'%', high, low, ..] if high.is_ascii_hexdigit() && low.is_ascii_hexdigit())
}

/// Returns how the variables of an expression are expanded, in words.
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
mod tests;
