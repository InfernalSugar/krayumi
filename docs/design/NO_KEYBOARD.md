# Krayumi with no keyboard

Issue #1163: most people draw on a pen display, a tablet on the couch or a touch screen,
with no keyboard in reach. Every action that has a key must also have a way by pen or
touch that is at least as quick. This is the audit: every action in
`apps/native/src/shell/shortcuts.rs` (`ACTIONS`, the list Settings › Keyboard shortcuts
shows), and the keys the app listens for on its own, with the way to do it without them.

Settings › General › **No keyboard** turns on what only someone without keys needs: the
on-screen Shift (under Undo and Redo on the left edge) and tips that name buttons, not
keys (`krayumi_ui::ui::without_keys`). The test
`corners_tests::the_main_tasks_need_no_keyboard` does the main tasks (new project, brush,
layers, select, transform, undo, export, settings) with clicks alone.

## Tools

| Action | Key | Without a keyboard |
|---|---|---|
| Brush | B | Brush button, top right |
| Eraser | E | Eraser button, top right; the pen's eraser end |
| Eyedropper | I | Eyedropper on the left edge; a pen button (hold, #1162) |
| Fill, Lasso fill, Smudge, Clone, Pen path, Liquify, Gradient, Text, Select line, Measure, Shape | G, F, S, J, P, K, Shift+G, T, Shift+V, Shift+U, U | Tools (the four squares, top right): every tool |
| Transform | V | Transform button, top left |
| Rectangle, lasso select, magic wand | M, L, W | Select button, top left; the kinds in Tools |

## Brush

| Action | Key | Without a keyboard |
|---|---|---|
| Smaller / bigger brush | [ ] | Size slider on the left edge; the canvas pill; the quick ring's size |
| Opacity | — | Opacity slider on the left edge |

## Edit and selection

| Action | Key | Without a keyboard |
|---|---|---|
| Undo / redo | Ctrl+Z / Ctrl+Shift+Z | Undo and Redo on the left edge; two- and three-finger taps |
| Copy, cut | Ctrl+C, Ctrl+X | The selection's bar (under Select) |
| Paste | Ctrl+V | Canvas menu (right-click or hold) › Paste |
| Select all | Ctrl+A | Canvas menu › Select all |
| Deselect | Ctrl+D, Escape | The selection's bar › Deselect; Select pressed again (#1137) |
| Clear the selection's paint | Delete | The selection's bar › Clear |
| Crop on the canvas | Shift+C | Actions › Canvas › Crop to the selection |
| Quick mask | Q | Canvas menu › Quick mask |
| Confirm / cancel a transform | Enter / Escape | The transform's Done and Cancel bar |
| Straight line, even shape, 15° turn | hold Shift | The on-screen Shift (No keyboard); a QuickShape hold at a stroke's end |
| Swap to the colour before | X | The colour card: tap the colour before |

## View

| Action | Key | Without a keyboard |
|---|---|---|
| Pan | hold Space | Two fingers; a pen button held (pan, #1162) |
| Zoom in / out | = / − | Pinch; the zoom chip bottom right (a tap fits) |
| Fit the canvas, actual size | 0, 1 | The zoom chip; Actions › Canvas › View |
| Rotate left / right, straighten | 4, 6, 5 | Two-finger turn; canvas menu › Rotate |
| Mirror the view | H | Canvas menu › Flip view |
| Full screen | F11 | Actions › Canvas › View › Full screen |
| Turn the view | hold D | Two-finger turn |

## Animation

| Action | Key | Without a keyboard |
|---|---|---|
| Previous / next frame | , . | The timeline's arrows |
| Copy frames | Alt+C | The timeline's frame menu |
| Onion skin | O | Actions › Canvas › Onion skin (a switch) |

## File

| Action | Key | Without a keyboard |
|---|---|---|
| New project, Open, Import, Settings, Quit | Ctrl+N, Ctrl+O, Ctrl+I, Ctrl+,, Ctrl+Q | Actions (the project's name, top left) |
| Save | Ctrl+S | Not needed: always saved (#1144); Actions › Canvas › Save when saving by hand |
| New tab / close tab | Ctrl+T / Ctrl+W | The tabs' + and × |

## Closing things

| Action | Key | Without a keyboard |
|---|---|---|
| Put a menu, card or pop-up away | Escape | A tap outside it (it lets the stroke through), or its button again |
| A window | Escape | Its close button (the shared × , #1158) |

## Typing

- Numbers: dragged across their field, or typed on the number pad under it.
- Words: a text field being typed in asks the system for its on-screen keyboard (Wayland's
  text-input, as Phosh, GNOME and KDE show on touch screens; Windows shows its touch
  keyboard by itself). What it types comes in as keys.

## Still to do

- Quick find works by typing: with no keyboard it's the on-screen one.
