//! How long large answers take to draw, measured only when asked for.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use coco_mcp::state::Mode;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{App, SharedString, Window};
use serde_json::{Value, json};

use crate::demo::demo_state;
use crate::harness::{item_index, snap};
use crate::large_answers::tool_call;
use crate::protocol::{Live, open};

/// The results timed: the name of the call, its id and its tree.
const CASES: [(&str, &str, &str); 7] = [
    ("baseline", "call-base", "c0"),
    ("text_1k", "call-t1k", "c0"),
    ("text_8k", "call-t8k", "c0"),
    ("text_100k", "call-t100k", "c0"),
    ("structured_8k", "call-s8k", "s"),
    ("plain_2m", "call-p2m", "c0"),
    ("markdown_256k", "call-m256", "c0"),
];

/// Prints how long a frame takes over each of several large results.
pub(crate) fn timing_flow() {
    let mut state = demo_state(true);
    let server_id = state.servers[0].record.id.clone();
    for (id, name, result) in [
        ("call-base", "baseline", text_block("hi")),
        ("call-t1k", "text_1k", text_block(&rows(1_000).to_string())),
        ("call-t8k", "text_8k", text_block(&rows(8_000).to_string())),
        (
            "call-t100k",
            "text_100k",
            text_block(&rows(100_000).to_string()),
        ),
        ("call-s8k", "structured_8k", structured(8_000)),
        ("call-p256", "plain_256k", text_block(&prose(256 * 1024))),
        ("call-p2m", "plain_2m", text_block(&prose(2 * 1024 * 1024))),
        ("call-m256", "markdown_256k", markdown(256 * 1024)),
    ] {
        let call = tool_call(&server_id, id, name, result);
        state.servers[0].history.push(call);
    }
    let mut live = open(state, mcp_store::Store::open_in_memory().unwrap());
    live.show(Mode::History);
    for (name, id, tree) in CASES {
        reveal(&mut live, name, id);
        // Whatever the result parses in the background, let it finish.
        for _ in 0..4 {
            live.settle();
            live.ui(|_, _| {});
        }
        time_frames(&mut live, name, id, tree);
        if name == "markdown_256k" {
            snap(&mut live.cx, live.handle, "timing-markdown");
        }
    }
}

/// Returns `count` rows of two fields.
fn rows(count: usize) -> Value {
    Value::Array((0..count).map(|i| json!({"id": i, "ok": true})).collect())
}

/// Returns a result of one block of `text`.
fn text_block(text: &str) -> Value {
    json!({"content": [{"type": "text", "text": text}]})
}

/// Returns a result of `count` rows, structured and as text.
fn structured(count: usize) -> Value {
    let content = json!({"rows": rows(count)});
    json!({
        "structuredContent": content,
        "content": [{"type": "text", "text": content.to_string()}],
    })
}

/// Returns numbered lines of plain text, `bytes` long or a little more.
fn prose(bytes: usize) -> String {
    let mut text = String::new();
    let mut n = 1;
    while text.len() < bytes {
        let _ = writeln!(
            text,
            "Line {n}: the quick brown fox jumps over the lazy dog and reads the log again."
        );
        n += 1;
    }
    text
}

/// Returns a Markdown document, `bytes` long or a little more.
fn markdown(bytes: usize) -> Value {
    let mut text = String::from("# Long\n\n");
    let mut n = 1;
    while text.len() < bytes {
        let _ = write!(
            text,
            "## Section {n}\n\nParagraph {n} with **bold** and `code`.\n\n- one\n- two\n\n```json\n{{\"n\": {n}}}\n```\n\n"
        );
        n += 1;
    }
    let resource = json!({"uri": "mock://md/long", "mimeType": "text/markdown", "text": text});
    json!({"content": [{"type": "resource", "resource": resource}]})
}

/// Selects the call `name`, and times its first frame if it is held back.
fn reveal(live: &mut Live, name: &str, id: &str) {
    let row = item_index(&mut live.cx, &live.state, name);
    live.ui(|window, cx| {
        window.click(("item", row), cx);
        window.render_frame(cx);
        let reveal = SharedString::from(format!("hist:{id}-reveal"));
        if window.try_find(reveal.clone()).is_some() {
            let start = Instant::now();
            window.click(reveal, cx);
            let clicked = start.elapsed();
            window.render_frame(cx);
            eprintln!(
                "TIMING {name:<14} first frame {:?} (click {clicked:?})",
                start.elapsed()
            );
        }
    });
}

/// Times the frames of a result as it is drawn, then with its root folded.
fn time_frames(live: &mut Live, name: &str, id: &str, tree: &str) {
    live.ui(|window, cx| {
        time(name, "as drawn", window, cx);
        if name == "markdown_256k" {
            assert!(
                window
                    .try_find(SharedString::from(format!("hist:{id}c0mdbox")))
                    .is_some(),
                "the document box is drawn"
            );
        }
        let root = format!("hist:{id}{tree}$");
        let key = SharedString::from(if tree == "c0" {
            root
        } else {
            format!("{root}.rows")
        });
        if window.try_find(key.clone()).is_some() {
            window.click(key, cx);
            window.render_frame(cx);
            time(name, "root folded", window, cx);
        }
    });
}

/// Prints the average and the worst of `COCO_TIMING_FRAMES` frames, or ten.
fn time(name: &str, label: &str, window: &mut Window, cx: &mut App) {
    let frames: u32 = std::env::var("COCO_TIMING_FRAMES")
        .ok()
        .and_then(|frames| frames.parse().ok())
        .unwrap_or(10);
    let mut worst = Duration::ZERO;
    let start = Instant::now();
    for _ in 0..frames {
        let frame = Instant::now();
        window.render_frame(cx);
        worst = worst.max(frame.elapsed());
    }
    let average = start.elapsed() / frames;
    eprintln!("TIMING {name:<14} {label:<10} avg {average:?} worst {worst:?}");
}
