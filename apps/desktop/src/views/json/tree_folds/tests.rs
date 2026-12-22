//! Which kept keys go with the rows, servers and calls they were for.

use super::*;
use crate::views::log::log_list::fold_prefix;

const A: &str = "0198f3a2-7c1e-7000-8000-00000000000a";
const B: &str = "0198f3a2-7c1e-7000-8000-00000000000b";

fn keys(list: &[String]) -> HashSet<String> {
    list.iter().cloned().collect()
}

#[test]
fn the_folds_of_rows_that_left_are_dropped() {
    let kept = [
        format!("{}$", fold_prefix(A, 7)),
        format!("{}$.params", fold_prefix(A, 12)),
        format!("{}$", fold_prefix(B, 3)),
        format!("schema:{A}:6$"),
        "req:msg0$".to_owned(),
    ];
    let dropped = [
        format!("{}$.x", fold_prefix(A, 6)),
        format!("{}$", fold_prefix(A, 0)),
    ];
    let mut folds = keys(&[kept.as_slice(), dropped.as_slice()].concat());
    let gone = Gone::LogRows {
        server_id: A.into(),
        before: 7,
    };
    retain_live(&mut folds, &gone);
    assert_eq!(folds, keys(&kept));
}

#[test]
fn a_deleted_server_takes_every_key_it_scoped() {
    let kept = [
        format!("{}$", fold_prefix(B, 1)),
        format!("schema:{B}:t$"),
        format!("resp:{B}:Tools:x"),
        "hist:call-b$".to_owned(),
        "req:msg0$".to_owned(),
    ];
    let dropped = [
        format!("{}$", fold_prefix(A, 1)),
        format!("schema:{A}:t$"),
        format!("outschema:{A}:t$.properties"),
        format!("annot:{A}:t$"),
        format!("resp:{A}:Tools:x$"),
        format!("resp:{A}:Tools:x"),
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
        id: A.into(),
        calls: vec!["call-a".into()],
    };
    retain_live(&mut folds, &gone);
    assert_eq!(folds, keys(&kept));
}

#[test]
fn cleared_calls_take_only_their_own_keys() {
    let kept = [
        format!("resp:{A}:History:call-b"),
        "hist:call-b$".to_owned(),
        format!("schema:{A}:t$"),
    ];
    let dropped = ["hist:call-a$".to_owned(), "args:call-a$.x".to_owned()];
    let mut folds = keys(&[kept.as_slice(), dropped.as_slice()].concat());
    let gone = Gone::Calls {
        calls: vec!["call-a".into()],
    };
    retain_live(&mut folds, &gone);
    assert_eq!(folds, keys(&kept));
}
