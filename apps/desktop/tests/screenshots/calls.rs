//! Tool calls, reads and prompts, from the form to the answer.

use coco_mcp::state::AppState;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{HeadlessAppContext, point, px};
use serde_json::json;

use crate::harness::{
    click_item, clipboard, item_index, response_text, snap, wait_for_request, wait_for_response,
};

/// The three server-initiated requests, each answered through its dialog.
pub(crate) fn server_requests_flow(
    cx: &mut HeadlessAppContext,
    handle: gpui_kit::WindowHandle<Root>,
    state: &gpui_kit::Entity<AppState>,
) {
    use coco_mcp::calls::ResponseStatus;
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("toggle-log", cx);
        window.click(("mode", 0usize), cx);
        window.render_frame(cx);
    })
    .unwrap();

    // elicitation/create: fill the requested form and accept.
    let elicit = item_index(cx, state, "elicit");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", elicit), cx);
        window.render_frame(cx);
        window.click("$.question", cx);
        window.input("Favourite number?", cx);
        window.click("call", cx);
    })
    .unwrap();
    wait_for_request(cx, handle, state);
    snap(cx, handle, "15-elicitation-dialog");
    cx.update_window(handle.into(), |_, window, cx| {
        assert!(window.try_find("request-dialog").is_some());
        window.click("$.answer", cx);
        window.input("42", cx);
        window.click("req-accept", cx);
        window.render_frame(cx);
    })
    .unwrap();
    assert_eq!(wait_for_response(cx, handle, state), ResponseStatus::Ok);
    assert_eq!(response_text(cx, state), "answer=42");
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("request-dialog").is_none(), "dialog closes");
    })
    .unwrap();

    // sampling/createMessage: type the assistant reply.
    let sample = item_index(cx, state, "sample");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", sample), cx);
        window.render_frame(cx);
        window.click("$.prompt", cx);
        window.input("Say hi", cx);
        window.click("call", cx);
    })
    .unwrap();
    wait_for_request(cx, handle, state);
    snap(cx, handle, "16-sampling-dialog");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("req-text", cx);
        window.input("Hello from Coco", cx);
        window.click("req-accept", cx);
    })
    .unwrap();
    assert_eq!(wait_for_response(cx, handle, state), ResponseStatus::Ok);
    let text = response_text(cx, state);
    assert!(text.contains("Hello from Coco"), "{text}");
    assert!(text.contains("coco-mcp"), "{text}");

    // roots/list: one URI per line.
    let roots = item_index(cx, state, "roots");
    cx.update_window(handle.into(), |_, window, cx| {
        click_item(window, roots, cx);
        window.render_frame(cx);
        window.click("call", cx);
    })
    .unwrap();
    wait_for_request(cx, handle, state);
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("req-roots", cx);
        window.input("file:///tmp/project", cx);
        window.click("req-accept", cx);
    })
    .unwrap();
    assert_eq!(wait_for_response(cx, handle, state), ResponseStatus::Ok);
    let text = response_text(cx, state);
    assert!(text.contains("file:///tmp/project"), "{text}");

    // Declining an elicitation reaches the server as `declined`.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", elicit), cx);
        window.render_frame(cx);
        window.click("call", cx);
    })
    .unwrap();
    wait_for_request(cx, handle, state);
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("req-decline", cx);
    })
    .unwrap();
    assert_eq!(wait_for_response(cx, handle, state), ResponseStatus::Ok);
    assert_eq!(response_text(cx, state), "declined");
}

