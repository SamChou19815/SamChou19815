# jj-helper

A Jujutsu smartlog with VisualJJ-style operation previews and stacked GitHub PR workflows.

- Terminal TUI: run `./jj-helper` from a jj repo (the `sam-run` launcher downloads releases),
  or `cargo run -p jj-helper` from source. Press `?` in the TUI for key bindings.
- Non-interactive CLI: `jj-helper log | submit | ship | sync`.

Uses `GITHUB_TOKEN` / `GH_TOKEN`, falling back to `gh auth token`.
