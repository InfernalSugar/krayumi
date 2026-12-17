# Krayumi content packs, format 1

A pack is a folder named after its id, with a `pack.json` and the files it names. Packs come
from two places:

| Where | What | Tier |
|---|---|---|
| The app's own folder (in this repo: `content/packs/`) | shipped with the open-source app | `free` only (a `subscription` pack there is refused) |
| The person's packs folder | downloaded | `free` or `subscription` |

Subscription packs are made in the private repo, never here. A pack found in both places:
the newer `version` wins.

## pack.json

| Field | | |
|---|---|---|
| `format` | required | `1`. A newer format is left out until the app is updated |
| `id` | required | `a-z 0-9 -`, up to 64; the folder's name |
| `name` | required | up to 40 characters |
| `description` | | up to 300 |
| `kind` | required | `palettes`, `guides`, `projects`, `gamut-masks`, `papers`, `screentones`, `image-hoses`, `poses`, `templates` or `fonts` |
| `tier` | required | `free` or `subscription` |
| `version` | | `1.0.0` style, compared part by part |
| `author`, `licence` | | free packs: `CC0-1.0`; subscription packs: `Krayumi subscription` |
| `preview` | | a picture in the folder |
| `month` | | subscription packs only: `YYYY-MM` makes it a **monthly pack** (S17-T19), the subscriber's to keep: usable without the subscription |
| `items` | required | 1 to 500, by kind (below) |

Files are named relative to the pack's folder, plainly (no `..`, no leading `/`), and must be
there. Names are cut to 40 characters, notes to 300. A pack that breaks a rule is left out
with the reason; the others still load.

## Items

**palettes**: `{ "name", "colours": [{ "name", "hex": "#rrggbb" }] }`, 1 to 64 colours (an
unnamed colour is "Colour n").

**guides**: a composition guide as the app saves one (`CompositionDef` without its `id`):
`{ "name", "color": "#rrggbb", "opacity": 0.05–1, "elements": [...] }`, 1 to 64 elements of
the kinds `grid`, `ratio`, `line`, `diagonals`, `spiral`, `frame`, `ellipse`, with their
fields as in `packages/paint/src/composition-elements.ts`. Positions are fractions of the
frame (0–1).

**projects**: `{ "name", "note", "file": "x.ppstudio", "preview": "x.png" }`: a starter
project (or a mouth chart, a cycle to finish, an exercise), opened as a new, untitled copy.

**gamut-masks**: `{ "name", "mask": { "shapes": [...], "turn" } }`: a gamut mask as the app
saves one (`.krayumi-mask`'s `mask`), 1 to 16 shapes (`{ "kind": "polygon", "pts": [[x, y], …] }`
or `{ "kind": "circle", "c": [x, y], "r" }`, in the wheel's own coordinates). Shown in Colour's
Mask menu.

**papers**: `{ "name", "file": "x.png" }`: a paper texture, up to 2048 × 2048 (its red channel
is the grain). Offered as a grain in the brush maker.

**screentones**: `{ "name", "tone": "dots 60 45 600 #000000 smooth" }`: the pattern (`dots`,
`lines`, `cross`, `noise`), lines per inch, angle, the page's dpi, the ink, `smooth` or `crisp`.
In the Screentone window under From packs.

**image-hoses**: `{ "name", "settings": { … }, "tips": ["a.png", …] }`: 1 to 64 pictures and
the hose's settings as the app saves them (`hose.json`'s `settings`). In Brushes › Image hose.

**poses**: `{ "name", "pose": { … } }`: a mannequin pose as the app saves one (`poses.json`).
Beside the mannequin's ready-made poses, for its figure.

**templates**: `{ "name", "note", "width", "height", "fps", "grey" }`: a new project's size
(16 to 16384 a side), frame rate (1 to 120, 24 if left out), greyscale or not. On the start page
under Starters.

**fonts**: `{ "name", "file": "x.ttf" }` (`.ttf` or `.otf`, up to 16 MB): offered by the Text
tool under `name`.
