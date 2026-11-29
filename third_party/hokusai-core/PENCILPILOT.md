# hokusai-core 0.3.0, as PencilPilot builds it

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
- `lib.rs`: `HOKUSAI_TRACE_DABS` / `HOKUSAI_TRACE_INPUTS` are read once, not for every dab.

Measured (`cargo run --release -p pencilpilot-brush --example heavy_brushes`, a fast stroke
on a 4K canvas, p99 of a 165 Hz frame's samples): the Oil brush 405 → 85 ms, Surface sketch
25 → 5, Wet line 15 → 3, Dirty knife 17 → 9, Fur 7 → 4; Gouache and Water diffuser about
the same (many small dabs, colour sampling that has to stay in order).

The WebAssembly build (the current app) uses the same copy without `parallel`.
