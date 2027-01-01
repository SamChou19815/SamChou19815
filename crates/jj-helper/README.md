# jj-helper

A Jujutsu smartlog with VisualJJ-style operation previews and stacked GitHub PR workflows.

- Terminal TUI: run `./jj-helper` from a jj repo (the `sam-run` launcher downloads releases),
  or `cargo run -p jj-helper` from source. Press `?` in the TUI for key bindings.
- Non-interactive CLI: `jj-helper log | submit | ship | sync`.

Uses `GITHUB_TOKEN` / `GH_TOKEN`, falling back to `gh auth token`.

## Diff in Zed (TUI)

Click the `Zed` toolbar button (or press `z`) to open the selected commit's diff in
Zed's multi-file diff view (`zed --diff`). Inside the TUI's diff popup (Space for a
commit diff, or a file in the Details pane), `z` opens that commit or single-file diff
in Zed. Set `JJ_HELPER_ZED` to override the `zed` binary path. Materialized file trees
are stored in temp dirs cleaned up after an hour.
