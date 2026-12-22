//! The input above the split, and the view that draws it.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, InteractiveElement, IntoElement, ParentElement, Pixels, Styled,
    TestSupportExt as _, canvas, div,
};

/// The input above the split.
pub(crate) struct InputBody {
    /// What it draws, one under another.
    pub views: Vec<AnyElement>,
    /// Whether they take the height they are given, rather than scroll in it.
    pub fills: bool,
}

/// Returns the view of the input, the tab body under the toolbar.
///
/// It is a scroll view. For a body that fills (one tree, which scrolls inside),
/// it is a column that gives it the height. A scrolling body reports the height
/// it lays out at into `measured`, for the split to fit.
pub(super) fn input_view(
    InputBody { views, fills }: InputBody,
    measured: Option<Rc<Cell<Option<Pixels>>>>,
) -> AnyElement {
    // A body that fills reports no height: the last one measured would
    // otherwise keep placing the separator for a body no longer shown.
    if fills && let Some(measured) = &measured {
        measured.set(None);
    }
    let body: AnyElement = match measured.filter(|_| !fills) {
        Some(measured) => div()
            .relative()
            .w_full()
            .child(
                canvas(
                    move |bounds, _, _| measured.set(Some(bounds.size.height)),
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .children(views)
            .into_any_element(),
        // A body that fills is a column that hands the height down; a plain
        // block would stop it here and the body would shrink to its content.
        None => div()
            .w_full()
            .when(fills, |wrap| wrap.flex_1().min_h_0().flex().flex_col())
            .children(views)
            .into_any_element(),
    };
    div()
        .id("detail-input")
        .size_full()
        .min_h_0()
        .when(
            !fills,
            gpui_kit::StatefulInteractiveElement::overflow_y_scroll,
        )
        .when(fills, |view| view.flex().flex_col())
        .child(body)
        .test_support()
        .into_any_element()
}
