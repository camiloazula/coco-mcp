//! Which kept keys go with the rows, servers and calls they were for.

use super::*;
use crate::views::log::log_list::fold_prefix;

const FIRST_ID: &str = "0198f3a2-7c1e-7000-8000-00000000000a";
const SECOND_ID: &str = "0198f3a2-7c1e-7000-8000-00000000000b";

fn keys(list: &[String]) -> HashSet<String> {
    list.iter().cloned().collect()
}

#[test]
fn the_folds_of_rows_that_left_are_dropped() {
    let kept = [
        format!("{}$", fold_prefix(FIRST_ID, 7)),
        format!("{}$.params", fold_prefix(FIRST_ID, 12)),
        format!("{}$", fold_prefix(SECOND_ID, 3)),
        format!("schema:{FIRST_ID}:6$"),
        "req:msg0$".to_owned(),
    ];
    let dropped = [
        format!("{}$.x", fold_prefix(FIRST_ID, 6)),
        format!("{}$", fold_prefix(FIRST_ID, 0)),
    ];
    let mut folds = keys(&[kept.as_slice(), dropped.as_slice()].concat());
    let gone = Gone::LogRows {
        server_id: FIRST_ID.into(),
        before: 7,
    };
    retain_live(&mut folds, &gone);
    assert_eq!(folds, keys(&kept));
}

#[test]
fn a_deleted_server_takes_every_key_it_scoped() {
    let kept = [
        format!("{}$", fold_prefix(SECOND_ID, 1)),
        format!("schema:{SECOND_ID}:t$"),
        format!("resp:{SECOND_ID}:Tools:x"),
        "hist:call-b$".to_owned(),
        "req:msg0$".to_owned(),
    ];
    let dropped = [
        format!("{}$", fold_prefix(FIRST_ID, 1)),
        format!("schema:{FIRST_ID}:t$"),
        format!("outschema:{FIRST_ID}:t$.properties"),
        format!("annot:{FIRST_ID}:t$"),
        format!("resp:{FIRST_ID}:Tools:x$"),
        format!("resp:{FIRST_ID}:Tools:x"),
        "hist:call-a$.content".to_owned(),
        // Content trees extend the prefix with letters: structured
        // content, a text block parsed as JSON.
        "hist:call-as$".to_owned(),
        "hist:call-ac0$".to_owned(),
        "hist:call-a".to_owned(),
        "args:call-a$".to_owned(),
    ];
    let mut folds = keys(&[kept.as_slice(), dropped.as_slice()].concat());
    let gone = Gone::Server {
        id: FIRST_ID.into(),
        calls: vec!["call-a".into()],
    };
    retain_live(&mut folds, &gone);
    assert_eq!(folds, keys(&kept));
}

#[test]
fn cleared_calls_take_only_their_own_keys() {
    let kept = [
        format!("resp:{FIRST_ID}:History:call-b"),
        "hist:call-b$".to_owned(),
        format!("schema:{FIRST_ID}:t$"),
    ];
    let dropped = ["hist:call-a$".to_owned(), "args:call-a$.x".to_owned()];
    let mut folds = keys(&[kept.as_slice(), dropped.as_slice()].concat());
    let gone = Gone::Calls {
        calls: vec!["call-a".into()],
    };
    retain_live(&mut folds, &gone);
    assert_eq!(folds, keys(&kept));
}
