# Krayumi design guidelines

Every card, popover, menu and bar follows these rules (#1126). The approved mockups are on the
design canvas (Batch 12 and 13: guidelines, surfaces, controls, components, motion and the
screens built from them). A new or changed screen is checked against this page.

## 1. A popover comes from its button
- Anchored to the button that opened it, with an arrow pointing at it.
- Opens beside the button, never over it, and never over the card it came from.
- The same button closes it. A tap outside closes it **and** draws (or presses) in the same tap.
- Escape closes it.

## 2. One highlight in a group
- The picked item is a solid accent (coral) fill. Nothing else in its row, list or toolbar is lit.
- In a toolbar: the open card's button, else the tool in hand.
- A swatch row rings one swatch, even when several match the colour.

## 3. Menus: one level, in sections
- Related items under a small heading; no menu opens from inside a menu.
- Up to five short choices sit in the row as chips (one lit). A longer list opens its own card
  beside the menu.

## 4. Type
- Bricolage Grotesque 800 for window titles (22–28 px) only; Inter for everything else.
- Sizes: title 28, heading 19, body 14 (rows, buttons), caption 11–12 (upper case, tracked).
- Text contrast at least 4.5 : 1 (WCAG AA), quiet grey included.

## 5. Spacing, shape, size
- 8-point grid: gaps of 8, 16, 24, 32.
- Corners: windows 28, popovers 20, controls 12, chips 8.
- Windows and cards: 24 px inside on every side, the title at the top left and the round ×
  (`kit::close_button`) level with it at the top right; the main action in the footer, always
  in view. Popovers have no ×: their own button, a tap outside or Escape closes them.
- A card is as tall as what it holds. When the window is too short it goes down over the
  timeline, then scrolls inside: nothing is cut off or drawn outside it.
- Anything pressed is at least 44 × 44 px (a pen display's tip is never exact).

## 6. Colour: surfaces in steps
- Background (round the canvas) → level 1 (toolbars, corner clusters, the left edge, pills) →
  level 2 (cards and popovers) → level 3 (a menu or popover opened from a level-2 surface,
  submenus, tooltips' panels). Each step visibly lighter in the dark theme (at least 1.15 : 1
  in brightness); the light theme is the mirror (the top level white, greyer below).
- Grouped rows inside a surface are one step lighter than that surface.
- Every level has a hairline border and a real dark shadow (never a glow, #1152).
- **Everything that floats is frosted glass**, painted by `kit::glass` (windows and cards 28 px
  corners, popovers and small cards 20) or by the shared popover, menu and window in
  `crates/ui`. Never a solid rectangle of your own. The drawing shows through it, blurred; the
  interface under it never does. Settings' Reduce transparency makes all of it solid at once.
- One accent: coral, for what's picked and the main action. Red only for what destroys.

## 7. Motion
- In: scale 92 → 100 % and fade, from the anchor, 200 ms, eased out. Out: 150 ms, eased in.
- Sheets 260/200 ms; bars 180 ms; toasts 250 ms; tooltips fade 120 ms after 0.7 s.
- Press: buttons, rows and segments shrink to 97 % (120 ms).
- Segment pills and switch knobs slide with a spring (250 ms, a little overshoot).
- Lists animate adds, removals and moves (200 ms).
- Reduce motion: every one of these becomes a 120 ms fade; springs and slides off.

## 8. Behaviour
- Drawing comes first: starting a stroke puts away what's open and the stroke draws.
- Everything works by pen and touch alone (#1163): on-screen undo/redo, Done/Cancel bars,
  a modifier button, number pads for values. Keys are extras, never the only way.
- Simple mode shows only what you draw with; Studio shows everything.

## 9. Words
- Names artists know (#1146): use the industry-standard name wherever one exists
  (Procreate, Photoshop, Clip Studio, Krita): Smoothing, Blend mode, Adjustments, Colorize,
  Brush mode, Vector layer, Vector select, Pen tool, Drawing review, Live collaboration.
  Plain words only where no standard exists. A retired name goes into
  `help::RETIRED_NAMES`: searches still find it, and a test keeps it off every label.
- Instructions start with the action: "Tap the Eraser to rub out lines". The key comes last,
  in brackets, or not at all on a tablet.
- Places are named as they are in the canvas-first look: top right, the left edge, the
  Layers card. Never "the tool rail" or "the side panel".

## Controls (#1160)
- Segmented control: 2–5 choices; a track one step lighter than its surface; the picked
  segment a raised, lighter pill that slides there.
- More than five choices: a pop-up button (or a stepper / slider with marks).
- Switch: 51 × 31, white knob both ways, accent track when on, a visible grey when off.
- Slider: the value at the row's right, aligned with the other rows'; the thumb grows while
  pressed.

## Components (#1139)
Popover, menu, tooltip, toolbar button group, segmented control, swatch row, list row, card,
sheet, toast, slider, switch, stepper and close button live in `crates/ui` and every screen
uses them, so these rules come for free.
