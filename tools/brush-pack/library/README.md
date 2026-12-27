# Krayumi brush library

Krayumi's own brushes. Each pack is one TypeScript file that describes its brushes and
draws any pictures they need from maths. `build.mjs` turns the packs into the app's brush
files, and `qa.mjs` draws every brush with the real paint engine and checks it against the
budgets.

- **Free:** the seven Studio sets, `packs/studio.ts` (58 brushes), open source with the app.
- **Private:** the brush packs (1,449 brushes in 68 packs of 20 to 25), part of the subscription. They
  live in their own private repo, cloned here as `private/` (git-ignored). The brushes are
  written a family a file, `private/packs/<id>.ts`; `private/sets.ts` regroups them by theme
  into the packs people get, in order, each brush in exactly one (the tools check it and the
  20 to 25, and give each brush and picture its pack's name). They build into
  `assets/brushes/packs/` (git-ignored, with its own `manifest.json` and `gen/`
  pictures), which the website and both apps add on when it is there. Without `private/`
  the tools build the free sets only. A free brush may not use a private pack's picture.
- **Publishing:** subscribers get the private packs from krayumi.com, never in an app build.
  After `build.mjs`, `publish.mjs` sends each pack to the website (see its first lines); a
  changed or new pack reaches subscribers without an app update. Move or delete
  `assets/brushes/packs/` before building the app to try it as subscribers get it.

## Rules

- **Nothing copied.** Never use brush files, shapes, grains or names from Procreate,
  Brusher, Photoshop or any paid brush shop, and never copy pictures from the web. Every
  picture is either drawn from maths here (`raster.ts`, `noise.ts`) or one of the picture
  textures already in the app (the `pic-…` ids below, which are CC0 or CC-BY and credited).
  No logos, trademarks, characters, fonts or letters of the alphabet as stamps.
- **Every brush earns its place.** Each one must look and behave clearly differently from
  every other brush in the library. Changing only the size does not make a new brush. QA
  flags brushes whose previews are near twins.
- **Names** are short, plain English, and unique across the whole library and the free
  brushes. Descriptions are one plain sentence saying what it is for.
- **Ids**: pack ids and brush slugs use `a-z 0-9 -`. A brush's id is `<pack>-<slug>`, and
  a picture's id starts with `<pack>-`: in a private file, the family's id there, which
  becomes the pack's in the build (`botanical-tulip` is built as `flowers-tulip`).

## A pack file

```ts
// private/packs/botanical.ts
import { brush, stamp, type PackDef } from '../../recipes.ts';
import { drawShape, ellipse, minus, polyline } from '../../raster.ts';

const P = 'botanical';
export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Botanical',
		description: 'Leaves, ferns, petals and flowers to stamp and scatter.',
		textures: [
			{ id: `${P}-oak-leaf`, name: 'Oak leaf', kind: 'tip', size: 128, draw: () => drawShape(/* … */) }
		],
		brushes: [
			stamp(P, 'oak-leaf', 'Oak leaf stamp', `${P}-oak-leaf`),
			brush({ pack: P, slug: 'leaf-scatter', name: 'Falling leaves', description: '…',
				size: 14, spacing: 0.5, scatter: 2.5, spin: true, sizeRandom: 0.6,
				jitter: { light: 0.2 }, texture: { tip: `${P}-oak-leaf` } })
		]
	}
];
```

There is one pack per file, and the file is named after the pack id. `private/packs/index.ts`
gives the order the packs are listed in. A pack file imports the tools as `../../recipes.ts`.

## What a brush can be (`recipes.ts`)

`brush(spec)` builds a brush on one of four CC0 bases: `round` (the default, a plain dab
that can be hard or soft), `soft` (an airbrush that builds up), `pencil` (grainy, with its
own scatter) and `spray` (dots). The spec takes:

| Field | Meaning |
|---|---|
| `size` | radius in px at 100% |
| `sizePressure` 0–1 | thin at light pressure, full size when pressed |
| `sizeRandom` 0–1 | each dab's size varies at random |
| `opacity`, `opacityPressure` 0–1 | strength; how much light pressure lightens it |
| `hardness` 0–1 | soft or hard edge |
| `spacing` | dabs per radius: 4 is a smooth line, 1 is beaded, 0.3 is scattered far apart |
| `scatter` | how far dabs stray from the line, in radii |
| `ratio`, `angle` | squash the dab (1 round, 3–7 a nib) and turn it, in degrees |
| `follow` | the dab turns with the stroke as a line (0–180°): fine for symmetric pictures (dashes, nibs). With a tip picture, `angle: 0` lays the picture's left–right along the stroke |
| `followFull` | the tip picture turns with the pen's heading all the way round (0–360°), so pictures that point one way (flames, arrows, leaves on a vine, fringe, lashes, chevrons) keep pointing ahead; `angle` is its offset from the heading (0: left–right along the stroke, pointing ahead) |
| `spin` | every dab turned at random (scattered leaves, confetti) |
| `smoothing` 0–3 | steadier lines |
| `smudge` 0–1 | drags the colour under it (blenders) |
| `eraser` | rubs paint out |
| `pixel` | hard pixels with no anti-aliasing |
| `jitter: {hue, sat, light}` | colour wobble per dab |
| `set` | raw MyPaint settings, which override the fields above |
| `texture` | see below |

`texture` (the app's per-brush settings, `BrushTexture`) can hold:
- `grain` (a picture id), `grainScale` (canvas px per picture px, 0.3–4) and `grainStrength` 0–1. The grain is fixed to the canvas, and paint thins out in its low spots.
- `tip`: a picture used as the dab's shape.
- `dual`, `dualSize`, `dualScatter`, `dualCount`: a second tip stamped inside each dab, so paint lands only where the two overlap.
- `strands: {count 2–24, spread, wobble, taper}`: one stroke paints a bundle of thin lines (hair, fur, grass).
- `wash: {edge, bleed, granulation}`, each 0–1: the stroke settles as watercolour when the pen lifts.
- `stamp: true`: each tap puts down the tip picture once, whole. Dragging sizes and turns it.
- `heading`: the tip turns with the pen's heading (set by `followFull`).

Tips from the first packs:
- The `pencil` base is strong per dab (`opaque_linearize` 0): set `opaque_linearize` to about 0.45 for lighter grades.
- Tips that cover only part of the dab come out faint with the round recipe's linearize of 0.9: set it to about 0.35.
- Thin tips that follow the stroke need dense spacing (around 7) to avoid a ladder pattern.

`stamp(pack, slug, name, tip, size?)` is a ready-made stamp brush.

## Pictures

- **Your own**: a `TextureDef` in your pack's `textures`. `draw()` returns `size²` bytes,
  where 255 means paint.
  - Tips are 64–128 px. Keep a stamp's picture inside the circle of radius ~0.95 (it is
    drawn whole inside the brush's circle).
  - Grains are 128 or 256 px and must tile seamlessly. Use `noise.ts`
    (`value`/`fbm`/`worley` with `period` = the grain's size) or patterns whose period
    divides the size.
- **`raster.ts`**: `drawShape(inside, size)` draws a shape anti-aliased. Shape tests: `disc`,
  `ring`, `ellipse`, `rect`, `polygon`, `regular(n, r, inner)` (polygons and stars),
  `polar(edge)`, `polyline`, `taper`, `curve`; combine them with `any`, `all`, `minus`,
  `turn`, `place` and `mirror`. `drawField(f, size)` draws a value field. `rng(seed)` is a
  seeded random. Everything must be seeded: a build draws the same pictures every time.
- **Already in the app** (use them freely):
  - Papers and grains: `pic-acg-paper-1…6` (smooth sketch, laid, crumpled, fibre,
    watercolour, pastel), `pic-oga-paper-1…4` (rag, toothy, mottled, coarse),
    `pic-kr-paper-default`, `pic-kr-paper-c-grain`, `pic-kr-paper-torchon`,
    `pic-kr-hard-grain`, `pic-kr-rough-paper`, `pic-kr-canvas`, `pic-kr-rough-canvas`,
    `pic-kr-sand`, `pic-kr-crosshatch`, `pic-kr-tone-a/b/c`.
  - Tips: `pic-kr-tip-chalk`, `-chalk-hard`, `-chalk-sparse`, `-bristles`, `-chisel`,
    `-oil`, `-rake`, `-rake-dense`, `-square`, `-spike`, `-splat`, `-smoke`, `-freckles`,
    `-scribbles`.
  - The Studio set's `tip-stamp-<leaf|star|sparkle|heart|flower|daisy|cloud|grass|drop|splat|pine|moon|bubble|paw|snowflake|butterfly>`
    and `grain-halftone-dots`, `grain-halftone-lines`.

## Budgets (they bind every library brush)

From `tools/baseline/BUDGETS.md`: pen to screen within one display frame + 4 ms, and
letting go done within 100 ms. `qa.mjs` measures them with the WASM engine on a 4K
canvas, with a fast stroke (pen at 240 Hz, 1500 px/s, 165 Hz frames), at the brush's
size and at 3× it:

| Check | Budget |
|---|---|
| painting one display frame, p99 | **≤ 4 ms** |
| letting go (watercolour settling included) | **≤ 100 ms** |
| switching to the brush | **≤ 6 ms** |
| paints on bare paper (blenders and erasers excepted) | yes |
| twin of another brush (preview difference / ink) | **≥ 0.10** |

Blenders and erasers (which leave nothing on bare paper) are previewed over coloured bands
and compared by what they change in them, only with each other.

The machine is shared, and other programs make timings noisy, so aim for **≤ 3 ms** in
your own runs. What costs time:
- Big dabs: each dab costs its area, and a textured dab costs more. Keep defaults ≤ 40 px
  (and only that big for soft shaders).
- Dense spacing on big brushes: use `spacing` ≤ 3.5 for soft brushes over 20 px.
- Smudge brushes: they sample under every dab, so keep them ≤ 12 px with `spacing` ≤ 2.
- Strands: ≤ 12 strands. Dual brushes: `dualCount` ≤ 3.
- Watercolour: `bleed` costs the most on lift. Big wet brushes with full bleed get close
  to 100 ms.

## Commands

All from the repo root. These only write to the folder you name, never to the app:

```sh
node tools/brush-pack/library/build.mjs --only botanical,celestial --sheet DIR   # DIR/<pack>.png and DIR/<pack>-pictures.png: look at them
node tools/brush-pack/library/qa.mjs --only botanical,celestial                  # budgets, ink and twins (--repeat N, --json FILE)
```

Only the lead runs the full build (`build.mjs` with no `--only`), which writes the app's
files and the manifest.

Picture names are shown in the brush editor ("Grain: Linen weave"), so each picture's
`name` must be unique too. The tools stop with an error naming the clash.
