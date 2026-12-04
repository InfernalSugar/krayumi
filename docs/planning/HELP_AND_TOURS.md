# Help, guide mode and tours (native beta)

Goal: anyone can find out, inside the app, **what Krayumi has, where each thing is, how
to reach it and how to use it**, with a small live preview of each one repeating. It
covers every tool and feature, from drawing to animation to 3D, and stays complete as
the app grows.

**The rule (user, 2026-12-04):** every new feature or tool ships, in the same PR, with
its Help entry (not a stub), its live preview and its practice lesson. The coverage
tests enforce the entry now, and the preview and practice once H3 and H8 land
(`CONTRIBUTING.md`).

Three parts, sharing one catalogue:

| Part | What it is | Where |
|---|---|---|
| **Help** | A window: every feature by area, searchable. Each card says where it is, how to get to it, how to use it, with a live preview playing | Help › Help… (F1) |
| **Guide mode** | "What's this?": while it's on, pointing at any button, menu item, panel or tool shows its help card instead of doing it. Later: **practice lessons** (tasks the app checks) | Help › Guide mode, `?` key, Shift+F1; Help › Practice… |
| **Tours** | Step-by-step walkthroughs that point at the real interface (a spotlight and a note) and wait until you've done each step | Help › Take a tour…, the start page, the Help window |

**The Help menu** (user, 2026-12-04): its own menu in the header beside File and View:
Help… (F1) · Guide mode (Shift+F1) · Take a tour… · Practice… (H8) · What's new ·
Keyboard shortcuts… · About Krayumi (moved from File, which is at its height limit).

## 1. The catalogue (one source for all three)

- `content/help/<area>.toml`, embedded in the app at build time (offline, no website
  needed). One entry per feature:
  ```toml
  [[feature]]
  id = "tool.brush"
  title = "Brush"
  area = "drawing"            # see the areas below
  summary = "Paints with the brush picked in the Brushes panel."
  where = ["tools:brush", "key:tool.brush"]   # resolved live: the tool rail spot, its current shortcut
  how = [
    "Pick Brush on the tool rail (or press B).",
    "Choose a brush in the Brushes panel; [ and ] change its size.",
    "Paint on the canvas; pen pressure changes size and opacity.",
  ]
  tips = ["Hold Shift and click to draw a straight line from the last stroke."]
  demo = "brush-basic"        # a demo script (part 3)
  show = "tools/brush"        # the interface element "Show me" points at
  related = ["tool.eraser", "panel.brushes", "brush.editor"]
  keywords = ["paint", "pencil", "ink"]
  ```
