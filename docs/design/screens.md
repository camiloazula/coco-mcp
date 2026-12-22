# Screens

What Coco looks like, and how the reference renders hold it.

## Design values and renders

- Design values live in code: `apps/desktop/src/theme.rs` (tokens, fonts)
  and the view constants (sidebar 200, list 280, rows 28, hairline 1, title
  bar 36, status bar 24, drawer 260/28, radius 3, type 15/13/12/11).
  `docs/screenshots/` holds the design screens the README and these
  pages refer to, plus the reference renders of the main states; `just screenshots`
  renders every flow into `target/screenshots/` and assembles `tour.gif`,
  the README's animated tour, from the renders `TOUR` in
  `tests/screenshots/main.rs` names. The renders hold the clock still
  (`coco_mcp::clock::hold_still`): every time, date, duration and build
  commit on screen is read through `apps/desktop/src/clock.rs`, so a render
  is the same on every run and every machine; a new one goes through it
  too. A flow that shows a URL or an order starts its server on a fixed
  port and its requests one at a time, and one that shows a command
  reaches the mock server through the fixed link `mock_binary` makes. The
  flows end by comparing each screen in `docs/screenshots/` with its
  render and fail on any that changed beyond the smoothing of glyph edges
  another Mac's GPU draws; once the change is meant, `just accept-renders`
  copies the renders and the tour into `docs/`. The
  README logo is `docs/logo-{dark,light}.svg`,
  the mark of `icons/coco-mark.svg` with the eyes, coloured for each theme.
  Do not invent visual values.

## The clock

Every time, date, duration and build commit on screen is read through
`apps/desktop/src/clock.rs`: see the note on renders above.

## The menu bar

- The native menu bar is built in `apps/desktop/src/menus.rs`; menu items
  dispatch the same actions as the key bindings, and `About` / `Quit` have
  global handlers so they work from any window. Settings, the theme and the
  list names have global handlers too, which reach the main window: the
  Settings sheet opens over it whichever window is in front. The binary is
  run as the release archive or Cargo leaves it; no platform packaging is
  assembled.

## Brand assets

- Brand assets live in `apps/desktop/assets/`: `icon.svg`, the mark, and
  the four `icons/coco-*.svg` masks the About window draws. GPUI tints an
  SVG with the element's text colour, so the outline and the eyes are
  separate files and each takes a theme token.

## Fonts

- Every glyph drawn must exist in the bundled fonts (Inter covers the
  keyboard symbols; Geist Mono does not, so key hints use `kbd`, not `mono`).
  Symbols missing from both, such as chevrons and the search glyph, are
  Lucide icons from gpui-kit. A missing glyph would be filled from a
  proprietary system font.
