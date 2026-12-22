//! The README's animated tour, made of the renders.

use crate::harness::out_dir;

/// The screens the README's animated tour shows, in order, with how long each
/// stays.
///
/// Every name is a render a flow above wrote.
const TOUR: &[(&str, u32)] = &[
    ("04-add-server-placeholder", 1800),
    ("01-connected", 1800),
    ("07-tool-call", 2200),
    ("28-log-expanded", 2200),
    ("15-elicitation-dialog", 1800),
    ("18-history-detail", 2000),
    ("20-diff-details", 2200),
    ("21-command-palette", 2400),
];

/// Width of the tour: half the render.
///
/// The file then stays small, and the README column is not asked for more than
/// it has.
const TOUR_WIDTH: u32 = 1200;

/// Writes `tour.gif` from the renders in [`TOUR`], looping.
///
/// Built from the same frames the flows just wrote, so it never drifts from the
/// UI; the file is copied into `docs/` by hand when it changes.
pub(crate) fn assemble_tour() {
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, imageops};

    let path = out_dir().join("tour.gif");
    let file = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    let mut encoder = GifEncoder::new_with_speed(file, 5);
    encoder.set_repeat(Repeat::Infinite).unwrap();
    for (name, hold_ms) in TOUR {
        let source = out_dir().join(format!("{name}.png"));
        let image = image::open(&source)
            .unwrap_or_else(|error| panic!("tour frame {}: {error}", source.display()));
        let height = image.height() * TOUR_WIDTH / image.width();
        let frame = imageops::resize(&image, TOUR_WIDTH, height, imageops::FilterType::Triangle);
        encoder
            .encode_frame(Frame::from_parts(
                frame,
                0,
                0,
                Delay::from_numer_denom_ms(*hold_ms, 1),
            ))
            .unwrap();
    }
    drop(encoder);
    eprintln!("wrote {}", path.display());
}
