# hokusai-core 0.3.0, as Krayumi builds it

The published [`hokusai-core`](https://github.com/reearth/hokusai) 0.3.0 (Re:Earth and
contributors, MIT OR Apache-2.0), used through `[patch.crates-io]` in the workspace's
`Cargo.toml`, with speed-ups that paint **the same pixels** (checked for every bundled
brush by `crates/brush/tests/engine_pixels.rs` against fingerprints made with the published
crate):

- `brushmodes.rs`: the two pigment blends remember the result for a pixel and dab strength
  already seen in the same call (`PaintMemo`): the spectral mix is ~20 `pow`s a pixel.
- `brushmodes.rs`: a dab's tiles get their masks, then their blends, side by side on every
  core (feature `parallel`, natively) when it covers four tiles or more and the surface can
  hand them out together (`TiledSurface::tiles_request_many`, new, default `None`).
- `brushmodes.rs`: the legacy colour sampler sums its tiles side by side (feature
  `parallel`), then adds them in the same order as before.
- `surface.rs`, `brushmodes.rs`: a surface can turn down some of a dab's tiles
  (`TiledSurface::wants_tile`, new, default every tile): they're neither masked nor
  blended, the others exactly as before.
- `lib.rs`: `HOKUSAI_TRACE_DABS` / `HOKUSAI_TRACE_INPUTS` are read once, not for every dab.
- `brushmodes.rs`: a round dab's mask visits only the pixels within a pixel of its circle on
  each row (outside it the mask is 0, as before).
- `brushmodes.rs` (`pigment_samples`): the pigment colour sampler, for samples of radius 24
  and up, finds each row's run of masked pixels exactly, so it knows how many `c_rand` calls
  each tile makes before sweeping it; each tile starts from its own place in the Park–Miller
  sequence (jumped to by square-and-multiply) and the tiles are swept side by side, the
  generator stepped with the Mersenne modulus folded (the same numbers); only sampled
  pixels get a mask; the samples are then mixed in the reference's order, and the
  generator is left where the reference leaves it. (Krayumi, #960) The sweep no longer
  steps pixel by pixel: the generator's numbers for a tile's calls are worked out first in
  sixteen chains side by side (each jumped to its place; with AVX2 eight lanes an
  instruction, `pm_hits`), the calls under the threshold turned back into pixel numbers
  (call j is pixel j + 1 + j / (interval − 1)) and merged with the interval's pixels, and
  only those pixels found in the runs and masked. The same pixels in the same order,
  checked against a plain sweep by `pigment_sampler_takes_what_stepping_pixel_by_pixel_takes`.
  A fast oil stroke samples circles of up to 1000 px: its engine time 6.5 → 3.4 ms.

- `surface.rs`, `stroke.rs`, `state.rs`: a surface may take smudging on itself
  (`TiledSurface::defers_smudge`): the stroke then reads no canvas and keeps no bucket; each
  smudging dab comes with what its smudging does (`SmudgeOp`, through `draw_smudged_dab`) and
  the surface reads the canvas, keeps the bucket and works out the colour (the native app's
  GPU does). Surfaces that don't paint exactly as before.
- `brushmodes.rs`: the pigment sampler lists the pixels it takes (`pigment_positions`: which
  they are depends only on where, how big and `c_rand`'s state) and mixes them after
  (`pigment_mix`), so the listing can be done here and the reading elsewhere; the same pixels
  in the same order (`crates/brush/tests/gpu_smudge.rs` checks every smudging brush).

Measured (`cargo run --release -p krayumi-brush --example heavy_brushes`, a fast stroke
on a 4K canvas, p99 of a 165 Hz frame's samples, 3 runs, load ≤ 6): the Oil brush 405 →
20–27 ms, Surface sketch 25 → 4–5, Wet line 15 → 3–4, Dirty knife 17 → 9–10, Water diffuser
11–14 → 7–8, Fur 7 → 3–5; Gouache about the same (12–15: many small dabs).

The WebAssembly build (the current app) uses the same copy without `parallel`.
