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
| `kind` | required | `palettes`, `guides` or `projects` |
| `tier` | required | `free` or `subscription` |
| `version` | | `1.0.0` style, compared part by part |
| `author`, `licence` | | free packs: `CC0-1.0`; subscription packs: `Krayumi subscription` |
| `preview` | | a picture in the folder |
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
