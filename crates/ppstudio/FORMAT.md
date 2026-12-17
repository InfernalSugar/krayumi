# The Krayumi project file (`.krayumi`), version 1

A Krayumi project is a standard **zip** file, so any zip tool can look inside.
This crate (`krayumi-ppstudio`) reads and writes it.

- **Its name:** `.krayumi`. Projects from before the rename are `.ppstudio`: the same
  format, byte for byte, and they open the same way. (Inside, `manifest.json` still says
  `"format": "ppstudio"`, so every file, old or new, reads alike.)
- **It's open, and your work is yours (S15-T19):** this description and the reader and
  writer in this crate are published under the MIT licence (`LICENSE`), so any program can
  read and write Krayumi projects, with or without Krayumi. The format will stay documented
  here as it changes, and Krayumi keeps reading every version it has ever written.

| Entry | Compression | What |
|---|---|---|
| `manifest.json` | deflate | everything except pixels (below). Always the first entry |
| `strokes.json` | deflate | the stroke log: a JSON array the app writes and reads back as is |
| `thumbnail.png` | stored | optional; at most 512 px on its long side, for the project browser |
| `tiles/<hash>` | deflate | one tile of pixels (below) |
| `audio/<hash>.<ext>` | stored | a sound file a scene plays, as imported (below) |
| `fonts/<hash>.<ext>` | stored | a font file text layers use, as imported (below) |
| `references/<hash>.<ext>` | stored | optional; a reference picture the user imported to draw from, as imported (below) |
| `lines/<drawing>` | deflate | optional; a drawing's editable strokes, the app's own data (below) |
| `timelapse/<n>.jpg` | stored | optional; the timelapse, a JPEG after each change (`000000.jpg` first) |

## manifest.json

