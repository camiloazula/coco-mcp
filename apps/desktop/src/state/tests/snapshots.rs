//! When the banner over a changed server shows.

use super::*;

#[test]
fn diff_banner_visibility() {
    let mut state = demo();
    assert!(state.visible_diff().is_none());
    let snap = state.servers[0].snapshot().unwrap().clone();
    state.servers[0].banner.diff = Some(mcp_diff::diff(None, &snap));
    assert!(
        state.visible_diff().is_none(),
        "first snapshot has no banner"
    );
    let mut other = snap.clone();
    other.tools.pop();
    state.servers[0].banner.diff = Some(mcp_diff::diff(Some(&snap), &other));
    assert!(state.visible_diff().unwrap().has_breaking());
    state.servers[0].banner.is_dismissed = true;
    assert!(state.visible_diff().is_none());
}
