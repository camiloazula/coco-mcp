//! The line plan of each tree, kept until its value or its folds change.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use serde_json::Value;

use super::Folds;
use super::plan::{Plan, plan};

/// Tree root keys, each with its plan.
///
/// The value and the fold revision the plan was made under are kept with it.
type Plans = HashMap<String, (Weak<Value>, u64, Rc<Plan>)>;

thread_local! {
    /// The line plan of each tree, by its root key.
    ///
    /// A plan walks the whole value, so a tree drawn on every frame from one
    /// value, such as a response's text parsed once in `Decoded`, plans it once
    /// per fold. A value built afresh for each render (the one clone
    /// `json_tree` makes) plans again, costing what that clone already costs.
    /// Plans of values since dropped are let go.
    static PLANS: RefCell<Plans> = RefCell::new(HashMap::new());
}

/// Returns the plan of the tree keyed `key` over `root` under `folds`.
///
/// It is planned only when `root` is not the value it was last planned from or
/// the folds have changed since.
pub(super) fn planned(root: &Rc<Value>, key: &str, folds: &Folds<'_>) -> Rc<Plan> {
    PLANS.with(|plans| {
        let mut plans = plans.borrow_mut();
        if let Some((value, rev, plan)) = plans.get(key)
            && *rev == folds.rev
            && value
                .upgrade()
                .is_some_and(|value| Rc::ptr_eq(&value, root))
        {
            return plan.clone();
        }
        let plan = Rc::new(plan(root, key, folds.collapsed));
        plans.retain(|_, (value, _, _)| value.strong_count() > 0);
        plans.insert(
            key.to_owned(),
            (Rc::downgrade(root), folds.rev, plan.clone()),
        );
        plan
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use serde_json::json;

    use super::*;
    use crate::views::json::Toggle;
    use crate::views::json::tree_scrolls::TreeScrolls;

    fn folds<'a>(
        collapsed: &'a HashSet<String>,
        rev: u64,
        toggle: &'a Toggle,
        scrolls: &'a TreeScrolls,
    ) -> Folds<'a> {
        Folds {
            collapsed,
            rev,
            toggle,
            scrolls,
        }
    }

    #[test]
    fn a_tree_is_planned_once_per_value_and_fold() {
        let toggle: Toggle = Rc::new(|_, _, _, _| {});
        let none = HashSet::new();
        let scrolls = TreeScrolls::default();
        let value = Rc::new(json!([1, 2, {"a": [3]}]));
        let first = planned(&value, "t$", &folds(&none, 0, &toggle, &scrolls));
        assert!(
            Rc::ptr_eq(
                &first,
                &planned(&value, "t$", &folds(&none, 0, &toggle, &scrolls))
            ),
            "kept"
        );
        let other = Rc::new(json!([1, 2, {"a": [3]}]));
        assert!(
            !Rc::ptr_eq(
                &first,
                &planned(&other, "t$", &folds(&none, 0, &toggle, &scrolls))
            ),
            "another value under the same key is planned afresh"
        );
        let refolded = planned(&value, "t$", &folds(&none, 1, &toggle, &scrolls));
        assert!(!Rc::ptr_eq(&first, &refolded), "and so is a fold");
    }
}