```jsonc
{
  "format": "ppstudio",          // always this
  "version": 1,                  // 2 for 16-bit pixels; a reader refuses versions newer than it knows
  "app": "Krayumi 0.1.0",    // what wrote the file
  "created": "2026-11-21T09:30:00Z",
  "modified": "2026-11-21T10:05:12Z",
  "canvas": { "width": 1920, "height": 1080,      // 1–8192 a side
              "space": "display-p3",              // optional: "srgb" (left out) or "display-p3"
              "depth": 16,                        // optional: 8 (left out) or 16 bits a channel
              "dpi": 300 },                       // optional: print resolution, pixels an inch
  "layers": [                    // bottom → top
    {
      "id": 1, "name": "Sketch", "visible": true, "opacity": 0.6,
      "blend": "normal",         // see "Blend modes" below
      "locked": false, "alphaLock": false, "clip": false,
      "imported": false,         // holds an imported picture
      "group": 0,                // its group's id (0 = none); a group's layers are next to each other
      "adjust": null,            // an adjustment layer's settings (the app's JSON string)
      "style": {                 // optional: its layer style (each effect keeps its settings while off)
        "stroke": { "on": true, "size": 4, "colour": "#000000", "position": "outside", "opacity": 1 },
        "shadow": { "on": false, "colour": "#000000", "opacity": 0.5, "angle": 120, "distance": 10, "blur": 8 },
        "glow": { "on": false, "colour": "#ffed87", "size": 12, "opacity": 0.75 } },
      "text": null,              // optional: a text layer's text (the app's JSON string)
      "lines": true,             // optional (false when left out): a line (vector) layer
      "fill": null,              // optional: a fill layer's fill (the app's JSON string)
      "smart": null,             // optional: a smart layer's source {tiles, matrix}
      "copyOf": null             // optional: a live copy's source layer (its id)
    }
  ],
  "groups": [ { "id": 1, "name": "Character", "visible": true, "opacity": 1.0 },
              // optional: "parent" (the group it's in; groups nest) and "blend" (a blend
              // mode of its own, as layers' names below: its layers are put together first,
              // then blended as one; left out: pass-through)
              { "id": 2, "name": "Shading", "visible": true, "opacity": 0.8, "parent": 1, "blend": "multiply" } ],
  "activeLayer": 1,
  "timeline": {
    "fps": 24,
    "frames": [                  // what shows on each frame, every cut in turn
      { "cels": { "1": "D1" },   // layer id → drawing id; a layer missing here is empty
        "hold": 2 }              // frames it is held for
    ],
    "scenes": [                  // optional: the animation as it is edited
      { "name": "Scene 1",
        "cuts": [
          { "name": "Cut 1",
            "camera": { "x": 0, "y": 0, "width": 1920, "height": 1080 },  // optional
            "action": { "0": "turns to the window" },   // optional notes, frame → text
            "dialogue": { "4": "hel-", "6": "lo" },      // optional: what's said, by frame
            "transition": "flash",                       // optional: into the next cut ("flash" or "dissolve"; "transitionStyle", "transitionFrames": below)
            "tracks": {          // layer id → its exposures, in order
              "1": [ { "drawing": "D1", "length": 2 },     // held for 2 frames ("on twos")
                     { "drawing": null, "length": 1 },     // an empty cel
                     { "drawing": "D2", "length": 2 } ] } } ] }
    ],
    "staticLayers": [ 2 ],       // optional: layers that show one drawing all cut long
    "drawingKinds": { "D1": "key", "D3": "breakdown" },  // optional: key / breakdown / inbetween
    "layerStages": { "1": "rough", "2": "clean" },  // optional: each layer's production stage
    "layerTones": { "4": "#a89bd9" },  // optional: shading layers' tones
    "layerDepths": { "2": 4, "5": 0.5 },  // optional: the multiplane, how far each layer is
    "layerRoles": { "2": "background", "7": "effect" },  // optional: roles for finishing
    "palettes": [                // optional: character palettes
      { "name": "Mina", "colours": [ { "name": "Skin", "hex": "#f2c9a8" } ] } ],
    "mouthCharts": [             // optional: lip-sync, which drawing is each mouth shape
      { "layer": 3, "shapes": { "A": "D7", "B": "D8", "X": "D9" } } ],
    "colorize": {                // optional: colorize masks, by their hints layer
      "5": { "lines": 2, "flats": 4, "gap": 6 } }
  },
  "drawings": {
    "D1": {
      "tiles": [ { "x": 3, "y": 7, "hash": "9f2c…" } ],
      "mask":  [ { "x": 0, "y": 0, "hash": "51ab…" } ]   // only when the layer has a mask
    }
  },
  "layerMasks": {                // optional: masks of layers with no drawings of their own
    "14": [ { "x": 0, "y": 0, "hash": "77c0…" } ] },  // (adjustment layers), by layer id
  "extra": { },                  // the app's own settings (brush, colour…), kept as given
  "timelapse": [ 1795279000000, 1795279004200 ], // optional: when each timelapse picture was taken (ms since 1970)
  "fonts": [ { "family": "My Hand", "file": "5e0c….ttf" } ],  // optional: font files text layers use
  "references": [ { "name": "pose.jpg", "file": "9a1f….jpg" } ]  // optional: reference pictures, in order
}
```

## Blend modes

A layer's `blend` is one of these names (Photoshop's modes, with the W3C Compositing and
Blending formulas, worked out in sRGB as the rest of compositing is):

- normal
- darken group: `darken`, `multiply`, `color-burn`, `linear-burn`, `darker-color`
- lighten group: `lighten`, `screen`, `color-dodge`, `add` (Linear Dodge), `lighter-color`
- contrast group: `overlay`, `soft-light`, `hard-light`, `vivid-light`, `linear-light`,
  `pin-light`, `hard-mix`
- compare group: `difference`, `exclusion`, `subtract`, `divide`
- colour group: `hue`, `saturation`, `color`, `luminosity`

The first seven (`normal` to `add`) are the only ones files before 2026-12 hold. A reader
that doesn't know a name shows the layer as `normal`.

## Colour space

