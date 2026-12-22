//! How large a large answer is.

use super::{big_json, markdown, prose, prose_bytes};
use crate::args::ProseArgs;

#[test]
fn prose_and_markdown_reach_the_size_asked_for() {
    let asked = 64 * 1024;
    let plain = prose(asked);
    assert!(
        plain.len() >= asked && plain.len() < asked + 256,
        "{}",
        plain.len()
    );
    assert!(plain.starts_with("Line 1: "));
    let md = markdown(asked);
    assert!(md.len() >= asked && md.len() < asked + 1024, "{}", md.len());
    assert!(md.starts_with("# A long document"));
    assert!(md.contains("## Section 2"));
    let json = big_json(asked);
    assert!(
        json.len() >= asked && json.len() < asked + 256,
        "{}",
        json.len()
    );
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(
        parsed["records"].as_array().map(Vec::len),
        parsed["count"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok()),
        "counted and well formed"
    );
    let default = ProseArgs { kilobytes: None };
    assert_eq!(prose_bytes(&default), 256 * 1024);
    let capped = ProseArgs {
        kilobytes: Some(u32::MAX),
    };
    assert_eq!(prose_bytes(&capped), 8 * 1024 * 1024);
}
