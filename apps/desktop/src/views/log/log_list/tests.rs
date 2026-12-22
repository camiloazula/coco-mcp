//! Where the log scrolls as rows open, close, arrive and leave.

use super::*;
use gpui_kit::ListOffset;

/// Returns a log of `len` rows with ids from `first`, of which `visible` pass.
fn log(server: &str, first: u64, len: usize, visible: &[usize]) -> LogRows {
    LogRows {
        server: Some(server.to_owned()),
        first,
        next: first + len as u64,
        visible: visible.to_vec(),
        filter: LogFilter::All,
        min_level: None,
        needle: String::new(),
        expanded: BTreeSet::new(),
    }
}

fn scroll(list: &LogList, item_ix: usize) {
    list.state.scroll_to(ListOffset {
        item_ix,
        offset_in_item: px(0.),
    });
}

fn top(list: &LogList) -> usize {
    list.state.logical_scroll_top().item_ix
}

#[test]
fn a_toggled_row_starts_at_the_top_open_or_closed() {
    let mut list = LogList::default();
    list.sync(log("a", 0, 40, &(0..40).collect::<Vec<_>>()), 0);
    scroll(&list, 30);
    // Opening row 12 brings it to the top.
    let mut open = log("a", 0, 40, &(0..40).collect::<Vec<_>>());
    open.expanded = [12].into();
    list.sync(open, 0);
    assert_eq!(top(&list), 12, "the opened row is the first drawn");
    // Scrolled away and closed again, it is the first drawn again.
    scroll(&list, 25);
    list.sync(log("a", 0, 40, &(0..40).collect::<Vec<_>>()), 0);
    assert_eq!(top(&list), 12, "the closed row is the first drawn");
    // Folding a node inside an open row is not a toggle.
    let mut open = log("a", 0, 40, &(0..40).collect::<Vec<_>>());
    open.expanded = [12].into();
    list.sync(open, 0);
    scroll(&list, 20);
    let mut same = log("a", 0, 40, &(0..40).collect::<Vec<_>>());
    same.expanded = [12].into();
    list.sync(same, 1);
    assert_eq!(
        top(&list),
        20,
        "a fold inside the row leaves the scroll alone"
    );
    // Another server's list is not scrolled by the id it carries over.
    scroll(&list, 5);
    let mut other = log("b", 0, 40, &(0..40).collect::<Vec<_>>());
    other.expanded = [30].into();
    list.sync(other, 1);
    assert_ne!(top(&list), 30);
}

#[test]
fn rows_open_independently_and_only_a_click_scrolls() {
    let mut list = LogList::default();
    let all = || log("a", 0, 40, &(0..40).collect::<Vec<_>>());
    let mut one = all();
    one.expanded = [12].into();
    list.sync(one, 0);
    // A second row opens under the first, and is the one brought up.
    let mut two = all();
    two.expanded = [12, 30].into();
    list.sync(two, 0);
    assert_eq!(top(&list), 30, "the row just opened is the first drawn");
    // Clear closes both at once: nothing to bring to the top.
    scroll(&list, 5);
    list.sync(all(), 0);
    assert_eq!(top(&list), 5, "several rows closing is not a click");
}

#[test]
fn rows_dropped_at_the_cap_leave_the_front_of_the_list() {
    let mut list = LogList::default();
    list.sync(log("a", 0, 5, &[0, 1, 2, 3, 4]), 0);
    scroll(&list, 3);
    // Full: one row in, the oldest out, the count unchanged.
    list.sync(log("a", 1, 5, &[0, 1, 2, 3, 4]), 0);
    assert_eq!(list.state.item_count(), 5);
    assert_eq!(top(&list), 2, "the same row stays at the top");
}

#[test]
fn a_filtered_list_drops_only_the_rows_it_held() {
    let mut list = LogList::default();
    // Rows 0, 2 and 4 pass, scrolled to row 4.
    list.sync(log("a", 0, 5, &[0, 2, 4]), 0);
    scroll(&list, 2);
    // Rows 0 and 1 dropped, 5 and 6 appended, and 6 passes.
    list.sync(log("a", 2, 5, &[0, 2, 4]), 0);
    assert_eq!(list.state.item_count(), 3);
    assert_eq!(top(&list), 1, "row 4 is now second");
}

#[test]
fn clearing_or_switching_servers_starts_over() {
    let mut list = LogList::default();
    list.sync(log("a", 0, 5, &[0, 1, 2, 3, 4]), 0);
    scroll(&list, 3);
    // Cleared, then one new row.
    list.sync(log("a", 5, 1, &[0]), 0);
    assert_eq!((list.state.item_count(), top(&list)), (1, 0));
    list.sync(log("a", 5, 4, &[0, 1, 2, 3]), 0);
    assert_eq!(list.state.item_count(), 4, "appends splice");
    scroll(&list, 2);
    // Another server, whose row ids overlap this one's.
    list.sync(log("b", 0, 9, &[0, 1, 2, 3, 4, 5, 6, 7, 8]), 0);
    assert_eq!((list.state.item_count(), top(&list)), (9, 0));
}

#[test]
fn another_text_filter_starts_over() {
    let mut list = LogList::default();
    list.sync(log("a", 0, 5, &[1, 3]), 0);
    scroll(&list, 1);
    // A letter deleted: rows already logged pass that did not before,
    // which no splice of appended and dropped rows accounts for.
    let mut typed = log("a", 0, 5, &[0, 1, 2, 3, 4]);
    typed.needle = "li".into();
    list.sync(typed, 0);
    assert_eq!((list.state.item_count(), top(&list)), (5, 0));
    assert_eq!(list.row_at(4), Some(4));
}

#[test]
fn a_position_names_the_log_row_it_draws() {
    let mut list = LogList::default();
    assert_eq!(list.row_at(0), None, "nothing synced yet");
    // Rows 0, 2 and 4 pass the filter.
    list.sync(log("a", 0, 5, &[0, 2, 4]), 0);
    let rows = |list: &LogList| [0, 1, 2, 3].map(|position| list.row_at(position));
    assert_eq!(rows(&list), [Some(0), Some(2), Some(4), None]);
    // Rows 0 and 1 dropped and 5 and 6 appended: rows 2, 4 and 6 pass,
    // now at indices 0, 2 and 4.
    list.sync(log("a", 2, 5, &[0, 2, 4]), 0);
    assert_eq!(rows(&list), [Some(0), Some(2), Some(4), None]);
    assert_eq!(list.state.item_count(), 3);
    // Another filter shows other rows at the same positions.
    let mut stderr = log("a", 2, 5, &[1, 3]);
    stderr.filter = LogFilter::Stderr;
    list.sync(stderr, 0);
    assert_eq!(rows(&list), [Some(1), Some(3), None, None]);
}

#[test]
fn a_fold_key_names_the_row_it_was_built_for() {
    let server = "0198f3a2-7c1e-7000-8000-0000000000aa";
    let prefix = fold_prefix(server, 42);
    assert_eq!(fold_row(&format!("{prefix}$")), Some((server, 42)));
    assert_eq!(
        fold_row(&format!("{prefix}$.params[0].a:b$c")),
        Some((server, 42)),
        "any node under the payload"
    );
    assert_eq!(fold_row(&format!("schema:{server}:42$")), None);
    assert_eq!(fold_row(&format!("log:{server}:tool$")), None);
    assert_eq!(fold_row(&prefix), None, "a prefix is not a node");
}