`canvas.space` says what the colour numbers mean: `srgb` (the default, and every file
before 2026-12) or `display-p3` (Apple's Display P3: P3 primaries, D65 white, sRGB's tone
curve). Only the meaning differs; tiles hold 8-bit numbers either way. An app shows a P3
project's colours wider on a wide-gamut screen and converts them to sRGB elsewhere, and
its exports carry a Display P3 profile. A reader that doesn't know the field treats the
pixels as sRGB (the picture looks duller, nothing breaks).

## Colour depth

`canvas.depth` is 8 (left out: every file before 2026-12) or 16. A 16-bit project's colour
tiles are 32 768 bytes: RGBA, **16 bits a channel, little-endian**, straight alpha, in the
canvas's colour space, row by row (0–65535; 8-bit values widen as v × 257). Smooth
gradients and soft brushes keep their steps; files are about twice the size. Such a file is
**version 2**, so a reader that only knows 8-bit tiles says to update rather than calling
it damaged. A drawing's tiles are all one depth; a reader may meet 8-bit tiles in a 16-bit
project (copied from an older file) and widens them.

## Print resolution

`canvas.dpi` (optional, 1–9600) is how many of the canvas's pixels make an inch in print.
Left out, none was set: a reader uses its own (Krayumi: 300, or the rulers' setting). It
changes nothing about the pixels; it says what centimetres and inches mean, and goes into
exported files (a PNG's `pHYs`, a PSD's resolution).

## Tiles

- A drawing covers the whole canvas, cut into **64×64 tiles** from the top-left corner.
  `x` and `y` count tiles, not pixels. Tiles on the right and bottom edges are padded to
  64×64.
- **Colour tiles** are 16 384 bytes (32 768 at 16 bits: see Colour depth): RGBA, 8 bits a channel, **straight (not
  premultiplied) alpha**, in the canvas's colour space (below), row by row. Padding is
  transparent.
- **Mask tiles** are 4 096 bytes: one grey byte a pixel (255 shows the layer, 0 hides it).
  Padding is 255.
- A tile that is fully transparent (colour) or fully 255 (mask) is **left out**. A
  drawing with no tiles is empty.
- The file name is the first 32 hex digits of the **BLAKE3** hash of the tile's bytes.
  Identical tiles are stored once and shared, within a drawing and across drawings and
  frames.

## Timeline

- With `scenes`, the timeline is scenes → cuts → each layer's **exposures**: a drawing
  (or `null`, an empty cel) held for `length` frames. A cut is as long as its longest
  track. `frames` is then the scenes flattened (every cut in turn; runs of identical
  frames joined into holds), so a simple reader can play the file without knowing about
  cuts.
- A **static layer** (`staticLayers`: a background or an overlay) shows its first
  drawing in a cut on every frame of the cut, and its track doesn't count towards the
  cut's length. Its other exposures are kept (made a cel layer again, it animates).
- A cut's **camera** is the part of the canvas it shows, in canvas pixels (none: the
  whole canvas). Players and exports show what's inside it. Apps may mark safe areas
  (action 90%, title 80% of the camera, centred); they aren't stored.
- A scene's **audio** lists sound clips: `{ "name", "file", "start", "gain", "muted" }`. `file`
  is an entry `audio/<file>` in the archive (the sound file as imported, named by the
  BLAKE3 hash of its bytes and its extension); `start` is the scene frame it starts on (the
  scene's cuts one after another; negative: it began before the scene); `gain` 1 is as
  recorded. A scene's **markers** are `{ "frame", "label" }` on scene frames.
- A cut's **action** and **dialogue** are exposure-sheet notes: frame (from 0, in the
  cut) → text. They don't change what shows.
- A **mouth chart** (`mouthCharts`) names, for a layer, the drawing drawn for each mouth
  shape used in lip-sync: `A`–`F` (closed for M B P; slightly open, teeth together; open;
  wide open; rounded; puckered) and the optional `G` (F V), `H` (L) and `X` (rest), as
  Rhubarb Lip Sync names them. Its drawings are stored even when no frame shows them.
