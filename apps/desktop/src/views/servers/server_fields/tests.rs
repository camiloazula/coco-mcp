//! The server form's text read into values, and written back.

use super::*;

#[test]
fn pairs_round_trip() {
    let mut map = BTreeMap::new();
    map.insert("A".to_owned(), "1".to_owned());
    map.insert("X-B".to_owned(), "two".to_owned());
    assert_eq!(join_pairs(&map, '='), "A=1\nX-B=two");
    assert_eq!(join_pairs(&map, ':'), "A: 1\nX-B: two");
    assert_eq!(parse_pairs(&join_pairs(&map, ':'), ':').unwrap(), map);
}

#[test]
fn pairs_parse_and_reject() {
    let env = parse_pairs("A=1\n\n B = two \n", '=').unwrap();
    assert_eq!(env["A"], "1");
    assert_eq!(env["B"], "two");
    assert!(parse_pairs("novalue", '=').is_err());
    let headers = parse_pairs("X-A: 1", ':').unwrap();
    assert_eq!(headers["X-A"], "1");
}

#[test]
fn untouched_text_keeps_the_stored_value() {
    let dir = Some(PathBuf::from("/tmp/ends with a space "));
    let kept = KeptText::new("/tmp/ends with a space ", dir.clone());
    let parsed = |text: &str| Ok(parse_cwd(text));
    assert_eq!(
        resolve(Some(&kept), "/tmp/ends with a space ", parsed),
        Ok(dir)
    );
    assert_eq!(
        resolve(Some(&kept), " /srv/other ", parsed),
        Ok(Some(PathBuf::from("/srv/other")))
    );
    assert_eq!(resolve(Some(&kept), "", parsed), Ok(None));
    assert_eq!(resolve(None, "/tmp/x", parsed), Ok(Some("/tmp/x".into())));
}

#[test]
fn an_edited_command_line_is_parsed_and_errors_surface() {
    let stored = ("srv".to_owned(), vec!["a\nb".to_owned()]);
    let kept = KeptText::new("srv 'a b'", stored.clone());
    assert_eq!(resolve(Some(&kept), "srv 'a b'", parse_command), Ok(stored));
    assert_eq!(
        resolve(Some(&kept), r#"srv --verbose "a b""#, parse_command),
        Ok((
            "srv".to_owned(),
            vec!["--verbose".to_owned(), "a b".to_owned()]
        ))
    );
    assert!(resolve(Some(&kept), r#"srv "a"#, parse_command).is_err());
    assert_eq!(parse_command("   "), Err("Command is required".to_owned()));
}

fn pairs(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

#[test]
fn an_untouched_map_keeps_what_its_text_cannot_show() {
    let parse = |text: &str| parse_pairs(text, '=');
    let env = pairs(&[
        ("CERT", "-----BEGIN-----\nMIIBAB==\n-----END-----"),
        ("PADDED", "  spaced  "),
    ]);
    let text = join_pairs(&env, '=');
    assert!(parse(&text).is_err(), "`-----END-----` has no `=`");
    let kept = KeptText::new(text.clone(), env.clone());
    assert_eq!(resolve(Some(&kept), &text, parse), Ok(env));
    assert_eq!(
        resolve(Some(&kept), "PADDED=  spaced  ", parse),
        Ok(pairs(&[("PADDED", "spaced")])),
        "edited text is parsed"
    );
    // Base64 padding on a line of its own reads as a key, silently.
    let padded = pairs(&[("KEY", "MIIB\nAB==")]);
    let text = join_pairs(&padded, '=');
    assert_eq!(parse(&text), Ok(pairs(&[("KEY", "MIIB"), ("AB", "=")])));
    assert_eq!(
        resolve(
            Some(&KeptText::new(text.clone(), padded.clone())),
            &text,
            parse
        ),
        Ok(padded)
    );

    let parse = |text: &str| parse_pairs(text, ':');
    let headers = pairs(&[("X-Note", "first\nSecond: line"), ("X-Pad", " v ")]);
    let text = join_pairs(&headers, ':');
    assert_eq!(
        parse(&text),
        Ok(pairs(&[
            ("X-Note", "first"),
            ("Second", "line"),
            ("X-Pad", "v")
        ]))
    );
    let kept = KeptText::new(text.clone(), headers.clone());
    assert_eq!(resolve(Some(&kept), &text, parse), Ok(headers));
    assert_eq!(
        resolve(Some(&kept), "X-Pad: w", parse),
        Ok(pairs(&[("X-Pad", "w")]))
    );
}

#[test]
fn a_blank_working_directory_is_the_apps_own() {
    assert_eq!(parse_cwd("  "), None);
    assert_eq!(parse_cwd(" /work dir "), Some(PathBuf::from("/work dir")));
}
