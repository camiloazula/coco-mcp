//! How the name of a schema is read.

use super::Schema;

#[test]
fn schema_parses() {
    assert_eq!(Schema::parse("V1"), Some(Schema::V1));
    assert_eq!(Schema::parse(" v2 "), Some(Schema::V2));
    assert_eq!(Schema::parse("1"), Some(Schema::V1));
    assert_eq!(Schema::parse("2"), Some(Schema::V2));
    assert_eq!(Schema::default(), Schema::V1);
    assert_eq!(Schema::V2.as_str(), "v2");
    // The old `a`/`b` names are gone rather than silently accepted.
    assert_eq!(Schema::parse("a"), None);
    assert_eq!(Schema::parse("b"), None);
}