- A cut's **transition** is how it goes into the next cut in exports: none
  is a hard cut; `flash` darkens the cut's last 3 frames (to 88%, 76%, 65%), shows one
  white frame and lands the next cut over 2 (white at 55%, 20%); `dissolve` blends the
  two over half a second with an S-curve, centred on the cut. The film keeps its length.
  Newer transitions (S23-T13) are written as `"transition": "dissolve"` (what older apps
  show) with their own kind in `transitionStyle`: `fade-black` / `fade-white` (the cut
  fades out to black or white and the next fades in from it), `wipe` (the next cut is
  uncovered from the left edge across) or `iris` (the next cut opens in a circle from the
  middle). A cut's `cameraMove` is the camera move its storyboard panel shows (S23-T10:
  `pan-left`, `pan-right`, `pan-up`, `pan-down`, `zoom-in` or `zoom-out`; a note for the
  board, it doesn't move the camera). `transitionFrames` (2–240) is a transition's length in frames (none: half a
  second; a flash is always 5), centred on the cut.
- A cut's **camera keys** (`cameraKeys`, S9-T05) move its camera: each `frame` (of the
  cut), the camera's `x`, `y`, `width` and `height` there, and the `ease` to the next key
  (`linear`, `in`, `out`, `inout` or `hold`; none: `linear`). Between keys the camera's
  middle moves by the ease and its size changes by ratio; before the first key and after
  the last it holds. With keys, they set the camera and `camera` is what it was before; the
  shake (`cameraShake`) moves it on top. `cameraLens` (true) makes the keys' zooms a lens's,
  every layer growing alike (see `layerDepths`).