/// Tool call with typed arguments, nested form, Markdown and PNG
/// resources, and a prompt, all through the real UI.
pub(crate) fn drive_calls(
    cx: &mut HeadlessAppContext,
    handle: gpui_kit::WindowHandle<Root>,
    state: &gpui_kit::Entity<AppState>,
) {
    use coco_mcp::calls::ResponseStatus;
    use coco_mcp::state::Mode;
    // Rows are found by name: the mock's lists grow.
    let add = item_index(cx, state, "add");
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(("item", add), cx);
        window.render_frame(cx);
        // Before the first call the form has the whole pane to itself.
        assert!(window.try_find("detail-input").is_some());
        assert!(
            window.try_find("response").is_none(),
            "nothing to split yet"
        );
        window.click("$.a", cx);
        window.input("2", cx);
        window.click("$.b", cx);
        window.input("3.5", cx);
        window.click("call", cx);
    })
    .unwrap();
    assert_eq!(wait_for_response(cx, handle, state), ResponseStatus::Ok);
    // Answered, the pane splits: the form and the response each scroll
    // on their own under the pinned header and toolbar.
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("detail-input").is_some());
        assert!(
            window.try_find("response-body").is_some(),
            "its own scroll view"
        );
        assert!(window.try_find("call").is_some(), "the toolbar stays put");
        // The separator settles where the short form ends, once the
        // form has been measured, and the response has the rest.
        for _ in 0..3 {
            window.render_frame(cx);
        }
        let input = window.find("detail-input").bounds().size.height;
        let response = window.find("response").bounds().size.height;
        assert!(
            input < response,
            "a short form leaves the response the rest: {input:?} vs {response:?}"
        );
    })
    .unwrap();
    let structured = cx
        .update(|cx| state.read(cx).response().unwrap().raw["structuredContent"]["value"].clone());
    assert_eq!(structured, json!(5.5));
    // The response header copies the whole result, and the toolbar copies
    // the request that produced it.
    let response_copy = cx.update(|cx| {
        let s = state.read(cx);
        let (server, mode, name) = s.response_key().unwrap();
        format!("resp:{server}:{mode:?}:{name}-copy")
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(response_copy, cx);
        window.render_frame(cx);
    })
    .unwrap();
    let copied: serde_json::Value =
        serde_json::from_str(&clipboard(cx).unwrap_or_default()).unwrap();
    assert_eq!(copied["structuredContent"]["value"], json!(5.5));
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("copy-request", cx);
        window.render_frame(cx);
    })
    .unwrap();
    let request: serde_json::Value =
        serde_json::from_str(&clipboard(cx).unwrap_or_default()).unwrap();
    assert_eq!(request["jsonrpc"], "2.0");
    assert_eq!(request["method"], "tools/call");
    assert_eq!(request["params"]["arguments"]["a"], json!(2.0));
    // The confirmation gives the status bar back after a few seconds.
    cx.background_executor
        .advance_clock(std::time::Duration::from_secs(5));
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx))
        .unwrap();
    assert!(
        cx.update(|cx| coco_mcp::clip::note(cx)).is_none(),
        "the copy confirmation expires"
    );
    snap(cx, handle, "07-tool-call");
    // The separator between the input and the response follows a drag,
    // and the fit that placed it does not snap it back.
    let (x, boundary, before) = cx
        .update_window(handle.into(), |_, window, _| {
            let bounds = window.find("detail-input").bounds();
            (bounds.center().x, bounds.bottom(), bounds.size.height)
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.drag(
            point(x, boundary - px(2.)),
            point(x, boundary + px(120.)),
            cx,
        );
        window.render_frame(cx);
    })
    .unwrap();
    let after = cx
        .update_window(handle.into(), |_, window, _| {
            window.find("detail-input").bounds().size.height
        })
        .unwrap();
    assert!(
        (after - before - px(120.)).abs() <= px(2.),
        "dragging the separator moves it and it stays: {before:?} -> {after:?}"
    );
    // The response collapses to its header, the input taking the height,
    // and the header brings it back.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("toggle-response", cx);
        window.render_frame(cx);
        assert!(
            window.try_find("response-body").is_none(),
            "response collapsed"
        );
        assert!(
            window.try_find("response-header").is_some(),
            "its header stays"
        );
    })
    .unwrap();
    snap(cx, handle, "07-response-collapsed");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("response-header", cx);
        window.render_frame(cx);
        assert!(
            window.try_find("response-body").is_some(),
            "response shown again"
        );
    })
    .unwrap();

    // The raw editor takes the input panel above the response, as the
    // form does; it is not sized by its content.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("tab-raw", cx);
    })
    .unwrap();
    snap(cx, handle, "07-raw-above-response");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("tab-form", cx);
    })
    .unwrap();

    // Nested form for `complex`, then the Raw tab.
    let complex = item_index(cx, state, "complex");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", complex), cx);
    })
    .unwrap();
    snap(cx, handle, "08-complex-form");
    // A nested object in the generated form folds and unfolds.
    cx.update_window(handle.into(), |_, window, cx| {
        assert!(
            window.try_find("fold$.user").is_some(),
            "nested object has a fold"
        );
        window.click("fold$.user", cx);
        window.render_frame(cx);
        assert!(
            window.try_find("$.user.name").is_none(),
            "folding hides the nested fields"
        );
        window.click("fold$.user", cx);
        window.render_frame(cx);
        assert!(
            window.try_find("$.user.name").is_some(),
            "unfolding restores them"
        );
    })
    .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("tab-raw", cx);
    })
    .unwrap();
    snap(cx, handle, "09-raw-json");
    // The editor takes its colours from the theme, in light as well.
    cx.update_window(handle.into(), |_, window, cx| {
        window.press("cmd-t", cx);
        window.render_frame(cx);
    })
    .unwrap();
    snap(cx, handle, "09-raw-json-light");
    cx.update_window(handle.into(), |_, window, cx| {
        window.press("cmd-t", cx);
        window.render_frame(cx);
    })
    .unwrap();
    // Every type the form draws, with the mixed cases, on `kinds`.
    let kinds = item_index(cx, state, "kinds");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", kinds), cx);
    })
    .unwrap();
    snap(cx, handle, "08-kinds-form");
    cx.update_window(handle.into(), |_, window, cx| {
        // A required nullable field starts as an input with a `null`
        // link; the link makes it null, and the null offers the value.
        assert!(window.try_find("$.score").is_some(), "score is an input");
        window.click("null$.score", cx);
        window.render_frame(cx);
        assert!(window.try_find("$.score").is_none(), "score is null");
        window.click("unnull$.score", cx);
        window.render_frame(cx);
        assert!(
            window.try_find("$.score").is_some(),
            "score is an input again"
        );
        // An optional field whose default is null is set to a value,
        // not to its default.
        assert!(
            window.try_find("$.nickname").is_none(),
            "nickname starts unset"
        );
        window.click("set$.nickname", cx);
        window.render_frame(cx);
        assert!(
            window.try_find("$.nickname").is_some(),
            "nickname is an input"
        );
        // Back to `complex`, which the steps below look at.
        window.click(("item", complex), cx);
    })
    .unwrap();

    // The Schema tab: what the server declared about the tool, foldable.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("tab-schema", cx);
        window.render_frame(cx);
        let server_id = state.read(cx).servers[0].record.id.clone();
        let root = format!("schema:{server_id}:complex$");
        let props = format!("{root}.$defs");
        assert!(window.try_find(root.clone()).is_some(), "schema tree shown");
        assert!(
            window.try_find(props.clone()).is_some(),
            "nested schema node"
        );
        window.click(root.clone(), cx);
        window.render_frame(cx);
        assert!(
            window.try_find(props).is_none(),
            "folding the schema root hides its children"
        );
        window.click(root, cx);
        window.render_frame(cx);
    })
    .unwrap();
    snap(cx, handle, "30-tool-schema");

    // `fail` returns isError.
    let fail = item_index(cx, state, "fail");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", fail), cx);
        window.render_frame(cx);
        window.click("$.message", cx);
        window.input("boom", cx);
        window.click("call", cx);
    })
    .unwrap();
    assert_eq!(
        wait_for_response(cx, handle, state),
        ResponseStatus::ToolError
    );

    // Pressing Call again while `sleep` is still out sends nothing: one
    // request, one answer, one history row.
    let sleep = item_index(cx, state, "sleep");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", sleep), cx);
        window.render_frame(cx);
        window.click("$.millis", cx);
        window.input("300", cx);
    })
    .unwrap();
    let before = cx.update(|cx| state.read(cx).count(Mode::History).unwrap());
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("call", cx);
        window.render_frame(cx);
        assert!(state.read(cx).response_pending(), "the first press sends");
        window.click("call", cx);
        window.press("cmd-enter", cx);
        window.render_frame(cx);
        assert!(state.read(cx).response_pending());
    })
    .unwrap();
    assert_eq!(wait_for_response(cx, handle, state), ResponseStatus::Ok);
    assert_eq!(response_text(cx, state), "slept 300ms");
    // Give any duplicate request time to come back before counting.
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        cx.run_until_parked();
    }
    let after = cx.update(|cx| state.read(cx).count(Mode::History).unwrap());
    assert_eq!(after, before + 1, "the repeated presses sent nothing");
    assert_eq!(response_text(cx, state), "slept 300ms");

    // Resources: a Markdown document, then a PNG.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("mode", 1usize), cx);
        window.render_frame(cx);
    })
    .unwrap();
    let readme = item_index(cx, state, "mock://md/readme");
    let pixel = item_index(cx, state, "mock://png/pixel");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", readme), cx);
        window.render_frame(cx);
        window.click("call", cx);
    })
    .unwrap();
    assert_eq!(wait_for_response(cx, handle, state), ResponseStatus::Ok);
    snap(cx, handle, "10-markdown-resource");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", pixel), cx);
        window.render_frame(cx);
        window.click("call", cx);
    })
    .unwrap();
    assert_eq!(wait_for_response(cx, handle, state), ResponseStatus::Ok);
    snap(cx, handle, "11-image-resource");

    // Prompt with an argument, then open the log.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("mode", 2usize), cx);
        window.render_frame(cx);
    })
    .unwrap();
    let greet = item_index(cx, state, "greet");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", greet), cx);
        window.render_frame(cx);
        window.click("arg-name", cx);
        window.input("Ada", cx);
        window.click("call", cx);
    })
    .unwrap();
    assert_eq!(wait_for_response(cx, handle, state), ResponseStatus::Ok);
    let text = cx.update(|cx| {
        state.read(cx).response().unwrap().raw["messages"][0]["content"]["text"].clone()
    });
    assert!(text.as_str().unwrap().contains("Ada"), "{text}");
    // A prompt's one message fills the response panel, like a tool's
    // one text block.
    let message = cx.update(|cx| {
        let (server, mode, name) = state.read(cx).response_key().unwrap();
        format!("resp:{server}:{mode:?}:{name}m0txt")
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find(message).is_some(),
            "the message's text area"
        );
    })
    .unwrap();
    snap(cx, handle, "65-prompt-answer");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("toggle-log", cx);
        window.render_frame(cx);
        // Filter tabs and Clear sit inside the header: they must not
        // bubble up to its toggle and close the drawer.
        window.click("requests", cx);
        window.render_frame(cx);
        assert!(
            state.read(cx).log_view.is_open,
            "filter click keeps the drawer open"
        );
        assert_eq!(
            state.read(cx).log_view.filter,
            coco_mcp::state::LogFilter::Requests
        );
        window.click("all", cx);
        window.render_frame(cx);
        assert!(state.read(cx).log_view.is_open);
        // A click in the gap between the controls is swallowed too.
        window.click("log-controls", cx);
        window.render_frame(cx);
        assert!(
            state.read(cx).log_view.is_open,
            "gap click keeps the drawer open"
        );
        window.click("clear-log", cx);
        window.render_frame(cx);
        assert!(
            state.read(cx).log_view.is_open,
            "clear keeps the drawer open"
        );
    })
    .unwrap();
    // Rows keep arriving after a clear; expand one and make sure the rows
    // beneath it are still laid out (variable-height list, not uniform).
    cx.update_window(handle.into(), |_, window, cx| {
        // The gap click above landed on the "errors" label; show everything again.
        window.click("all", cx);
        window.click(("mode", 0usize), cx);
        window.render_frame(cx);
    })
    .unwrap();
    // `bump` takes no arguments and has not been called yet in this flow.
    let bump = item_index(cx, state, "bump");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", bump), cx);
        window.render_frame(cx);
        window.click("call", cx);
    })
    .unwrap();
    assert_eq!(wait_for_response(cx, handle, state), ResponseStatus::Ok);
    // The wire events reach the log through their own channel; give it a
    // few turns of the executor to catch up with the response.
    let mut rows = 0;
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        cx.run_until_parked();
        rows = cx.update(|cx| state.read(cx).visible_log().len());
        if rows >= 2 {
            break;
        }
    }
    let (total, filter) = cx.update(|cx| {
        let s = state.read(cx);
        (
            s.server().map_or(0, |e| e.log.rows().len()),
            s.log_view.filter,
        )
    });
    assert!(
        rows >= 2,
        "log has rows after the call: visible {rows}, total {total}, filter {filter:?}"
    );
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(("log-row", 0usize), cx);
        window.render_frame(cx);
        // The element is named by the row's index, the model names the
        // row by its id, which the Clear above did not start again.
        let entry = &state.read(cx).servers[0];
        let first = entry.log.rows()[0].row_id;
        assert!(first > 0, "ids carry on after Clear");
        assert_eq!(state.read(cx).log_view.expanded, [first].into());
        assert!(
            window.try_find(("log-row", 1usize)).is_some(),
            "next row still rendered"
        );
        // The payload's own nodes fold; the row re-measures around them.
        // Tree keys are namespaced by server and name a row by its id.
        let root = format!("{}$", coco_mcp::views::fold_prefix(&entry.record.id, first));
        let meta = format!("{root}._meta");
        assert!(
            window.try_find(meta.clone()).is_some(),
            "nested payload node"
        );
        window.click(root.clone(), cx);
        window.render_frame(cx);
        assert!(
            window.try_find(meta.clone()).is_none(),
            "folding the payload root hides its children"
        );
        assert!(
            window.try_find(("log-row", 1usize)).is_some(),
            "rows still laid out"
        );
        window.click(root, cx);
        window.render_frame(cx);
        assert!(window.try_find(meta).is_some(), "unfolding restores them");
    })
    .unwrap();
    snap(cx, handle, "28-log-expanded");
    // Rows open independently: the second joins the first, and each
    // closes on its own.
    let ids: Vec<u64> = cx.update(|cx| {
        state.read(cx).servers[0].log.rows()[..2]
            .iter()
            .map(|r| r.row_id)
            .collect()
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("log-row", 1usize), cx);
        window.render_frame(cx);
        assert_eq!(
            state.read(cx).log_view.expanded,
            ids.iter().copied().collect(),
            "both rows open"
        );
    })
    .unwrap();
    snap(cx, handle, "62-log-two-rows");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("log-row", 1usize), cx);
        window.render_frame(cx);
        assert_eq!(state.read(cx).log_view.expanded, [ids[0]].into());
        window.click(("log-row", 0usize), cx);
        window.render_frame(cx);
        assert!(
            state.read(cx).log_view.expanded.is_empty(),
            "second click collapses"
        );
    })
    .unwrap();
    snap(cx, handle, "12-prompt-and-log");
}
