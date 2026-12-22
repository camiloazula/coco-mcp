//! How the faults are read, and what they leave working.

use super::Faults;

#[test]
fn faults_parse_from_their_flag_names() {
    assert_eq!(Faults::parse(""), Some(Faults::default()));
    assert_eq!(
        Faults::parse("broken-resources"),
        Some(Faults {
            broken_resources: true,
            ..Faults::default()
        })
    );
    assert_eq!(
        Faults::parse(" no-templates, broken-resources "),
        Some(Faults {
            no_templates: true,
            broken_resources: true,
            ..Faults::default()
        })
    );
    assert_eq!(
        Faults::parse("stalled-resources"),
        Some(Faults {
            stalled_resources: true,
            ..Faults::default()
        })
    );
    assert_eq!(
        Faults::parse("ignore-pings"),
        Some(Faults {
            ignore_pings: true,
            ..Faults::default()
        })
    );
    assert_eq!(
        Faults::parse("paged-resources"),
        Some(Faults {
            paged_resources: true,
            ..Faults::default()
        })
    );
    assert_eq!(
        Faults::parse("legacy-only,modern-only,legacy-versions"),
        Some(Faults {
            legacy_only: true,
            modern_only: true,
            legacy_versions: true,
            ..Faults::default()
        })
    );
    assert_eq!(Faults::parse("no-tools"), None);
}
