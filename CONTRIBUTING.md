# Contributing to Krayumi

- **One app:** the native beta (`apps/native`). The Tauri Studio (`apps/studio`) is
  deprecated: no features there.
- **Every new feature or tool ships with its help, in the same PR** (user's rule,
  2026-12-04):
  1. its Help entry in `apps/native/help/<area>.toml`: summary, where (keys of what the
     app offers), how (steps), tips, related; not `stub`;
  2. its **live preview**: a demo script the Help card loops (H3's demo player);
  3. its **practice**: a hands-on task with a check (H8's practice lessons).
  The coverage tests in `apps/native/src/shell/help.rs` fail when something the app
  offers has no entry. Plan: `docs/planning/HELP_AND_TOURS.md`.
- Commit messages and PRs: no tool or assistant attribution (the commit-msg hook and the
  generic-patching check refuse it).
