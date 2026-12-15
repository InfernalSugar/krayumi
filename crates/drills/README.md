# krayumi-drills

The fundamentals drills for both apps (#626): the list (`drills.json`), each drill's seeded
target as SVG, the line maths and a round's score. This crate is the one source: the native
app links it, and the website calls it through the grader's WebAssembly
(`crates/grader-wasm`: `drillTarget`, `drillRound`). The website's own TypeScript generators,
which came first, were removed once it ran on this crate.

`tests/fixtures/targets.json` holds the targets those generators drew. Both sides are held to it:

- `cargo test -p krayumi-drills` (`tests/parity.rs`), and the line maths in `tests/line_maths.rs`;
- `apps/web/src/lib/drills.parity.test.ts`, through the WebAssembly.

Changing a drill on purpose: change it here, then write the fixtures again from this crate's
output (every drill × seeds 1, 7, 42 at 800 × 600 and seed 3 at 400 × 300) so both tests agree.

Feature `render` (the native app) draws a target's SVG into pixels with resvg; the website's
browser draws it itself.
