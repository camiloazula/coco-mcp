//! Resource templates: their variables, and the URI they expand to.

/// Variables of an RFC 6570 level-1 template (`{name}`).
pub(crate) fn template_vars(template: &str) -> Vec<String> {
    let mut vars = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let Some(end) = rest[start..].find('}') else {
            break;
        };
        let name =
            rest[start + 1..start + end].trim_start_matches(['+', '#', '.', '/', ';', '?', '&']);
        if !name.is_empty() && !vars.iter().any(|v| v == name) {
            vars.push(name.to_owned());
        }
        rest = &rest[start + end + 1..];
    }
    vars
}

/// Returns `template` with each variable replaced by what `value_of` gives.
pub(crate) fn expand(template: &str, value_of: impl Fn(&str) -> String) -> String {
    let mut uri = template.to_owned();
    for name in template_vars(template) {
        uri = uri.replace(&format!("{{{name}}}"), &value_of(&name));
    }
    uri
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_vars_are_extracted_once() {
        assert_eq!(
            template_vars("mock://item/{id}/{id}/{+path}"),
            vec!["id", "path"]
        );
        assert!(template_vars("weather://stations").is_empty());
    }

    #[test]
    fn a_template_expands_with_the_values_given() {
        let uri = expand("mock://item/{id}/{id}/{path}", str::to_uppercase);
        assert_eq!(uri, "mock://item/ID/ID/PATH");
    }
}
