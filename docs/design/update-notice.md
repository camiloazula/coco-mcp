# The update notice

How Coco says that a newer release is out.

## What it does

- The update notice (`crates/coco-update`, `update.rs`,
  `views/update_notice.rs`, `apps/cli/src/update.rs`) only tells: nothing
  downloads or replaces the binary. One request a day at most goes to
  GitHub's latest-release API, off the GPUI thread and never awaited by a
  CLI command. Its answer, a skipped version and the off switch live in
  `update.json`. The window and the command line share that file, and each
  write reads it again first. The command to show comes from `COCO_INSTALL`,
  set by the npm shim, or the executable's path. A Homebrew or npm install
  hears of a release only `PACKAGE_LAG` after it, once the formula and the
  packages have followed. The headless renders set a fixed `update::Update`
  global and never check.
