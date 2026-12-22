//! The `docs` command.

use crate::harness::{cli, run, stderr, temp_path};

/// A list the server cannot deliver is a warning, not a failed command, and
/// the commands that never list are untouched by it.
#[test]
fn docs_writes_the_page_and_its_spec() {
    let dir = temp_path("docs");
    let _ = std::fs::remove_dir_all(&dir);
    let out = run(&["docs", "stdio", "--out", dir.to_str().unwrap()], "v1");
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("Wrote index.html, README.md, spec.json for mcp-mockserver"),
        "{}",
        stderr(&out)
    );
    let page = std::fs::read_to_string(dir.join("index.html")).unwrap();
    assert!(page.contains("id=\"tool-echo\""));
    let markdown = std::fs::read_to_string(dir.join("README.md")).unwrap();
    assert!(markdown.contains("### `echo`"), "{markdown}");
    // The spec is a snapshot file, so it reads back as a source.
    let again = cli()
        .args(["--compact", "snapshot"])
        .arg(dir.join("spec.json"))
        .output()
        .unwrap();
    assert!(again.status.success(), "{}", stderr(&again));

    let only_html = temp_path("docs-html");
    let _ = std::fs::remove_dir_all(&only_html);
    let out = run(
        &[
            "docs",
            "stdio",
            "--format",
            "html",
            "--out",
            only_html.to_str().unwrap(),
        ],
        "v1",
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(only_html.join("index.html").is_file());
    assert!(!only_html.join("spec.json").exists());
    assert!(!only_html.join("README.md").exists());
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(only_html);
}