- **Where** is never typed out by hand where the app already knows it. `key:` reads the
  shortcuts table (so a remapped key shows the user's own), `menu:` reads the menu
  definitions (`FILE_ITEMS`, canvas menu, layer menu…), `tools:` the tool rail. If a
  menu item is renamed or moved, the help follows it.
- **Areas** (the window's sidebar): Getting started · Drawing tools · Brushes · Colour ·
  Layers · Selections · Transform & liquify · Text & shapes · Guides & assistants ·
  Animation & timeline · Camera, scenes & cuts · Sound & lip-sync · 3D painting ·
  Artboards · Review & notes · Draw together · Files, import & export · View &
  workspaces · Settings & shortcuts.
- **Coverage test (the "every single feature" promise):** a test lists everything the
  app offers from its own tables (`ALL_TOOLS`, `FILE_ITEMS`, `VIEW_ITEMS`, the canvas,
  layer, group, selection, timeline and brush menus, the shortcuts registry, every
  dialog and card, each Settings section, each panel section, each workspace) and fails
  CI when any of them has no help entry. A new feature can't ship without its help.
  Each entry's `where` and `show` are checked to still exist.

First inventory (from the code today): 18 tools, 26 File items, 17 View items, ~20
canvas-menu items, ~30 layer-menu items, timeline and cel menus, 45 shortcuts, ~20
dialogs and cards (Actions, Artboards, Layer comps, Colorize, Motion keys, Fill, Shape,
Refine edge, Layer style, Project settings, Canvas size, Versions, Export, Film, 3D
model…), 5 workspaces, the Brushes / Colour / Layers / Notes panels, Draw together, the
start page. Expect about **180–220 entries**.

## 2. The Help window

- Help › **Help…** (F1), also a **?** button on the start page and a "Help" item in the
  quick ring's More menu.
- Left: search (titles, keywords, summaries, typo-tolerant) and the areas. Right: the
  card.
- **The card:** title, one-line summary, a **Where** row (chips like `Tool rail › Brush`,
  `B`, `Canvas menu › Artboards…`), **How** (numbered steps), tips, related features,
  and two buttons:
  - **Show me:** closes Help and spotlights the real control (it opens the menu or panel
    first if the control is inside one).
  - **Try it:** shows me, then waits for you to use it.
- **The live preview:** at the top of the card, looping (part 3).
- Opens on what you're doing: the current tool's card, or the card for the window you
  pressed F1 in.

**The Help menu** is new in the header (File · View · Help). *About Krayumi* moves
there from File, which frees a row in File.

## 3. Live, repeating previews: demos played by the real engine

Previews are **not videos or GIFs** (those go out of date with every change). Each is a
short **demo script** that a small hidden copy of the engine runs on its own little
canvas (about 360 × 220), looping with a pause, drawn into the card:

```
demo "brush-basic"
  canvas 360x220 paper
  tool brush; brush "pencilpilot-ink"; colour #16161A; size 6
  stroke curve (30,160) (120,40) (220,180) (330,60) over 900ms pressure 0.2→1→0.4
  wait 600
  colour #E8492F; stroke line (40,190) (320,190) over 500ms
  wait 1200; reset
```

- The steps are the app's own actions and pointer samples (the same ones the screen
  tests use), so a preview shows exactly what the tool does today: real brushes, fills,
  liquify, transforms, onion skin, frames playing, the 3D view turning a cube while it's
  painted.
- A fake pointer and press rings show where the "hand" is, and each step's caption
  ("Drag to paint", "Alt-click to pick a source") appears under the preview.
- **Interface previews** (menus, panels, dialogs): the same offscreen interface pass the
  screen tests use draws a cropped, scaled-down part of the real window with the fake
  pointer opening the menu, so it always matches the interface.
- Demos only run while their card shows, at most one at a time, at a low priority.
  "Reduce motion" (Settings) shows one still frame with a ▶ button.
- A test plays every demo headlessly and checks it ends without errors and actually
  changes its canvas; screenshots are kept for review (`PP_SAVE`).

## 4. Guide mode ("What's this?")

- Toggled from the Help window, the `?` key or Shift+F1. A small pill says "Guide mode:
  point at anything · Esc to leave".
- While it's on, hovering any control outlines it, and pressing it opens its help card
  (preview included) instead of acting. Covers menu items too (opening a menu still
  works; picking an item shows its card).
- Needs every interactive element to carry a help id. The UI already names elements
  (`"canvas/shape-layer"`, `"paint3d/turn"`…), so the catalogue maps element-name
  patterns to entries, and the coverage test also walks a full interface pass in every
  workspace and fails on any interactive element that maps to no entry.

## 5. Tours

- A tour is a list of steps: **target** (an element name, or a canvas area), **note**
  (one or two sentences), **wait for** (an event: a tool picked, a stroke made, a frame
  added, a menu opened, a dialog closed, or just Next), and optional **setup** (for
  example, open the Animate workspace first).
- The overlay dims everything but the target (cut-out spotlight), puts the note beside it
  with Back / Next / Skip tour, and moves along when the event happens. Tours run on a
  scratch project so nothing of yours changes, and you can pick "Keep what I made" at the
  end.
- **Tours to write:**
  1. **First steps** (about 3 min; offered on first launch): canvas, tool rail, brushes,
     colour, layers, undo, save.
  2. **Drawing:** brushes and the brush editor, eraser, fill and lasso fill, selections,
     transform, guides and symmetry, reference pictures.
  3. **Colour:** colour panel, palettes, blend modes, adjustments, colorize mask.
  4. **Animation:** frames, timeline, onion skin, exposures and holds, cels, play, in and
     out, motion keys, sound and lip-sync, export a film.
  5. **Scenes & camera:** scenes and cuts, camera, safe areas.
  6. **Review & Draw together:** notes, review mode, inviting someone.
  7. **3D painting:** open a model, turn, paint through the view, export.
  8. **Shapes, text & artboards.**
  9. **What's new:** after an update, a short tour of the new things (written with each
     release).
- Progress is kept in Settings; Help › Take a tour… lists the tours with ticks.

## 5b. Practice lessons (guide mode, part two; H8)

- Hands-on lessons built on the tour engine: each step is a **task** with a check the
  app can make ("draw on a new layer", "make 3 frames and play them", "paint the cube's
  front face red"), a hint after a while, and a **Show me** that plays the step's demo.
- Lesson sets per area (Drawing basics, Layers, Selections, Animating a bounce,
  Lip-sync, 3D painting…), progress ticked in Help › Practice….
- Checks read the project state (layers, frames, pixels in an area), never grade the
  drawing itself (ADR-0002: no AI grading).

## 6. Interface pieces it needs (small, shared)

- `krayumi_ui`: each pass records the rectangles of named elements (`ui.rect_of(name)`),
  so Show me, the spotlight and guide mode can find any control. It can also open a
  named menu or panel programmatically.
- An app-wide **events** stream (tool picked, action done, stroke ended, menu opened,
  dialog closed, frame changed) for tours and Try it. Most already go through
  `Action`.
- The **sandbox engine** for demos: `Engine` on a small canvas without files, sound or
  the GPU. The test helpers already build one.

## 7. Milestones (proposed: M-Help, issues H0–H7)

| # | Issue | Done when |
|---|---|---|
| H0 | Catalogue format, loader, coverage test, first inventory (stub entries for everything) | The coverage test runs and lists every feature without proper help |
| H1 | Help menu (header) + Help window: areas, search, cards, Where chips resolved live, F1 | Every entry can be opened; F1 opens on the current tool |
| H2 | Element rectangles + **Show me** spotlight (opens the menu or panel on the way) | Show me works for tools, menus, panels and dialogs |
| H3 | Demo player + script format + demos for the 18 tools | Each tool's card plays its live preview |
| H4 | Demos for everything else (layers, colour, animation, sound, 3D, artboards, review, files) and interface previews for menus and dialogs | The coverage test also requires a demo |
| H5 | Guide mode | Every interactive element in every workspace opens a card |
| H6 | Tour engine + First steps tour (+ first-launch offer) | First steps runs start to finish in a screen test |
| H7 | The other tours + What's new | All tours pass screen tests; progress kept |
| H8 | Practice lessons (guide mode, part two) | Lesson sets for each area, their checks tested |

Writing the ~200 entries is the biggest part. The test makes stub entries for anything
missing, and I write the real text area by area (H1 and H4). You review each area's
cards in the app.