- A cut's **finish** (`finish`, S9-T04) is how it's finished when it's played and exported,
  each part 0–1 (off) unless said: `glow` with `glowSize` (canvas px) from the effect layers
  (`glowFrom`: `effects`, or `bright` for the picture's brightest parts); a gradient
  `gradientTop` → `gradientBottom` (`#rrggbb`) at `gradientAmount`, laid `normal`,
  `multiply`, `screen`, `overlay` or `soft-light` (`gradientMode`); `grain` (new each frame)
  of `grainSize` px; `vignette`; `backgroundBlur` (px) on the background layers; and a light
  on the cels, `celLight` (`#rrggbb`) at `celLightAmount`. A reader that doesn't know it shows
  the cut as drawn.
- **Drawing marks** (`drawingKinds`) say what a drawing is in the animation: `key`,
  `breakdown` or `inbetween`. Apps show them on the timeline and the exposure sheet (keys
  circled, breakdowns boxed) and use them for flipping and a keys-only onion skin.
- **Layer stages** (`layerStages`) put layers in production stages: layer id →
  `board` (storyboard), `rough`, `tiedown`, `clean` (clean-up), `tone` (tone lines: coloured
  lines that mark shadow and highlight shapes, left out of the final picture), `flats`
  (colour), `shade` (shading) or `comp` (compositing). Apps use them to show or export one stage at a time;
  a layer with none belongs to every stage. They don't change what a frame is. A reader
  may drop stages for layers that aren't there or that it doesn't know.
- **Layer tones** (`layerTones`) are shading layers' colours: layer id → `#rrggbb`. A
  Shadow or Highlight layer (clipped, on Multiply, Screen or Add) keeps the tone it's shaded
  in, and apps paint with it when the layer is picked. Only a nicety: a reader may drop
  tones for layers that aren't there or that aren't `#rrggbb`, and older files have none.
- **Layer depths** (`layerDepths`) are the multiplane (S9-T05): layer id → how far the
  layer is from the camera, as many times the drawing's own distance (0.25–50). When a cut's
  camera moves (`cameraKeys`), a layer at 4 moves a quarter as much as the camera, at 0.5
  twice as much; and unless the cut's `cameraLens` is true, zooming moves the camera in, so
  near layers grow faster than far ones. A layer with none (or 1) moves as drawn. A reader
  that doesn't know depths shows every layer moving with the camera, and may drop depths for
  layers that aren't there.
- **Layer roles** (`layerRoles`) say what a layer is when a cut is finished (S9-T04): layer
  id → `background`, `cel` or `effect` (none: `cel`). A cut's `finish` softens the background
  layers, lights the cels and glows the effect layers. Only a nicety: a reader may drop
  roles it doesn't know.
- **Colorize masks** (`colorize`) flat a line layer from rough colour hints: hints layer
  id → `lines` (the line layer), `flats` (the layer the flat colours go on) and `gap` (px,
  0–64: line gaps up to this wide hold the colour back). The hints layer is an ordinary
  layer of colour strokes; a stroke in `#ff00ff` is a background hint (stays clear). The
  flats are ordinary pixels too, so a reader that doesn't know colorize masks shows the
  same picture. A reader drops masks whose layers aren't all there.
- **Palettes** (`palettes`) are the project's character palettes: each a `name` and its
  `colours`, each a `name` ("Skin shadow") and a `hex` colour (`#rrggbb`). At most 32
  palettes of 64 colours, names up to 40 characters. They don't change what a frame is. A
  reader may drop colours that aren't `#rrggbb` and anything past the limits.
- The **timelapse** is a small picture of the canvas (at most 540 px on its long side)
  taken after each change, across every session: `timelapse/000000.jpg`, `000001.jpg`…
  in order, with `timelapse` in the manifest saying when each was taken. A reader may
  drop pictures that don't line up with their times. Each stroke in `strokes.json` may
  say the `drawing` its layer showed (an animation frame's), so a frame can be drawn
  again stroke by stroke.
- Without `scenes`, `frames` is the whole timeline (a single picture has one frame).
- The app names drawings `D<number>`; a drawing belongs to one layer. Every drawing a
  frame or exposure names must be in `drawings`.

## Text layers

- A layer with `text` is a **text layer**: its drawings hold the text as pixels (so any
  reader shows it), and `text` is the app's description of it (`{ "text", "font",
  "size", "color", "bold", "italic", "align", "lineHeight", "letterSpacing", "x", "y",
  "width", "rotate" }`, see the app's `text.ts`), to set it again. A reader that doesn't
  know text layers treats it as a plain layer.
- `fonts` are the font files the user imported for text layers: `fonts/<file>` (named
  by the BLAKE3 hash of its bytes and its extension), known to `text` by `family`. Only
  fonts the user imported are kept, never the system's.
- `references` are pictures the user imported to draw from, in the order the app
  shows them: `references/<file>` (named by the BLAKE3 hash of its bytes and its
  extension), with the `name` it was imported under. They are the user's own files,
  never part of the drawing or of any export; at most 200, each at most 64 MiB.

## Fill layers

- A layer with `fill` is a **fill layer**: a colour, gradient or pattern over the whole
  canvas, kept editable. `fill` is the app's JSON string: `{"kind": "colour", "colour":
  "#rrggbb"}`, `{"kind": "gradient", "from": "#rrggbb", "to": "#rrggbb", "angle": 0–360
  (0 = left to right, 90 = bottom to top), "radial": false}` or `{"kind": "pattern",
  "pattern": "dots" | "stripes" | "checks" | "grid", "scale": 2–400 (px), "colour":
  "#rrggbb", "back": "#rrggbb" or null (see-through)}`. Colours are in the project's
  colour space.
- Its drawing holds the fill's pixels as usual (and its mask says where it shows), so a
  reader that doesn't know fill layers shows it as a plain layer. A fill layer is static:
  one drawing all cut long.
- **Speed lines and focus lines** (added within version 1) are two more kinds, the lines
  see-through between them. `{"kind": "speed", "colour", "seed", "count", "width",
  "taper", "length", "angle", "spacing"}`: parallel lines across the canvas along `angle`
  (degrees, 0 = left to right, 90 = bottom to top). `{"kind": "focus", "colour", "seed",
  "count", "width", "taper", "length", "x", "y", "rx", "ry", "turn", "jitter", "filled",
  "edge"}`: lines closing in on (`x`, `y`) (px), stopping at an empty ellipse there of radii
  `rx`, `ry` (px) turned `turn` degrees anticlockwise. `seed` is 0–2³²−1 and `count` 1–1000;
  `width` (a line's widest, 0.5–200 px), `taper`, `length` (how much the lengths vary),
  `spacing` and `jitter` (how unevenly they're spaced or go round) are 0–1; `filled`
  (true: filled wedges, false: their outlines `edge` px wide, 0.5–20). Numbers are kept to
  a hundredth. Every field is optional (a missing one takes the app's default; one out of
  range is brought into it).
- The lines come from these numbers and `seed` alone (the app's own fixed random sequence),
  so the same description draws the same lines; the drawing holds them too, as for every
  fill. A reader that knows fill layers but not these kinds shows the drawing's pixels and
  should leave `fill` as it is. (The app now refuses to change a fill of a kind it doesn't
  know. Versions from before these kinds open the file and show the lines, but their
  Change the fill… window reads them as a white colour fill: Cancel there keeps the lines,
  Done replaces them.)

## Shape layers

- A layer with `shape` is a **shape layer**: a rectangle, ellipse, line, regular polygon
  or pen path kept editable. `shape` is the app's JSON string: `{"kind": "rectangle" |
  "ellipse" | "line" | "polygon" | "path", "x0", "y0", "x1", "y1" (its box; a line's
  ends), "fill": "#rrggbb" or null, "stroke": "#rrggbb" or null, "width" (the outline's,
  px), "radius" (a rectangle's corners)}`. A polygon adds `"sides"` (3–64; its corners
  on the ellipse in its box, the first at the top). A path adds `"points"` (each `[x, y,
  in-x, in-y, out-x, out-y]`: the point and its two Bézier handles) and `"closed"`; an
  open path (and a line) is never filled.
- Its drawing holds the shape's pixels as usual, so a reader that doesn't know shape
  layers shows it as a plain layer. A shape layer is static: one drawing all cut long.

## Artboards

- `extra.artboards` (optional): several pictures in one project, each a named part of the
  canvas: `[{ "name", "x", "y", "w", "h" }]` (px; at most 32). They're the app's own
  notes over the one canvas: the drawing is the same for every reader, and a reader
  that doesn't know them ignores them.

## Normal maps

- `extra.normalMaps` (optional, added within version 1): `{ "layers", "mode", "strength",
  "lean", "depth", "light" }`. `layers`: the file's layer ids of **normal-map layers**,
  whose colours are tangent-space normals in the OpenGL style (red right, green up, blue
  out; flat is 128 128 255), as Godot and Unity read them. They're ordinary RGBA tiles: a
  reader that doesn't know them shows them as plain layers. The rest are the app's brush
  and preview settings.

## Greyscale projects

- `extra.greyscale` (optional, added within version 1): `{ "on", "steps" }`. `on`: a
  greyscale project, where the app paints only in greys (every colour coming in is made its
  grey by luminance, so its CIE L* is kept); `steps`: its value swatches, 5 or 9. The
  pixels are ordinary RGBA tiles, so a reader that doesn't know it opens the picture as it
  is. Draw together shares it as the timeline's `greyscale` (true or false).

## 3D models

- `models` (optional): 3D models painted on, `[{ "name", "file" }]`, at most 8; each is
  `models/<file>` (named by the BLAKE3 hash of its bytes and its extension; at most
  256 MiB). The app keeps them as OBJ (one corner each, with texture coordinates and
  normals) whatever they were imported as. A model's texture coordinates map onto the
  whole canvas: painting the model is painting the canvas, so a reader that doesn't know
  models still has the whole drawing.
- `extra.paint3d` (optional): how the app's 3D view shows the model: `{ "open", "yaw",
  "pitch", "dist", "light" }`.

## Line layers

- A layer with `"lines": true` is a **line (vector) layer**: the app keeps every stroke
  drawn on it, so lines can be moved, changed or deleted later. Its drawings hold the
  strokes' pixels as usual, so a reader that doesn't know line layers (or ignores
  `lines/`) shows it as a plain layer.
- `lines/<drawing>` holds a drawing's strokes (`<drawing>` is its name in `drawings`,
  `D<number>`): the app's own versioned binary, kept as given. A drawing of a line layer
  without an entry has no strokes kept. Each entry is at most 256 MiB; an entry for a
  drawing that isn't in `drawings` is damage.
- **Plain layers keep editable strokes too** (up to a limit the app sets). Their drawings'
  `lines/<drawing>` entries hold the strokes the same way, followed by the pixels under
  them: `"PPB1"`, a u32 length, then the tiles under the strokes (u32 count, i32 x, i32 y
  each; u32 count of tiles with paint, each i32 x, i32 y and 64×64 straight-alpha sRGB
  RGBA8; u32 0). Readers of strokes alone stop before it. A plain layer's drawing without
  that part has no editable strokes.
- Added within version 1: older apps open these files and see plain layers.

## Branches

A project can keep other versions of itself, split off from one point (the app's
File › Versions… › Branches). The top-level `manifest.json`, `strokes.json` and `lines/` are
the branch that was open. Each other branch has:

| Entry | What |
|---|---|
| `branches/<id>/manifest.json` | its manifest (as the top-level one) |
| `branches/<id>/strokes.json` | its stroke log |
| `branches/<id>/lines/<drawing>` | its drawings' editable strokes |

`<id>` is 1–16 characters `a-z0-9`. A branch's tiles, sounds, fonts, reference pictures and
models are the file's own (`tiles/<hash>`…), so a tile two branches share is stored once.
`branches/index.json` is the app's own list (names, which is open, each branch's layers when
it split, for merging), kept as given. Readers that don't know branches open the top-level
project and ignore `branches/`; a file they write has no branches.

## The app's own keys in `extra`

`extra` is the app's: readers keep it as they found it (see "Rules for readers"). The
native app's keys, for anyone writing tools that read Krayumi projects. Layers in them are
named by the file's layer ids. Every key is optional; an app that doesn't know one leaves it.

| Key | What |
|---|---|
| `scene`, `cut`, `frame` | where the project was left open |
| `brushId`, `size`, `color` | the brush, its size and the colour in use |
| `loop` | the timeline's in and out points |
| `guides`, `assistLayers` | the guides, and the layers that draw with their assist |
| `notes` | review notes on frames |
| `colourStatus` | each cut's colour status |
| `timingCharts` | hand-drawn timing charts on the timeline |
| `layerParents`, `layerPivots` | parent layers (pegs) and their pivots |
| `animClips` | animated clips and where they're placed |
| `titles` | titles that animate |
| `videoReference` | the reference video: a link to its file |
| `mannequins` | pose guide layers |
| `inkOver` | roughs being inked over |
| `thickPaint` | thick-paint layers |
| `mangaPage` | a manga page's panels |
| `gamutMask` | the gamut mask on the colour wheel |
| `mixer` | the colour mixer pad |
| `scene3d` | the 3D view |
| `pixelArt` | pixel-art mode and its settings |
| `sprite` | game sprite data: `tags` (`name`, `from`, `to`, `dir` 0 forward, 1 reverse, 2 ping-pong), `slices` (`name`, `rect` x, y, w, h, `nine` the 9-slice middle or null) and `tilemaps` (`layer`, `tileWidth`, `tileHeight`, `columns`, `rows`, `cells` in Tiled's numbering, `tiles` as base64 RGBA) |
| `refCredits` | the reference pictures' credits, by their file in `references/`: `title`, `author`, `authorUrl`, `license`, `licenseUrl`, `pageUrl`, `provider` |
| `normalMaps`, `greyscale`, `artboards`, `paint3d` | described above |

## Rules for readers
- Check `format` and `version` first. A newer version means "update the app".
- Every frame's layers and drawings must exist, and every tile a drawing names must be in
  the zip with the right size. Otherwise the file is damaged.
- Keep `extra` and `strokes.json` as you found them if you don't understand them.

## Saving
Write to `<name>.ppstudio.saving`, flush it to disk, then rename it over the old file. A
crash mid-save leaves the previous version intact.
