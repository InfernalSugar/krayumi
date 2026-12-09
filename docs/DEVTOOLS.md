# Devtools: the debugging recorder (local builds only)

A tool for finding what makes the app slow or freeze, like the moving-chalk freeze of
2026-12-08 (#719), where a held QuickShape repainted a chalk stroke on every pointer move.

It is **not in release builds**. Everything is behind the `devtools` feature of
`krayumi-native` (which turns on `krayumi-probe/on`). Without it, every call is an empty
inline function: no thread, no file, no lock, no cost. CI and the release workflows never
set the feature.

```sh
cargo build --release -j 4 -p krayumi-native --features devtools
```

## What it records

All of it goes to `<state>/devtools/` (on Linux `~/.local/state/krayumi/devtools/`). It is
never uploaded, and bug and crash reports don't read it. The newest 30 sessions and 1000
strokes are kept.

- `session-<time>.jsonl`, one JSON object per line (`t` = ms since start, `k` = kind):
  - `start`: the slow and freeze lines in use.
  - `action`: every action the app ran (menus, shortcuts, panels), as `what`.
  - `slow` / `freeze`: a frame whose work took more than 25 ms / 250 ms, with its
    `culprit` (the step with the most time of its own, not its caller) and `steps`:
    `[name, times, whole ms, longest ms, own ms]`, most own time first, and the stroke
    being drawn. Waits that aren't work (pacing a frame, playback holding one until it's
    due) are left out. Only the app's own thread's steps count.
  - `stuck`: written by a watchdog thread **while** a frame is still running, at 250 ms and
    then each time it doubles. `inside` is the chain of named steps it is in, each with how
    long it has been there, so a freeze is caught even if the app never comes back.
  - `stroke`: each stroke when the pen lifts: brush, tool, size, points, its file, and its
    timings (`pointMs`: mean/p50/p95/worst engine time per point, the slow frames during
    it, and the steps run while it was drawn).
- `strokes/stroke-<time>-<pid>-<n>.json`: a drawing tool's stroke (brush, tool, size,
  opacity, colour, canvas, on a line layer or not, QuickShape's hold, points
  `[x, y, pressure, tilt x, tilt y, ms from the stroke's start]`) and its timings, for
  replaying. Replays don't write stroke files of their own.

Named steps are timed with `krayumi_probe::span("name")` (until dropped) or
`krayumi_probe::measure("name", || …)`. Steps in place now: the frame (`frame.ui`,
`frame.actions`, `frame.upload`, `frame.draw`, `frame.present`), the engine's tick and each
of its parts (`tick.*`), pen input (`engine.pointer.down/move/up`, `engine.moved`,
`engine.up`), QuickShape (`shape.snap`, `shape.held_catch_up`, `shape.slide_*`), line
layers (`lines.*`) and the painter (`painter.stroke_to`, `painter.end_stroke`, merges,
undo). Add a span wherever more detail is needed.

## The overlay

**F12** shows a card over the canvas: the last 240 frames as bars (green under 16.7 ms,
amber to 25 ms, red past it), the slowest recent frame's top steps, the stroke being drawn
(time per point, worst point), slow frames and freezes so far, the longest freeze and what
it was in, and the folder. *Pause recording* stops writing.

## Replaying a stroke

```sh
krayumi --devtools-replay ~/.local/state/krayumi/devtools/strokes/stroke-….json \
        [--repeat 3] [--hold 600] [--drag 60]
```

Runs the stroke again with no window: the same brush, size, tool and canvas, points fed in
~16 ms frames with a tick after each, as the app does. It prints each run's frame times
(p50, p95, worst) and the slowest frame's steps. `--hold` keeps the pen down at the end
(QuickShape snaps), and `--drag` then moves it that many times, which is the held-shape drag behind
#719. "By thirds" should stay flat; growing means per-move work scales with the stroke.
Change the code, rebuild, and replay the same file to compare.

`devtools::tests::a_held_chalk_shape_dragged_slides_as_pixels` keeps that guard in CI:
chalk held at the end of a long stroke and dragged must slide as pixels, not repaint.

## Settings

- `KRAYUMI_DEVTOOLS=0`: don't record this run.
- `KRAYUMI_DEVTOOLS_SLOW_MS` (25), `KRAYUMI_DEVTOOLS_FREEZE_MS` (250): the lines.

No Help entry: this is a developer tool, not a feature of the app, and it isn't in the
builds people use.
