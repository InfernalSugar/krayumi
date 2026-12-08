# ADR-0017 — A memory budget for layers instead of 32, and 16K canvases

**Status:** Accepted (2026-12-08). Amends ADR-0014 (its "more than 32 layers" note).

## Context
The native app capped a drawing at 32 layers (`brush::MAX_LAYERS`), and opening a PSD,
.kra or .procreate dropped every layer past 32 with only a note; Procreate animations bring
their frames in as layers, so they hit it quickly. Canvases stopped at 8192 px a side.
The GPU compositor (`crates/gpu/src/layers.rs`, `layers.wgsl`) has fixed per-tile tables
for 32 layers; past that the app already composites on the CPU (ADR-0014). S18-T36 (#609)
asked for a budget instead of a fixed cap, layers kept off the GPU while idle, and 16K
canvases where the device allows them.

## Decision
- **The painter's cap is a memory budget.** `brush::layer_cap_for(w, h, budget)`: each layer
  counted as a quarter painted (8 bytes a painted pixel; tiles nobody painted cost nothing),
  never fewer than 32 (`MIN_LAYER_CAP`), never more than 1000 (`MAX_LAYERS`). The app's
  budget is half the computer's memory (`sysmem::layer_budget`, set once at start with
  `brush::set_default_memory_budget`). New layers stop at the cap; a 4K canvas on a 16 GiB
  computer allows about 480, an 8K one about 120, a 16K one 32.
- **Files never lose layers.** Opening adds every layer up to the 1000 ceiling whatever the
  budget (`add_layer_silent`); a file at or past the cap opens whole and says so ("merge some
  before adding more"). Only a file with more than 1000 layers is cut, and it says how many.
- **The GPU keeps its 32-layer tables.** A drawing with more composites on the CPU, as it
  already did; the GPU path takes it back as soon as there are 32 or fewer. Painting stays
  smooth on the CPU path because only the tiles a stroke changes are composited.
- **Canvases go up to 16384 px a side where the graphics card takes pictures that big**
  (`Gpu::max_image_side`, `canvas_size::most()`); 8192 until the device is known. The
  project format, PSD/kra/procreate reading and the brush engine's resize allow 16K; New,
  Canvas size, artboards and opening a file check `most()` and say why when it's bigger.

## Not done here (follow-ups)
- **Dynamic GPU tables** (any layer count on the GPU): the per-tile tables would need a
  sparse layout; at 16K × 200 layers the dense one is hundreds of MB of host-visible memory.
- **Idle layers compressed in RAM** and uploaded when needed: the frame store already keeps
  drawings not on show compressed; extending it to shown layers' tiles is its own change.

## Consequences
- Big projects can be opened whole; memory, not a constant, decides how many new layers fit.
- On a card that takes 16K pictures, a 16K canvas opens (checked live 2026-12-08 on the
  owner's AMD card: GPU compositing on, ~3.1 GiB of its memory). On one that doesn't, New
  and Canvas size stop at its limit and a bigger file says why instead of failing.
