//! The renders compared with the ones in `docs/screenshots/`.

use std::path::PathBuf;

use crate::harness::out_dir;

/// How far a pixel's channel may be from the reference's.
///
/// One further is a change, wherever it is: a moved block, a changed word or
/// glyph. The GPU on another Mac smooths glyph edges differently, by up to 40
/// in a channel as measured on the CI runner.
const EDGE_TOLERANCE: u8 = 48;

/// The share of a screen's pixels that may differ from the reference.
///
/// They differ by [`EDGE_TOLERANCE`] or less. They are the smoothed glyph
/// edges, about 0.2% of a screen full of text at most. A colour that shifts
/// slightly across a whole panel goes past it.
const EDGE_SHARE: f64 = 0.005;

/// Fails if a screen is no longer drawn the way its reference shows.
///
/// The references are in `docs/screenshots/`. The renders hold the clock still
/// (`coco_mcp::clock`), so a difference is a change to the screen. The failure
/// names each one, and `just accept-renders` takes the new renders as the
/// references once the change is meant.
pub(crate) fn compare_with_references() {
    let docs = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/screenshots");
    let mut references: Vec<PathBuf> = std::fs::read_dir(&docs)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "png"))
        .collect();
    references.sort();
    let mut changed = Vec::new();
    for reference in &references {
        let name = reference
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let render = out_dir().join(&name);
        if !render.exists() {
            changed.push(format!("{name}: no flow draws it any more"));
            continue;
        }
        let want = image::open(reference).unwrap().to_rgba8();
        let got = image::open(&render).unwrap().to_rgba8();
        if want.dimensions() != got.dimensions() {
            changed.push(format!(
                "{name}: {:?} instead of {:?}",
                got.dimensions(),
                want.dimensions()
            ));
            continue;
        }
        let (mut edges, mut changes) = (0_usize, 0_usize);
        for (wanted, drawn) in want.pixels().zip(got.pixels()) {
            let most = wanted
                .0
                .iter()
                .zip(drawn.0.iter())
                .map(|(x, y)| x.abs_diff(*y))
                .max();
            match most {
                Some(0) | None => {}
                Some(difference) if difference <= EDGE_TOLERANCE => edges += 1,
                Some(_) => changes += 1,
            }
        }
        let share = edges as f64 / f64::from(want.width() * want.height());
        if changes > 0 {
            changed.push(format!("{name}: {changes} pixels changed"));
        } else if share > EDGE_SHARE {
            changed.push(format!(
                "{name}: {edges} pixels ({:.3}%) differ slightly",
                share * 100.
            ));
        }
    }
    assert!(
        changed.is_empty(),
        "{} of {} screens are not drawn as docs/screenshots/ shows them; \
         once the change is meant, `just accept-renders` takes the new \
         renders in target/screenshots/ as the references:\n  {}",
        changed.len(),
        references.len(),
        changed.join("\n  ")
    );
    eprintln!("{} screens match docs/screenshots/", references.len());
}
