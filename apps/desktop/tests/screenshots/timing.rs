//! How long large answers take to draw, measured only when asked for.

use std::fmt::Write as _;

use coco_mcp::views::Workspace;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, px, size};
use serde_json::json;

use crate::demo::demo_state;
use crate::harness::{context, item_index, snap};

/// TEMPORARY: frame timings over large results.
pub(crate) fn timing_flow() {
    use mcp_store::{CallKind, CallRecord, CallStatus};
    let mut cx = context();
    let mut state = demo_state(true);
    let server_id = state.servers[0].record.id.clone();
    let call = |id: &str, name: &str, result: serde_json::Value| CallRecord {
        id: id.into(),
        server_id: server_id.clone(),
        kind: CallKind::Tool,
        name: name.into(),
        args: json!({}),
        result: Some(result),
        status: CallStatus::Ok,
        error: None,
        elapsed_ms: 40,
        at: time::OffsetDateTime::UNIX_EPOCH,
        agent: None,
    };
    let rows = |n: usize| -> serde_json::Value {
        serde_json::Value::Array((0..n).map(|i| json!({"id": i, "ok": true})).collect())
    };
    let text = |n: usize| json!({"content": [{"type": "text", "text": rows(n).to_string()}]});
    let structured = |n: usize| {
        let v = json!({"rows": rows(n)});
        json!({"structuredContent": v, "content": [{"type": "text", "text": v.to_string()}]})
    };
    state.servers[0].history.push(call(
        "call-base",
        "baseline",
        json!({"content": [{"type": "text", "text": "hi"}]}),
    ));
    state.servers[0]
        .history
        .push(call("call-t1k", "text_1k", text(1_000)));
    state.servers[0]
        .history
        .push(call("call-t8k", "text_8k", text(8_000)));
    state.servers[0]
        .history
        .push(call("call-t100k", "text_100k", text(100_000)));
    state.servers[0]
        .history
        .push(call("call-s8k", "structured_8k", structured(8_000)));
    let prose = |bytes: usize| {
        let mut s = String::new();
        let mut n = 1;
        while s.len() < bytes {
            let _ = writeln!(
                s,
                "Line {n}: the quick brown fox jumps over the lazy dog and reads the log again."
            );
            n += 1;
        }
        s
    };
    let plain = |bytes: usize| json!({"content": [{"type": "text", "text": prose(bytes)}]});
    let md = |bytes: usize| {
        let mut s = String::from("# Long\n\n");
        let mut n = 1;
        while s.len() < bytes {
            let _ = write!(
                s,
                "## Section {n}\n\nParagraph {n} with **bold** and `code`.\n\n- one\n- two\n\n```json\n{{\"n\": {n}}}\n```\n\n"
            );
            n += 1;
        }
        json!({"content": [{"type": "resource", "resource": {"uri": "mock://md/long", "mimeType": "text/markdown", "text": s}}]})
    };
    state.servers[0]
        .history
        .push(call("call-p256", "plain_256k", plain(256 * 1024)));
    state.servers[0]
        .history
        .push(call("call-p2m", "plain_2m", plain(2 * 1024 * 1024)));
    state.servers[0]
        .history
        .push(call("call-m256", "markdown_256k", md(256 * 1024)));
    let state = cx.update(|cx| cx.new(|_| state));
    let state_for_window = state.clone();
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let view = cx.new(|cx| Workspace::new(state_for_window, window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(("mode", 3usize), cx);
        window.render_frame(cx);
    })
    .unwrap();
    let cases: [(&str, &str, &str); 7] = [
        ("baseline", "call-base", "c0"),
        ("text_1k", "call-t1k", "c0"),
        ("text_8k", "call-t8k", "c0"),
        ("text_100k", "call-t100k", "c0"),
        ("structured_8k", "call-s8k", "s"),
        ("plain_2m", "call-p2m", "c0"),
        ("markdown_256k", "call-m256", "c0"),
    ];
    for (name, id, tree) in cases {
        let row = item_index(&mut cx, &state, name);
        cx.update_window(handle.into(), |_, window, cx| {
            window.click(("item", row), cx);
            window.render_frame(cx);
            let reveal = gpui_kit::SharedString::from(format!("hist:{id}-reveal"));
            if window.try_find(reveal.clone()).is_some() {
                let t = std::time::Instant::now();
                window.click(reveal, cx);
                let clicked = t.elapsed();
                window.render_frame(cx);
                eprintln!(
                    "TIMING {name:<14} first frame {:?} (click {clicked:?})",
                    t.elapsed()
                );
            }
        })
        .unwrap();
        // Whatever the result parses in the background, let it finish.
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(25));
            cx.run_until_parked();
            cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx))
                .unwrap();
        }
        cx.update_window(handle.into(), |_, window, cx| {
            let time = |window: &mut gpui_kit::Window, cx: &mut gpui_kit::App, label: &str| {
                let mut worst = std::time::Duration::ZERO;
                let frames: u32 = std::env::var("COCO_TIMING_FRAMES")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(10);
                let start = std::time::Instant::now();
                for _ in 0..frames {
                    let t = std::time::Instant::now();
                    window.render_frame(cx);
                    worst = worst.max(t.elapsed());
                }
                let avg = start.elapsed() / frames;
                eprintln!("TIMING {name:<14} {label:<10} avg {avg:?} worst {worst:?}");
            };
            time(window, cx, "as drawn");
            if name == "markdown_256k" {
                assert!(
                    window
                        .try_find(gpui_kit::SharedString::from(format!("hist:{id}c0mdbox")))
                        .is_some(),
                    "the document box is drawn"
                );
            }
            let root = format!("hist:{id}{tree}$");
            let key = gpui_kit::SharedString::from(if tree == "c0" {
                root
            } else {
                format!("{root}.rows")
            });
            if window.try_find(key.clone()).is_some() {
                window.click(key, cx);
                window.render_frame(cx);
                time(window, cx, "root folded");
            }
        })
        .unwrap();
        if name == "markdown_256k" {
            snap(&mut cx, handle, "timing-markdown");
        }
    }
}
