# GPUI and gpui-kit

What to know of the UI engine and its widgets before writing a view.

## Before you write GPUI code

Read the relevant gpui-kit example or test in the pinned crate source
(`~/.cargo/registry/src/*/gpui-kit-0.6.1`, `gpui-component-0.6.1`) before
writing GPUI code; trust the pinned source over memory.

A view that outgrows 300 lines, tests aside, moves a part into a child module
(`views/detail/declared.rs`). The child imports what it uses from `super` by
name, the parent's private items included. What the parent calls from the
child is `pub(super)`.

## Layout and theme

- Layout uses `h_resizable`/`v_resizable`, not `DockArea` (the dock skin
  wraps a lone panel in a tab bar). Toggling a panel's `visible` inside a
  group redistributes sizes; switch layouts instead.
- Theme: `theme::install` builds a `ThemeSet` JSON, loads it with
  `ThemeRegistry::load_themes_from_str`, then `Theme::change`.
  `focus_ring = false` gives the tinted-border focus.
- Edition 2024 `impl IntoElement` return values capture `&mut cx`; view
  functions return `AnyElement`.

## Headless tests

- `.test_support()` wraps into `Observed<_>`: call it last; `Input` registers
  itself. Headless tests run on the main thread (`harness = false`) and pump
  tasks with `cx.run_until_parked()`.

## The bridge

- All `Session` calls go through `bridge::Bridge::run` (tokio) and come back
  over a `futures` oneshot awaited in `cx.spawn`. Never call a Session
  method on the GPUI thread.

## Overlays

- Overlays are hand-written: the request dialog, the confirm dialog, the
  Settings sheet, the palette card and the copy menu. The `ContextMenu` of
  gpui-component keeps its popup entity in a shared cell that its own
  dismiss subscription captures. Every open leaks one entity, and the
  headless tests refuse to exit.
- The command palette dispatches each `CommandItem`'s boxed action from its
  query input, so the root `on_action` handlers receive it. Focus it in
  `window.defer`, because its state is created during the same render.

## Dialogs and focus

- A dialog (the request dialog, the confirmation) takes focus while it is
  open, under the `Dialog` key context. Enter and `⌘⏎` accept, and Esc
  cancels. The window's shortcuts are bound to `NoAction` there, so they
  wait until it closes. Closing it gives focus back to the list.
