//! The path each server answers on, made from its name.

/// A namespace made from a server's name: lower case, letters and digits and
/// `_`, other runs becoming a single `-`.
pub fn default_namespace(name: &str) -> String {
    let mut out = String::new();
    for character in name.chars() {
        if character.is_ascii_alphanumeric() || character == '_' {
            out.push(character.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-');
    let out: String = out.chars().take(64).collect();
    if out.is_empty() { "server".into() } else { out }
}

/// `base`, or `base-2`, `base-3`… until `taken` says it is free.
pub fn unique_namespace(base: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_owned();
    }
    #[expect(clippy::maybe_infinite_iter, reason = "the names taken are finite")]
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| base.to_owned())
}
