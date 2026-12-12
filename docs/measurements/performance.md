# Performance budgets

What the app must keep up with (S11-T02, #212), checked on every release build in CI
(`.github/workflows/native.yml`, step "Performance budgets"), which fails when one is
missed. Run it yourself with `krayumi --perf-check [--json perf.json]`.

| Budget | Limit | How it's measured |
|---|---|---|
| Playback | a 1920 × 1080 scene with 32 painted layers, the top 4 animating, made in at most 41.7 ms a frame (24 frames a second), median of 48 frames in a row; the slowest (the first, which makes the kept layers) at most four frames or a third more than one whole frame on the same machine | `perfcheck.rs`: frames made one after another on the CPU, as fast playback and exports make them, the unchanged bottom layers kept between frames (`brush::FrameKeep`). On screen, up to 128 layers are drawn on the graphics card (32 on canvases past about 5800 × 5800), which is faster |
| Memory | the project and its frames take at most 1.5 GB | the process's resident memory before and after (Linux), the share a 4 GB tablet can give a drawing app |

The report also gives a frame made whole (every layer composited again), for comparison.

The layers: each covers a quarter of the canvas with a soft-edged hole, every fourth is
half see-through, every eighth has a blend mode (Multiply, Screen, Overlay). The CI run's
numbers are kept as the `perf-check` artifact (`perf.json`) of each Native app run.

## Crash reports

Crash reporting is opt-in: a crash writes a report on the computer only
(`crashes/` in the state folder: what went wrong, the last things done, the backtrace;
never a project, a path or a name). The next start says the app closed unexpectedly,
offers the work the recovery copies kept, and sends the report only if the person
chooses to, as a bug report. See `apps/native/src/crash.rs` and docs/app/PRIVACY.md.

## Not measured here

- Tablets themselves (iPad and Android builds don't exist yet, S13-T01): the memory budget
  stands in for them until they do.
- The graphics card's own frame time: it depends on the card; the app's `--stats` checks
  record each frame's time on the machine they run on.
