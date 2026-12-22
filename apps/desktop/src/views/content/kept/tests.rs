//! What is decoded, parsed or copied once, and when it is dropped.

use super::*;
use base64::Engine as _;

fn encoded(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn parts(contents: &Contents) -> (Option<Arc<Image>>, Arc<[u8]>) {
    contents.as_ref().unwrap().clone()
}

#[test]
fn a_blob_is_decoded_once_while_it_is_drawn() {
    let mut decoded = Decoded::default();
    let text = encoded(b"not really a png, but bytes all the same");
    decoded.begin_frame();
    let (image, bytes) = parts(decoded.blob("respx0", &text, Some(ImageFormat::Png)));
    decoded.end_frame();
    decoded.begin_frame();
    let (again, same) = parts(decoded.blob("respx0", &text, Some(ImageFormat::Png)));
    decoded.end_frame();
    assert!(
        Arc::ptr_eq(&bytes, &same),
        "the bytes were not decoded again"
    );
    assert!(Arc::ptr_eq(&image.unwrap(), &again.unwrap()));
    assert_eq!(&*bytes, b"not really a png, but bytes all the same");
}

#[test]
fn another_text_under_the_same_id_is_decoded_afresh() {
    let mut decoded = Decoded::default();
    let first = encoded(b"first blob");
    let second = encoded(b"other blob");
    assert_eq!(first.len(), second.len());
    decoded.begin_frame();
    let (_, before) = parts(decoded.blob("respc0", &first, None));
    let (image, after) = parts(decoded.blob("respc0", &second, None));
    assert!(image.is_none(), "not an image type");
    assert!(!Arc::ptr_eq(&before, &after));
    assert_eq!(&*after, b"other blob");
}

#[test]
fn the_same_text_in_a_newer_answer_is_parsed_afresh() {
    let mut decoded = Decoded::default();
    let text = r#"{"value": 1}"#.to_owned();
    decoded.begin_frame();
    decoded.answer(1);
    let first = decoded.json("respc0", &text).unwrap();
    assert!(Rc::ptr_eq(&first, &decoded.json("respc0", &text).unwrap()));
    decoded.answer(2);
    let second = decoded.json("respc0", &text).unwrap();
    assert!(!Rc::ptr_eq(&first, &second), "not the old answer's parse");
}

#[test]
fn a_stamp_follows_the_text_and_the_answer() {
    let mut decoded = Decoded::default();
    decoded.begin_frame();
    decoded.answer(1);
    let text = "plain words".to_owned();
    let first = decoded.stamp("respc0", &text);
    assert_eq!(first, decoded.stamp("respc0", &text), "the same text");
    let other = "other words".to_owned();
    assert_ne!(first, decoded.stamp("respc0", &other));
    decoded.answer(2);
    assert_ne!(
        first,
        decoded.stamp("respc0", &text),
        "the same text in a newer answer"
    );
}

#[test]
fn a_tree_value_is_cloned_once_per_answer() {
    let mut decoded = Decoded::default();
    let value = serde_json::json!({"rows": [1, 2, 3]});
    decoded.begin_frame();
    decoded.answer(1);
    let first = decoded.value("resps", &value);
    assert!(Rc::ptr_eq(&first, &decoded.value("resps", &value)));
    decoded.answer(2);
    assert!(
        !Rc::ptr_eq(&first, &decoded.value("resps", &value)),
        "another answer at the same address"
    );
    let rest = || serde_json::json!({"isError": true});
    let kept = decoded.owned("respo", rest());
    assert!(
        Rc::ptr_eq(&kept, &decoded.owned("respo", rest())),
        "the same fields"
    );
    assert!(!Rc::ptr_eq(
        &kept,
        &decoded.owned("respo", serde_json::json!({"x": 1}))
    ));
    decoded.end_frame();
    decoded.begin_frame();
    decoded.end_frame();
    assert!(decoded.values.is_empty(), "not drawn, dropped");
}

#[test]
fn invalid_base64_is_reported() {
    let mut decoded = Decoded::default();
    decoded.begin_frame();
    let contents = decoded.blob("respx0", "not base64 at all!", Some(ImageFormat::Png));
    assert!(
        contents
            .as_ref()
            .is_err_and(|error| error.to_string().starts_with("invalid base64"))
    );
}

#[test]
fn what_a_frame_did_not_draw_is_dropped() {
    let mut decoded = Decoded::default();
    let text = encoded(b"pixels");
    decoded.begin_frame();
    decoded.blob("a", &text, None);
    decoded.blob("b", &text, None);
    decoded.shared("c", "text");
    decoded.end_frame();
    assert_eq!((decoded.blobs.len(), decoded.texts.len()), (2, 1));
    decoded.begin_frame();
    decoded.blob("a", &text, None);
    decoded.end_frame();
    assert!(decoded.blobs.contains_key("a"));
    assert!(!decoded.blobs.contains_key("b"), "b was not drawn");
    assert!(decoded.texts.is_empty(), "c was not drawn");
}

#[test]
fn a_text_block_is_parsed_and_copied_once_while_it_is_drawn() {
    let mut decoded = Decoded::default();
    let text = r#"{"rows": [1, 2, 3]}"#.to_owned();
    let structured = serde_json::json!({"rows": [1, 2, 3]});
    decoded.begin_frame();
    let parsed = decoded.json("respc0", &text).unwrap();
    let shared = decoded.shared("respc0", &text);
    assert!(decoded.mirrors("respc0", &text, &structured));
    decoded.end_frame();
    decoded.begin_frame();
    let again = decoded.json("respc0", &text).unwrap();
    assert!(Rc::ptr_eq(&parsed, &again), "not parsed again");
    assert_eq!(decoded.shared("respc0", &text), shared);
    // The comparison is kept with the text, not made again.
    assert!(decoded.mirrors("respc0", &text, &serde_json::json!(null)));
    decoded.end_frame();
    // Another text under the id starts over.
    let other = "plain words".to_owned();
    decoded.begin_frame();
    assert!(decoded.json("respc0", &other).is_none());
    assert!(!decoded.mirrors("respc0", &other, &structured));
    assert_eq!(decoded.shared("respc0", &other), "plain words");
}
