# jj-helper

A Jujutsu smartlog with VisualJJ-style operation previews and stacked GitHub PR workflows.
The terminal TUI is still the default. On macOS, `--gui` opens a real AppKit desktop app
written entirely in Rust (`objc2-app-kit`), with a native `JJ Helper.app` identity, unified
toolbar, source-list sidebar, vector commit graph, and details inspector.

- Terminal TUI: run `./jj-helper` from a jj repo (the `sam-run` launcher downloads releases),
  or `cargo run -p jj-helper` from source. Press `?` in the TUI for key bindings.
- Native macOS app: run `jj-helper --gui`, or from source
  `cargo run --release -p jj-helper -- --gui` (pass `-R <repo>` to open a specific repo).
- Non-interactive CLI: `jj-helper log | submit | ship | sync`.

## Native macOS GUI (`--gui`)

- **Native window chrome**: AppKit `NSWindow`, unified `NSToolbar` (single-row icon toolbar
  aligned with the traffic lights), native menus with `⌘Z`/`⇧⌘Z` jj undo/redo (text undo still
  works inside text fields), native sidebar, sheets, and alerts. Dock and menu-bar name read
  `JJ Helper`.
- **Graph you can manipulate**: vector lanes and curves (not ASCII rows), click to inspect,
  double-click to move `@`, drag a commit onto another to choose a rebase/squash action, and
  right-click for a full context menu. Presets and bookmark shortcuts live in the sidebar;
  `⌘F` filters the loaded graph, and a custom revset is always one click away.
- **Before/After preview sheet**: rebase, squash, abandon, bookmark moves, description edits,
  PR submissions, and landing a PR open a native sheet with Before and After graphs side by
  side, ghost old positions, exact `jj` commands, and plan notes. For target-picking operations,
  change scope (`-s`/`-r`/`-b`) and placement (onto/after/before) with segmented controls, pick
  a target from the dropdown, or click a commit in the Before graph to update the preview live.
- **PR and diff workflows**: the inspector's Details tab shows reviews, CI signals, GitHub stack
  position, and the deliberate **Land** button (Land stays a button, never a shortcut). Submit
  a single PR or the whole stack from the selected change. Changed files open in the inline
  Changes tab or a spacious non-modal Diff Window with colorized diffs, find bar/search, font
  sizing, and a "Follow selection" mode. Split by selected files non-interactively, or open
  hunk-level `jj split` / `$EDITOR` workflows in Terminal.
- **Non-blocking**: graph loads, file/diff loads, GitHub PR status, fetch, push, submit, and
  ship run off the main thread. Auto-refresh preserves your selection and scroll position and
  won't overwrite an edited description draft. View › Appearance switches System / Light / Dark.

Uses `GITHUB_TOKEN` / `GH_TOKEN`, falling back to `gh auth token`. On Linux, `--gui` exits with a
clear message that the GUI is macOS-only; no extra GUI crates are compiled on Linux.

This GUI uses AppKit bindings under a narrowly scoped `unsafe` module (`unsafe_code` remains
`deny` elsewhere in the crate) so all views, menus, drawing, and delegate callbacks are Rust
code — no Swift helper, no web view, and no cross-platform widget imitation.
