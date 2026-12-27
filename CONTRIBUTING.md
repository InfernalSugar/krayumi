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
  offers has no entry; `shell::tour`'s tests fail when an entry has no practice task, or
  when a task's check names a menu item, shortcut or window the app doesn't have. Most
  checks are `Wait::Did(&["layer:New group", "key:copy-to-layer", "open:dialog/style"…])`:
  what was done since the task started, by the keys the cards' `where` uses (menus are
  noted as their items are picked, shortcuts as they're pressed, windows as they open).
  Plan: `docs/planning/HELP_AND_TOURS.md`.
- **Every widget says what it is** (S14-T16): the toolkit gives buttons, switches,
  sliders, tabs and fields a role and a name from their own text; anything clicked that
  shows no words (an icon, a swatch, a drag area) needs a name: `Frame::describe` where
  it's drawn, or a line in `apps/native/src/shell/a11y_names.rs`. `shell::a11y_tests`
  (no GPU, so it runs on CI) fails on any widget left unnamed. Check with the keyboard:
  Tab reaches it and Enter or Space presses it.
- **Every screen follows the design guidelines** (`docs/design/GUIDELINES.md`, #1126):
  popovers from their button, one highlight per group, one menu level, the type, spacing
  and colour steps, the motion, and pen-and-touch first. Build from the shared components
  in `crates/ui`.
- Commit messages and PRs: no tool or assistant attribution (the commit-msg hook and the
  generic-patching check refuse it).
