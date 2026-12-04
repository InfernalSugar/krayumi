# Contributing to Krayumi

- **One app:** the native beta (`apps/native`). The Tauri Studio (`apps/studio`) is
  deprecated: no features there.
- **Every new feature or tool ships with its help, in the same PR** (user's rule,
  2026-12-04):
  1. its Help entry in `apps/native/help/<area>.toml`: summary, where (keys of what the
     app offers), how (steps), tips, related; not `stub`;
  2. its **live preview**: a demo script in `apps/native/help/demos.txt` (or, for a
     menu item or window, its `where` / `way` so the "where it is" preview plays it);
  3. its **practice**: a task in a practice set (`apps/native/src/shell/tour.rs`,
     `SETS`) with a check the app makes from the project, and the entry's `practice`
     line.
  The coverage tests in `apps/native/src/shell/help.rs` fail when something the app
  offers has no entry. Plan: `docs/planning/HELP_AND_TOURS.md`.
- Commit messages and PRs: no tool or assistant attribution (the commit-msg hook and the
  generic-patching check refuse it).
