//! How the `<source>` argument is read, spelled right and wrong.

use super::*;

#[test]
fn parses_stdio_forms() {
    let source = parse("stdio:srv --verbose one", &[], &[]).unwrap();
    assert_eq!(
        source,
        Source::Server(ServerSpec::Stdio {
            command: "srv".into(),
            args: vec!["--verbose".into(), "one".into()],
            env: BTreeMap::new(),
            cwd: None,
        })
    );
    let source = parse("stdio", &["/bin/with space".into(), "x".into()], &[]).unwrap();
    match source {
        Source::Server(ServerSpec::Stdio { command, args, .. }) => {
            assert_eq!(command, "/bin/with space");
            assert_eq!(args, ["x"]);
        }
        other => panic!("{other:?}"),
    }
    assert!(parse("stdio:", &[], &[]).is_err());
    assert!(parse("stdio", &[], &[]).is_err());
}

#[test]
fn a_stdio_command_line_is_split_like_a_shell_splits_it() {
    let words = |source: &str| match parse(source, &[], &[]).unwrap() {
        Source::Server(ServerSpec::Stdio { command, args, .. }) => {
            std::iter::once(command).chain(args).collect::<Vec<_>>()
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(
        words(r#"stdio:"/bin/with space" 'a b' c\ d --port=3000"#),
        ["/bin/with space", "a b", "c d", "--port=3000"]
    );
    let spec = ServerSpec::Stdio {
        command: "srv".into(),
        args: vec!["--port=3000".into(), "it's".into()],
        env: BTreeMap::new(),
        cwd: None,
    };
    assert_eq!(
        parse(&format!("stdio:{}", spec.label()), &[], &[]).unwrap(),
        Source::Server(spec),
        "a printed label is the same server"
    );
    let err = parse("stdio:srv 'unclosed", &[], &[]).unwrap_err();
    assert!(matches!(err, SourceError::CommandLine { .. }), "{err}");
    assert!(err.to_string().contains("unclosed quote"), "{err}");
}

#[test]
fn parses_http_with_headers() {
    let source = parse(
        "https://x.test/mcp",
        &[],
        &["X-A: 1".into(), "X-B=2".into()],
    )
    .unwrap();
    match source {
        Source::Server(ServerSpec::Http { url, headers, auth }) => {
            assert_eq!(url, "https://x.test/mcp");
            assert_eq!(headers["X-A"], "1");
            assert_eq!(headers["X-B"], "2");
            assert_eq!(auth, AuthRef::None);
        }
        other => panic!("{other:?}"),
    }
    assert!(parse("https://x.test/mcp", &[], &["bad".into()]).is_err());
}

#[test]
fn parses_saved() {
    assert_eq!(
        parse("saved:demo", &[], &[]).unwrap(),
        Source::Saved {
            name: "demo".into(),
            back: 0
        }
    );
    assert_eq!(
        parse("saved:my~server~2", &[], &[]).unwrap(),
        Source::Saved {
            name: "my~server".into(),
            back: 2
        }
    );
    assert_eq!(
        parse("saved:odd~", &[], &[]).unwrap(),
        Source::Saved {
            name: "odd~".into(),
            back: 0
        }
    );
    assert!(parse("saved:", &[], &[]).is_err());
}

#[test]
fn rejects_garbage() {
    assert!(parse("ftp://x", &[], &[]).is_err());
    assert!(parse("/definitely/missing.json", &[], &[]).is_err());
}
