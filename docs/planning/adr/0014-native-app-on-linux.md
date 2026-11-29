# ADR-0014: The native app on Linux: standard Wayland and Vulkan bindings, presenting through dmabuf

- **Status:** accepted (2026-11-27), Phase 1 of the native rebuild.
- **Holds it to:** the budgets in [tools/baseline/BUDGETS.md](../../../tools/baseline/BUDGETS.md).

## What the owner asked for

- **A native Rust app:** no webview anywhere. The app's own layers (windowing on each OS,
  rendering, input) are written for it, on standard bindings to the OS and the GPU (see 1).
- **Order:** Linux first (Hyprland, with a Huion pen), then Windows, then macOS.
- **Refresh rate:** the app draws at the monitor's own rate and follows the window between
  monitors. The owner has 165, 100, 75 and 60 Hz screens.

## Decisions

1. **Standard bindings, our own everything above them.**
   - **What we use:** `wayland-client` and `wayland-protocols` (pure Rust, no libwayland) to talk to
     the compositor, and `ash` for Vulkan through the system's loader. The owner chose these on
     2026-11-27, over bindings of our own.
   - **Why:** they are thin layers with the same control, the same pen data and the same frame
     timing, maintained and tested by many apps.
   - **What stays ours:** the window code, the renderer, frame pacing and input handling.
   - **History:** our own Wayland client (`crates/wl`, #354) worked and was replaced by these.
   - **Not a goal:** X11. XWayland covers X11-only desktops.

2. **The GPU module** (`crates/gpu`) picks the best GPU (a discrete one first), makes one device
   with a graphics queue, and creates images the compositor can show as they are.

3. **We present frames ourselves.**
   - **Why not Vulkan's own Wayland path (a swapchain):** it decides its own buffering. Presenting
     ourselves keeps every frame's timing in our hands.
   - **How instead:** the app renders into images it exports as dmabufs (`linux-dmabuf-v1`) and
     attaches them to its surface. It syncs with the compositor through explicit sync
     (`wp_linux_drm_syncobj_v1`), falling back to implicit sync where that isn't offered.
   - **What this gives us:** full control over when each frame goes, which is what the
     pen-to-screen budget needs.

4. **Frame timing comes from the compositor.**
   - **Frame callbacks** say when to draw.
   - **`wp_presentation` feedback** says when each frame reached the screen, and the refresh rate of
     the output it reached. The rate follows the window from monitor to monitor.
   - **The `fifo` and `commit-timing` protocols** pace playback where the compositor offers them.
   - **The pen-to-screen measurement:** the pen event's timestamp to the presentation timestamp,
     both on the compositor's clock.

5. **Pen input through `zwp_tablet_manager_v2`.** It carries pressure, tilt, distance, rotation and
   buttons, per tool, straight from the compositor. This is the input path the webview loses
   pressure on today.

## Checked

Against mutter (headless, 2560×1440 at 165 Hz) on the owner's RX 6800 XT (RADV):
- the compositor offers `zwp_tablet_manager_v2`, `wp_presentation`, `zwp_linux_dmabuf_v1` and
  `wp_linux_drm_syncobj_manager_v1`;
- the GPU rendered a frame into a tiled dmabuf (one of the 8 modifiers the compositor takes for
  XRGB8888) and the app handed it over;
- the compositor reported the frame presented with a refresh of 6,060,606 ns, which is 165.0 Hz.

Hyprland, the owner's desktop, supports the same protocols.

## Phase 1 steps

Each step is its own PR, with tests that need no window on the screen.

1. ~~Our own Wayland client~~ (done, then replaced by the standard bindings).
2. `crates/gpu`: a device on the GPU, and images exported as dmabufs (done). Explicit sync comes
   with step 3.
3. `crates/window`: xdg-shell, scale (fractional too), resizing, frame pacing by the
   compositor's frame callbacks, presentation feedback, following the refresh rate (done).
   - **Checked** on headless mutter with two monitors (165 Hz and 60 Hz): 165.0 fps with no frame
     skipped on the 165 Hz one. Moved to the 60 Hz one, the compositor reported 60.0 Hz and the
     window drew at 60.0 fps. Maximising resized the frames.
   - **Frames are handed over** once the GPU has finished them (a fence wait). Explicit sync,
     which lets the compositor wait on the GPU instead, comes with the canvas, where its gain can
     be measured.
4. Input in `crates/window` (done): pointer (each compositor frame one moment), keyboard
   (libxkbcommon, loaded at run time: the person's layouts, modifiers and text), and the pen
   (tablet v2: pressure, tilt, rotation, distance, the eraser end, side buttons, per tool, with
   the compositor's timestamps).
   - **Tests:** recorded sequences cover a whole stroke, the eraser and buttons, leaving while
     touching, a tap within one moment, and pointer moments and scrolls. A US keymap types "a",
     "!" with Shift, and nothing for Ctrl+A.
   - **The real pen:** `cargo run --release -p pencilpilot-window --example pen` opens a window
     that darkens with pressure and prints what the pen reports.
5. The first canvas (`apps/native`, the `pencilpilot` binary; done, waiting on the owner's check):
   - **How it draws:** the brush engine paints from the pen (or mouse). The changed rectangle goes
     up to a canvas image kept on the GPU (`crates/gpu` `Canvas`), and each frame copies the canvas
     into the image the compositor shows.
   - **How it measures pen to screen:** from each reading's time to the compositor's report that
     the frame with it was shown, both on CLOCK_MONOTONIC. `--replay` feeds a recorded 240 Hz
     stroke, for measuring without a pen.
   - **Drawing late:** the frame is drawn just before the compositor's next refresh is due, the
     margin adjusting itself. Where it needs more than three quarters of a frame, drawing late
     doesn't pay and the app draws as soon as it's asked.
   - **Measured on headless mutter at 165 Hz** (2026-11-27), against today's app on the same
     display (28 ms median, 40 ms p99, 60 fps): 165 fps, 0 frames missed. Pen to screen 9.0 ms
     median, 12.0 ms p99. Painting 0.2 ms and the GPU 0.1 ms a frame.
   - **mutter adds a frame of its own:** a commit is shown one refresh after the frame callback,
     whenever it comes, so drawing late doesn't help there (60 Hz: 27 ms median, 31 ms p99).
     Hyprland's own timing can only be measured on the owner's screen: it can't run headless
     without a synthetic timer.
   - **The owner's check** (2026-11-27, Hyprland 0.57, a Huion pen on the 2560×1440 165 Hz
     monitor, 29 s of drawing):
     - 165 fps, steady. The owner: "works smoothly".
     - Pen to screen about 16 ms median, about 19 ms slowest. This counts from the tablet's own
       timestamp, so the trip from the tablet into Hyprland is in it.
     - Drawing late made no difference: Hyprland shows a commit about two refreshes after it
       arrives.
   - **Open:** the 10 ms budget at 165 Hz isn't met yet. To try, with the full canvas
     (Phase 3):
     - presenting without waiting for the refresh (`wp_tearing_control_v1`, which Hyprland honours
       for fullscreen windows);
     - explicit sync.

     The owner chose to go on to Phase 2 meanwhile.
   - **Measured in the baseline:** pen to screen, frame rate at 60/75/100/165 Hz, memory and power.
   - **Phase 1's gate:** pen to screen within budget on the owner's Huion.

## Phase 2: the interface (2026-11-27)

1. **The renderer** (`crates/gpu` `Renderer2d`): one WGSL shader, compiled to SPIR-V by naga at build
   time. It draws rounded rectangles, borders, soft shadows, glyphs, pictures, gradients and
   clipping. The drawing is copied in between the interface's layers.
2. **Text** (`crates/ui` `text`): cosmic-text, with Inter and Bricolage Grotesque built in.
   - The system's fonts (Arabic, emoji and the rest) load in the background.
   - The design's fonts are ready in under 1 ms.
3. **Widgets** (`crates/ui` `ui`): the design's tokens, buttons, toggles, sliders, tabs, icon
   buttons (the design's line icons via resvg), tooltips, text fields, scroll areas, menus and
   pop-ups.
   - **Overlays** take the pointer from what's under them.
   - **Idle:** a pass that would draw what's already on screen draws nothing.
4. **The shell** (`apps/native`): the header, the tool column, the canvas card, the side panel and
   each workspace's bottom strip (the Option 2 timeline with icon trays, the frame strip, the
   drawings to colour, the review player), as the design's FullApp artboards. Each piece has its
   own file and state.
   - The canvas card paints with the brush engine (pen or mouse). Undo and Redo work.
   - **Measured** on headless mutter at 165 Hz:
     - 24 ms from start to the first frame shown (budget under 200 ms);
     - 25.6 MB PSS (budget under 150 MB empty; today's app 419 MB);
     - 3 frames drawn in 6 s with no input, all at startup (the first frame, a settling pass,
       and the system fonts joining), and none after.
   - **Screenshots:** `pencilpilot --render <workspace> --out x.png` draws any workspace off-screen,
     so checks need no window.

## Phase 2 step 4: the canvas and its tools (2026-11-27)

- **The document** (1920×1080 for now) is drawn by the GPU through a view: zoom at the pointer, pan
  (the Hand, Space, the middle button), turn (Space+Shift, or Shift with the Hand), flip (H), fit (0),
  100 % (1). From 200 % its pixels show as squares.
- **Tools:** Fill (closing gaps), Select and Lasso (Shift adds, Alt takes away), Transform (move,
  scale, turn), Eyedropper, Shape, Text; the selection and canvas menus; cut, copy and paste; guides,
  snapping and symmetry; brush settings. A tap paints a dot.
- **Moving pixels** happens on the GPU: the lifted pixels are a second picture, so a drag step
  costs under a microsecond (it was 65–95 ms, the freeze in today's app). Putting them down takes
  55–68 ms (budget 100 ms).
- **Layers and frames:** layers follow the painter; an exposure sheet drives which drawing each
  layer shows; onion skin; playback at the cut's rate (0 skipped frames); thumbnails in the strips.
- **Drawing late:** each frame is drawn just before its refresh, with a margin measured from how
  long frames take to make (the window crate's `Pacer`).
- **Measured** on headless mutter (release; QA's suites and window scenarios):

  | What | Budget | Measured |
  |---|---|---|
  | Pen to screen, 165 Hz, p99 | 10.06 ms | 9.8–9.9 ms for a continuous stroke; up to 10.8 ms between strokes |
  | Pen to screen, 60 Hz, p99 | 20.67 ms | 20.5–20.6 ms continuous; 25–26 ms in runs with one late frame |
  | Frame rate while drawing, panning, moving pixels | the display's | 165 / 60 fps, 0–1 missed |
  | Frame rate while wheel-zooming | the display's | 162–163 fps at 165 Hz (about 1 % late wakes on a busy machine) |
  | Idle | 0 frames | 0 |
  | Scrubbing with onion skin, a frame change | under 6 ms | p95 1.2 ms |
  | Memory, PSS | under 150 MiB | 53 MiB at rest, 121 MiB after 600 strokes |
  | Startup | under 200 ms | 57 ms |

- **Closed after step 4** (headless mutter, release, two to three runs each):
  - **Wheel zoom:** 0 missed frames at 165 and 60 Hz (6–8 and 2 before). Frames whose only input
    moved the view are drawn at once: drawing late is for the pen's newest sample, and for zooming
    it only risked a missed refresh (at once: 0 missed; late: 6–8).
  - **Transform:** V shows the box in about 3 ms (35 ms before). The box comes from a quick scan
    of what would be lifted (`Painter::lift_bounds`, 1 ms, on every core); the pixels are lifted
    at the first press or flip, which the drag doesn't notice (165 / 60 fps, 0 missed). The lift
    itself is 7–8 ms (25 ms before): tile copies and the lifted pixels' conversion on every core,
    and one copy fewer. What the interface's actions change shows in the same frame (a second
    pass after them).
  - **Pen to screen:** within budget in every run (three, release, headless mutter), p99 from
    the compositor's event time:

    | | Strokes with pauses | One continuous stroke | Budget |
    |---|---|---|---|
    | 165 Hz | 8.5–9.3 ms (p50 from receipt 6.5–7.0) | 8.4–9.0 ms | 10.06 ms |
    | 60 Hz | 19.1–20.1 ms | 19.9–20.2 ms | 20.67 ms |

    What it took: a stroke's samples that come while its frame is being made go in that frame
    (input is read again just before drawing; they waited a whole refresh before); after a pause
    of over two refreshes the next frame is drawn at once (the compositor has gone idle, and a
    late frame then missed, which also widened the margin for every frame after); the pacer's
    slack starts at 1 ms and tightens every 50 frames on time.
  - **Tried and left out:** a real-time priority for the drawing thread (directly or through
    rtkit). Under load it made no consistent difference in three runs against three, so it isn't
    worth its risks.
- **Left for the owner's check on a real display:** pen to screen with the Huion on a real
  monitor (headless mutter's input goes through its remote-desktop interface, about 1.5 ms of
  the event-time figures above).

## Phase 2 step 5: files and export (2026-11-27)

- **Projects:** Open, Save, Save as, New, recent files, opening from the command line, an unsaved
  marker, autosave to a recovery copy (offered back at the next start), Quit and the window's close
  asking to save first. `.ppstudio` both ways with the current app; a save re-encodes only the
  tiles that changed and runs off the window thread. Drawings not showing are kept compressed (the
  file's own tile bytes when unchanged).
- **Export:** MP4, WebM (FFmpeg), GIF and PNG sequences from a dialog, rendered on their own
  threads and pool; the window copies at most a few hundred kilobytes a tick.
- **The system's own windows** (the portal's file dialog, the file manager) open only for a normal
  start of the app: never in tests or checks (they had reached the owner's screen once).
- **Measured** (release, headless mutter, private D-Bus):

  | What | Budget | Measured |
  |---|---|---|
  | Open, launch to shown (warm / cold) | under 400 ms | 4K 179 / 311 ms, 500 drawings 91 / 210 ms |
  | Memory with a project open | under 600 / 700 MiB | 360 / 148 MiB |
  | Export MP4, a frame | 30 ms at 1080p, 100 ms at 4K | 15–18 ms, 47–48 ms |
  | Export peak, whole process | under 1 GB | 1080p MP4 ≈ 0.48 GB, 4K MP4 ≈ 0.85 GB |
  | The window while exporting (165 Hz) | the display's rate | 160–163 fps |

- **Open:** scrubbing at 165 Hz (a frame change costs ~12 ms at 1080p, ~49 ms at 4K: layers are
  composited on the CPU — the next step moves that to the GPU); pen to screen while an export runs
  (p99 ~16 ms at 165 Hz); 4K WebM peaks ~1.5 GB (libvpx); 4K MP4 files are ~40 % larger at the same
  quality (the encoder settings that keep the export under 1 GB).

## Phase 4: animation (2026-11-28)

### GPU layers

- **What changed:** the layers are composited on the GPU (`crates/gpu` `Compositor`,
  `shaders/layers.wgsl`; fed by `engine/frames/gpu.rs`). The painter (the brush engine) still
  paints and keeps the drawings; the GPU keeps each drawing's tiles and makes the picture.
  - **Tiles kept on the GPU:** a drawing goes up once (64 × 64 tiles, premultiplied linear
    fix15, as the painter keeps them); after that only tiles the painter says changed, each
    checked against a hash. Going to another frame only points the shader at other tiles.
    The compositor takes at most 920 MiB of GPU memory, everything included (or a quarter of
    the GPU's memory); past that, the least recently shown drawings make room. Drawings not showing stay compressed on the CPU as before.
  - **Going up ahead:** the drawings of the frames around the current one (then the whole
    cut, while there's room) go up between frames and while nothing else happens, decoded on
    another thread; nothing goes up while input comes in.
  - **The bottom layers kept composited:** layers unchanged for 4 frames, from the bottom (a
    background, still layers under the animation), are kept composited (each pixel's colour
    and clipping alpha, exact), so a frame change composites only the layers above them.
  - **The painter catches up later:** while scrubbing or playing, the painter doesn't swap in
    the frame's drawings (or decode them); it does once the frame rests (80 ms) or before
    anything is done on the frame (a stroke, a tool, an edit). Its own picture (for the
    eyedropper, a fill of what's seen, the file's thumbnail) catches up a little at a time
    once the frame rests.
  - **The same picture as the CPU's:** the shader does the brush engine's arithmetic step by
    step (its colour table, every blend mode, opacity, hidden layers and groups, clipping,
    masks, the onion skin's integer multiply). A test renders both and compares them across
    every blend mode, opacities, clipping (a hidden base too), masks, groups, the view's
    hidden layers, the onion skin, frame changes, painting mid-stroke, undo and new drawings,
    the kept bottom layers: at most 1 level a channel (most cases 0).
  - **Still on the CPU:** adjustment layers, layer styles, painting a mask, more than 32
    layers (the picture goes back to the CPU path as it was), exports and PNGs.
- **Playback timing:** frames are made ahead (as long as the slowest recent one took, and half
  again) and handed over when due: as long before their time as frames take to reach the
  screen, measured (on headless mutter about 0.3 ms: it shows a commit at once, so the old
  lead of a refresh and a half showed frames up to 1.4 refreshes early). The frame advanced
  by the clock is now shown at its time whatever it took to make.
- **Measured** (release, headless mutter 1440 × 900, private D-Bus; `tools/native-qa/gpu_layers.py`,
  3 runs each, the range of the runs; before = `dev` at #364; the machine shared with other
  builds, load average 3–10):

  | What | Budget | Before | After |
  |---|---|---|---|
  | Scrubbing 4K / 20 layers, 165 Hz: a frame change's work, p50 / p95 / p99 | the display's rate | 49–55 / 95–98 / 95–98 ms | 1.9 / 4.1–4.6 / 5.7–6.4 ms |
  | — key to the frame shown, p50 / p95 / p99 | | 83–94 / 580–692 / 727–841 ms (backlog) | 2.5–2.6 / 4.1–4.5 / 4.6–4.9 ms |
  | — steps never shown; frame changes over 1.5 refreshes apart | 0 | 32–34 of 46; 7–8 | 0; 0 (one change every 6.1 ms) |
  | Scrubbing 4K / 20 layers, 60 Hz: key to shown, p50 / p99; never shown | the display's rate | 63–72 / 854–1274 ms; 21–25 | 2.8–3.2 / 5.5–6.7 ms; 0 |
  | Scrubbing 500 drawings (1080p), 165 Hz: work p50 / p95 / p99 | the display's rate | 11.7–12.3 / 13.7–27.4 / 14.6–30.3 ms | 1.3–1.4 / 4.0–4.4 / 4.5–4.8 ms |
  | — key to shown p99; never shown; late changes | | 1731–1808 ms; 54–73; 87–108 | 4.7–4.9 ms; 0; 0 |
  | Scrubbing 500 drawings, 60 Hz: key to shown p99; never shown | | 13–21 ms; 0 | 4.2–4.5 ms; 0 |
  | Scrubbing 0.8 s after launch (drawings still going up), 4K 165 Hz: key to shown p99; never shown | | — | 4.4–5.2 ms; 0 (500 drawings: 4.6–4.7 ms; 0) |
  | Playback 4K / 20 layers, 24 fps: skipped frames | 0 | 0 | 0 (165 and 60 Hz) |
  | — each frame against its time (fit), worst | half a refresh: 3.03 / 8.33 ms | 31–36 / 25–36 ms | 1.5–2.0 / 2.5 ms |
  | — against the cut's own clock, mean (worst) | | — | +0.03–0.05 (+2.0) / −0.11–−0.14 (−2.5) ms |
  | Playback 500 drawings: skipped; worst against time | 0; as above | 0; 2.3–3.1 / 1.9–4.3 ms | 0; 1.0–1.1 / 0.3–0.4 ms |
  | Wait before the first frame (Return to the first new frame shown) | 0.5 s | 52–64 ms | 50–53 ms |
  | CPU while playing (user + system, of one core) | 25 % | 4K 324–338 %, 500 drawings 95 % | 4K 4 %, 500 drawings 3 % |
  | Memory (PSS) while playing, peak | 4K 600 MB (peak 1 GB); 500 drawings 700 MB | 391–431 / 172–178 MiB | 314–331 / 150–161 MiB |
  | GPU memory: the compositor's own (machine's VRAM in use, rise) | — | — | 4K 685 MiB (728–817); 500 drawings 1076 MiB (1096–1186) |
  | Pen to screen p99, one continuous stroke, 165 / 60 Hz (2 runs, before / after alternating) | 10.06 / 20.67 ms | 8.29–8.34 / 18.83–18.89 ms | 8.24–8.29 / 18.88–18.93 ms |
  | Composite, every tile of 4K × 20 layers (GPU, `layers_speed` test) | — | — | ~2 ms; 10 tiles of a stroke 0.23 ms |

  Notes: "work" is the app's own `workNs` (from when the frame was due to start; at 60 Hz it
  counts the wait for drawing late, so its p95 reads 11–14 ms while the key reaches the screen
  in under 7). The GPU memory is mostly the tiles (4K: 14 854 tiles, 464 MiB; 500 drawings:
  26 938, the 1 GiB cap reached) and the kept bottom layers (16 bytes a pixel, 127 MiB at 4K).
  The fit's "worst" before at 4K is frames shown a refresh or more late (each took ~50 ms).
- **Budgets:** scrubbing at the display's rate, playback (0 skipped, on the nearest display
  frame, first frame under 0.5 s), CPU while playing, and memory pass for both test projects at
  165 and 60 Hz. Pen to screen is unchanged.
- **Follow-up after QA's gate on the combined branch** (QA's `tools/native-qa/phase4.py`, 3
  runs each, release, headless mutter):
  - **Pen to screen at 4K × 20 layers had regressed** (strokes on the top layer: 165 Hz p99 8.5
    → 13.0 ms with 6–8 misses; 60 Hz 25.6 → 37.3 ms). Cause: when a stroke ended, its drawing
    was marked changed (for its thumbnail) and the GPU's copy of it thrown away, so the whole
    drawing went up again and was composited again in the next frame, every stroke; the late
    frames widened the pacer's margin. A drawing a layer shows is kept up to date tile by tile,
    so now only one changed out of sight is sent up again. Thumbnails and the painter's own
    picture also wait until the pen has rested 0.4 s (each takes milliseconds of the window's
    thread at 4K; they had landed between strokes). Now: **165 Hz p99 8.35–8.45 ms, 0–1 missed;
    60 Hz 19.1–19.8 ms, 0 missed** (before the GPU layers: 8.5 / 19.3–26.3 ms).
  - **4K scrubbing's slowest frame change** (6.5 ms): a pause made the layers that change every
    other frame count as still, so the kept bottom layers were rebuilt on the next two frame
    changes. Layers' stillness is now counted in frames where something changed. The atlas
    grows between frames (ahead of what goes up), not in a frame. Now 4K 165 Hz work p99
    4.5–6.5 ms (median 4.8), key to shown p99 7.3–12.1 ms, never shown 0; 500 drawings work
    p99 4.6–4.7 ms.
  - **GPU memory:** the cap now covers all the compositor takes (tiles, picture, kept bottom
    layers, staging), and the atlas grows a quarter at a time (doubling left up to half
    unused). The whole app, from amdgpu's fdinfo (resident VRAM + GTT; QA's sampler adds both
    `drm-memory-*` and `drm-resident-*` lines, which double counts: its 1584 / 2273 MiB are
    792 / 1137 MiB): **4K × 20 layers 768 MiB (VRAM 702 + GTT 66), up to ~890 MiB while playing
    (the kept bottom layers, 127 MiB, made at the first frame change); 500 drawings 948 MiB
    (906 + 42)**. At 4K the compositor is 662 MiB: tiles 486 (14 854 held), kept bottom layers
    127, picture 32, staging 16; the rest of the app ~100 MiB (the canvas image 32 and its
    staging 32, the window's buffers, the interface's atlas and its staging).
  - Playback and memory unchanged: 0 skipped, all frames on time, 3–4 % of a core, PSS 333 /
    164 MiB.
- **Open:** VRAM has no budget yet (the compositor takes up to 920 MiB; a smaller GPU gets a
  quarter of its memory and evicts); a project whose one frame needs more tiles than that goes back to the
  CPU path for 3 s at a time; layer styles and adjustment layers are still composited on the CPU;
  on a real display (Hyprland, a vblank grid) playback's lead is measured the same way but not
  checked yet.

### Sound and PSD

- **Sound** (`crates/sound`, `apps/native/.../engine/sound`):
  - **Decoding:** Symphonia (pure Rust) reads WAV, AIFF, MP3, FLAC, Ogg Vorbis, AAC-LC (ADTS,
    MP4/M4A) and ALAC, once, off the window's thread; everything is kept at 48 kHz (other rates
    resampled once, a Kaiser-windowed sinc). What Symphonia can't read — Opus (`.opus`, Ogg or
    WebM) and HE-AAC — FFmpeg decodes when it's installed (it already is for video export).
  - **Output:** cpal (ALSA, which reaches PipeWire and PulseAudio through their ALSA plugins). The
    mixer runs in cpal's callback and never allocates, locks or frees there (a test counts it):
    commands come through a lock-free ring (rtrb) and go back the same way to be dropped. The
    output is opened (not playing) when a project with sound opens, plays from Play or a scrub,
    and pauses 1.5 s after the sound stops, so idle stays at 0 frames and 0 % CPU. The device's
    own buffer size is used (a fixed 480 underran every cycle under PipeWire's 1024 quantum).
  - **In step with the picture:** the mixer knows when each buffer will be heard (cpal's
    stream timestamps, mapped to the app's clock by their smallest offset seen: cpal's
    callback time is when the device last reported, up to a quantum ago) and plays the scene
    sample playback's clock says is due then, warping its time by at most 0.2 % to follow the
    clock (no drift, no pitch change); a jump over 3 ms (an underrun) is taken at once.
  - **Starting:** a play's clock starts when its first sound can be heard (the mixer says
    when; the frame showing holds that long, the output's latency), so a sound on the first
    frame is heard from its start, as in today's app. Frames reach the screen a
    little away from the clock's time (on mutter, 0.6–0.8 of a refresh early: playback's lead
    overestimates the show delay); the sound follows the frames as presented (the median of the
    play's latest 48 frames' presentation times, from its third frame; kept for the next play).
  - **Scrubbing** plays the frame's snippet (1/12 s or two frames, faded); the timeline shows a
    row per clip with its waveform (made once, off-thread), mutes, moves (dragged by frames) and
    removes clips; saving writes them back.
  - **Export:** a video gets the cut's (or loop range's) mix: clips by scene frame, cuts one
    after another, gain, mute, negative starts, sample-exact (tests), written to a WAV a second
    at a time on the export's thread; MP4 gets AAC, WebM Opus.
  - **No sound in tests and checks:** the system's output opens only for a normal start;
    `PENCILPILOT_NO_SOUND`, `PENCILPILOT_NO_SYSTEM_WINDOWS`, `--stats` and `--quit-after` play to
    a silent output (no device) that records what it played. Only ALSA's `null` device was
    opened to prove the device path.
- **PSD export** (`crates/export` `psd`): the export dialog's PSD writes the frame showing with
  its layers (names, opacity, blend, visibility, clipping, masks, groups, styles drawn in,
  adjustments kept hidden by name) and the flattened picture: the current app's writer, ported;
  for the same document its bytes are the same (a fixture written by `psd.ts`), and it reads back
  (a reader after `psd-read.ts`). Layers are asked for one at a time, on a thread of its own.
- **Proposed budgets** (new with this step): sound against the frame shown within ±1 display
  frame; no drift over 60 s; sound heard within 50 ms of Play.
- **Measured** (release, headless mutter, private D-Bus, the silent output at 20 ms latency;
  a 1500-frame cut at 24 fps under 65 s of music, `tools/native-qa/sound_window.py`):

  | What | Budget | Measured |
  |---|---|---|
  | Sound vs the frame shown, 60 s, 165 Hz | ±6.06 ms | p50 0.0, p95 0.17, worst 3.6 ms (1463 frames) |
  | Sound vs the frame shown, 60 s, 60 Hz | ±16.67 ms | p50 0.13, p95 0.40, worst 2.9 ms |
  | Drift over the minute | none | 0.02 / 0.27 ms a minute (165 / 60 Hz) |
  | The session's first play, its first two frames | as above | −8.2, −4.4 ms at 165 Hz (−11.2, −8.9 at 60); the rest as above |
  | Play to sound heard | 50 ms | 31.5–31.8 ms (20 ms of it the output's latency) |
  | Simulated sound card ±200 ppm, 1 ms callback jitter, 60 s (unit test) | — | under 1 ms throughout, under 0.5 ms at the end (the test's bounds) |
  | Idle, project with sound open | 0 frames, ~0 CPU | 0 frames, 0.0 % of a core |
  | Export with sound, 1080p (62.5 s): MP4 / WebM peak | 1 GB | 384 / 460 MiB; streams 62.5 s, AAC / Opus |
  | Export with sound, 4K MP4 peak | 1 GB | 652 MiB (WebM 1.19 GB: libvpx, as without sound) |
  | Exported sound vs the mix | — | lag 0 ms; correlation 1.000 (AAC), 0.984 (Opus) |

- **Measured through PipeWire** (QA's harness, `tools/native-qa/phase4.py sync` and
  `sound-start` on `native/p4-qa-work`: the app's ALSA `null` device is a private, device-less
  PipeWire null sink recorded on its own sample clock; clicks every 12 frames for 10 s, 3 runs
  each at 165 and 60 Hz, two projects; offsets less what the recorder adds):

  | What | Budget | Quantum 1024 (the owner's) | Quantum 256 |
  |---|---|---|---|
  | Click vs its frame shown, p50 | ±1 display frame | −0.48 to −0.03 ms | −0.44 to −0.05 ms |
  | Click vs its frame shown, worst after the first | ±6.06 / 16.67 ms | −0.93 to +0.01 ms | within ±4.7 ms (all clicks) |
  | The first click (on the frame showing at Play) | — | +11 to +20 ms after that frame first showed: it holds until the sound can be heard | +0 to +4.7 ms |
  | Play to sound heard | 50 ms | 36–48 ms | 7–19 ms |
  | A tone from frame 0: its start not heard | 0 | 0–1 ms (5 runs), once 21 ms heard early | 0–5 ms |

  Before the fix (QA's gate): clicks −0.1 to +19.4 ms late at quantum 1024 (a fixed 480-sample
  buffer underran every cycle or two, and the mixer took 20 ms jumps as drift to warp
  through), and the first 19–26 ms of a play weren't heard. One of the twelve 1024 runs at
  165 Hz isn't matched by the harness: its picture skipped frames 11–12 under load (load
  average 5), which leaves no anchor frame.

- **Fixed on the way:** a video scaled while written lost its sound (the sound's `-i` came after
  `-vf`, which FFmpeg refuses); `-shortest` held up to 10 s of frames back (1 GB at 1080p): the
  mix is made as long as the frames instead.
- **Open:** the first play of a session at 165 Hz on the silent output (its first frame 2 ms past
  the budget, until the frames' timing is known); the real device's latency on the owner's PipeWire (only ALSA
  `null` was opened here); adding sounds and lip-sync (the current app's) aren't ported yet;
  undo for clip moves.

## Phase 6: drawing together (2026-11-28)

The native app takes part in the current app's live sessions (ADR-0013): it hosts, joins with
a `pp1-` code, and draws with others, the current app included, in the same session. **The rule
for a mixed session:** the native app never destroys or alters what it doesn't support.

- **The session's state is `crates/together`'s `Together`** (the current app's `together.ts`,
  ported, edit for edit): layers, groups, who may draw on each, asks, the whole timeline (every
  scene and cut, notes, markers, sound clips, mouth charts, stages, palettes), masks, line
  strokes, sound files, the joiner's snapshot, coming back after a break. It runs on the
  session's own thread (`engine/together/net.rs`, a small tokio runtime around
  `crates/share`'s `Session`), never on the window's.
- **The canvas is asked, not shared** (`engine/together/port.rs`, `serve.rs`): `Together`'s
  `CanvasPort` calls go to the window's thread, which answers them between frames (3 ms a
  tick at most) and never waits on the session's. The heavy work stays on the session's
  thread: a drawing's tiles encoded from the painter's copy, tiles put in decoded and
  compared there (a hash each: only those that changed reach the painter). A pipe the window's
  wait watches wakes it (`crates/window`'s `Waker`): no polling.
- **What the native app doesn't show stays as it came:**
  - the timeline is the session's, whole; only the tracks of the cut the native app shows (the
    sheet) are read back from it, and a static layer's length stays the session's;
  - a layer's look comes back as the session set it, but for what changes here (eye,
    opacity, blend where the native app has it): a blend mode or style it hasn't isn't
    rewritten;
  - line and adjustment layers made in the current app show their pixels (line layers) and stay
    locked here; masks show; groups are kept (the painter's groups; shown in the layers panel,
    changed in the current app);
  - others' tiles are kept exactly as they came (straight RGBA, compressed) and used for saving
    and passing on; a drawing not in the painter is kept compressed as it came.
- **Saving a shared project:** the session's whole timeline and every drawing in it (other cuts'
  too), its groups and the sound files it sent; tiles past the canvas are left out and tiles at
  its edge are written as they are, as the current app's writer does; live-preview layers
  aren't saved.
- **Hosting a project from its file** shares its whole timeline: drawings of cuts the native
  app doesn't show go as the file has them (no decoding).
- **Joining** puts the project open aside (hidden, locked), as the current app does; a native
  host's snapshot adds the project's size and frame (fields the current app ignores), and a
  joiner whose project is another size opens one of that size.
- **Live strokes:** this app's stroke goes as it's drawn, a frame's worth of points (24 a
  datagram) at most every 16 ms; its start is said again soon after (40, 100, 200 ms) and then
  every 0.5 s, so a start lost on a quiet link still shows. Others' are drawn with their brush on
  a layer of their own until their tiles come (or 2 s after the stroke's end, a lost end).
- **Losing touch:** a session lost (closed under it) or split (this app took over alone while
  others were there) is told, and the native app goes back once to whoever of it is online, or
  hosts it again. Leaving keeps the session to rejoin within the app's run.
- **Identity:** the current app's key file (`$XDG_DATA_HOME/app.pencilpilot.studio/share/key`).
  **Checks never use a relay**; `--host` / `--join <code>` / `--name` start a session without the
  interface, for checks only; `PENCILPILOT_WIRE_LOG` writes what this app sends (no pixels).
- **Measured** (release, native ↔ native on loopback, each on a headless mutter and D-Bus of
  its own; 3 runs, load average 2.4–3.6 except the 8-member runs, whose 16 processes load the
  machine themselves to 4–11):

  | What | Budget | 165 Hz | 60 Hz |
  |---|---|---|---|
  | Pen to the other's screen (live), p99 | 50 ms | 6.2–6.6 ms | 13.3–13.5 ms (one run 29.7) |
  | Stroke's end to its tiles shown there, worst | 100 ms | 15–21 ms | 30 ms |
  | Pen to screen while the other draws, p99 | 10.06 / 20.67 ms | 8.3–9.5 ms | 18.5–18.6 ms |
  | Missed frames while both draw | 0 | 0–3 | 0–1 |
  | Joining 4K × 20 layers: connected → drawable | 3 s | 1.03–1.11 s (a current-app host: 0.67 s) | |
  | — memory, peak PSS (joiner / host) | 600 MiB | 439–467 / 447–456 MiB (joining a current-app host: 383–536) | |
  | Another member's 4K picture coming in while drawing: PSS; pen p99 | 600 MiB | 588–619 MiB; 8.1–8.4 ms (4 missed) | 33.5 ms (2 missed) |
  | 8 members drawing at once | none lost | every edit; all 8 pictures the same | |
  | — pen to screen meanwhile, p99 | 10.06 ms | 8.5–12.9 ms (4–7 missed); the same app with no one drawing 8.4–12.8 | |

  With the current app (QA's harness, run here): first strokes, timeline merges, the whole
  timeline both ways (but the current app's copy of a file a native host shares, below),
  offline 5 s and 40 s, big erases pass.
- **Since:** the crate's cache is compressed and tiles come in as they came over the wire
  (`put_deflated`: kept compressed, shared with the crate's copy, decoded on the session's own
  few threads, at a lower priority than the window's); the window answers the session's
  questions back to back while it joins (waiting up to a tick's room for the next, not a loop
  of the window each); a stroke's start goes out at pen-down straight from the window's thread
  (not behind the session thread's work); the window no longer spins when work is due within
  the frames' lead while not playing (it was waking at once again and again, idle);
  taking over as host in a hand-over waits 15 s for the others (5 s was too short on a slow CI machine; over a relay it can take seconds) to come over before calling the
  session lost.
- **Stroke starts** (what decided the 60 Hz pen numbers): the frame for a press was counted
  from the pointer's hover before it (a move with nothing to show, which drew no frame; now
  dropped), so a stroke's first frame read 33.5 ms. What's left is mutter's: after a pause
  it shows the first frame 8.4–8.6 ms after it's handed over (every time, at a phase of its
  own), so the stroke's second frame, for the refresh after, shows ~21.6 ms after its first
  sample came: at 60 Hz the p99 of strokes with pauses is 21.6 ms against 20.67 (165 Hz:
  7.2–7.4 ms, 0 missed). Thumbnails of drawings kept out of the painter (the strips', made
  when a project opens) are made on the session's low-priority threads from what's kept, not
  by decoding each 4K drawing into the painter on the window's thread (4–12 ms a tick for the
  first seconds: what QA saw as the frames tick during a join that came right after launch);
  the painter's own picture catches up 32 tiles a tick (0.8 ms), and the session's questions
  take at most 1 ms a tick while the pen is down.
- **A live stroke's start** leaves at the pen event: the other native app receives it
  0.15–0.31 ms after the pen goes down (passing state goes out on a thread of its own, never
  the window's nor behind the session's work); what a native stroke's start takes to arrive
  in the current app beyond that (0–35 ms) is spent on its side, after the datagram came.
- **QA's gate at merge** (native/phase6 @ d81c4fd, 3 runs at 60 and 165 Hz, load ≤ 3; the
  current app built from this branch). Every functional check passes: first strokes, timeline
  races and merges, the whole timeline both ways, joining a file, groups, big erases, undo,
  access, chat, host leaving both ways, 5 s and 40 s outages, unknown and AI-made edits
  dropped, solo opens no connection. Pixels: the native copy equals the bytes that travelled
  (12/12); the current app within ±1 premultiplied (its own rounding).

  | | Budget | Measured |
  |---|---|---|
  | Pen while 7 others draw, p99 (165 / 60 Hz) | 10.1 / 20.7 ms | 9.4 / 19.6 ms, 0–1 missed |
  | Others' edits on screen, p99 | 2 frames | 8.3 / 18.8 ms, none later than 2 frames |
  | 8 members | none lost | 1540 of 1540 edits everywhere |
  | Joining 4K × 20, every direction | 3 s, 600 MiB | 0.7–1.9 s, 356–511 MiB |
  | Live stroke shown, current app → native | 50 ms | median 23–31, max 30–43 ms |
  | Live stroke visible, native → current app | 50 ms | median 29–30, **max 52–65 ms** |
  | Tiles after a stroke's end | 100 ms | native → current ≤ 10 ms; current → native 57–63 ms |

- **Open at merge:**
  - ~~**Native → current app live stroke**~~ (closed 2026-11-28): no message was lost. QA matched
    each stroke's start by time; the current app's page clock counts whole milliseconds, so a
    start that came at once could read slightly before pen-down and was skipped for the 20 ms
    resend. Matched by the stroke's key, the visible max is 29–36 ms (budget 50). Separately,
    each received stroke made the current app re-composite the whole drawing (every tile
    marked changed), a page stall growing with every stroke (7 → 27 ms) that delayed the next
    start; the brush engine now marks only tiles that changed (render a flat 7–9 ms; starts
    within 10 ms).
  - **Pen during a 4K join served or a 4K picture arriving:** p99 22.8 / 11.8 ms (60 / 165 Hz)
    during a join, with 4–11 missed frames at 165 Hz; 25.9 / 11.8 ms during a 4K import. At
    60 Hz the same host was already over (21.7 ms) before the join.
  - **First strokes alone at 60 Hz:** p99 20.9 ms (1 of 3 runs over): headless mutter shows the
    first frame after a pause 8.4–8.6 ms after it's handed over.
- **Phase 7 parity (not yet):** rejoining a session from the project file (the current app keeps
  it in `extra.share`); drawing on line layers and editing groups natively; layer styles drawn;
  adjustment layers shown; the invite as a QR code.

## Phase 7 batch 1: safe to use (2026-11-29)

Projects from the current app look right here and are never damaged by a save here; the
layers panel has its basics; timeline edits undo with painting.

- **Projects look right** (`engine/files/load.rs`, `spec.rs`): opening restores every layer as
  the current app's `restoreLayers` does: blend, alpha lock, clipping, the style (read and
  kept in range as `layer-style.ts` reads it), masks (each layer's from the drawing it shows
  on the project's first frame, as the current app's reader takes it), adjustment layers (the
  file's settings turned into the engine's change as `tone.ts` does: curves, levels, gradient
  map, hue / saturation, brightness / contrast), text and line layer flags, then groups (the
  first layer of each starts it, the rest join; pass-through, as there). A test opens a
  project with all of them (two frames; masks, a 70 % group with multiply, clipped and
  screen layers, a hidden group, curves, hue and gradient map adjustment layers, an outlined
  and shadowed layer, a glowing one) and compares the native picture with the current app's
  (its restore done on the same engine, composited by it): **0 levels apart** on the CPU
  path, **at most 1** on the GPU path.
- **On the GPU now:** adjustment layers (the shader does `colour_op`: the change, its tables,
  through the layer's mask and opacity, clipped; a test checks each kind against the CPU) and
  styled layers (composited from their styled pixels: the painter's for the drawing it
  shows, kept up to date as it restyles around strokes; other drawings styled ahead on the
  going-up-ahead threads, `brush::StyleJob`). Still on the CPU: painting a mask, more than 32
  layers.
- **Never damage a file** (`engine/files/save.rs` `stale_lines`, `engine/lines.rs`): the
  current app keeps a line layer's strokes and a plain layer's editable strokes (with the
  pixels under them) beside the pixels, and draws from them again on any line edit.
  - **A brush stroke on a line layer is kept as a line stroke**, as the current app keeps it:
    painted with the brush as the current app sets one up to replay a stroke (the brush
    file's own pressure and smoothing; size, opacity, colour as it sets them; no symmetry), its
    brush state seeded, its points kept; saving adds it to the drawing's line data, so the
    layer stays a line layer. Each is a painter step with a note of its own: undo takes it out
    of the line data, redo puts it back. Before saving, a new drawing's strokes are drawn again
    here and must make its pixels (otherwise it's treated as other paint).
  - **Other paint on a line layer** (the Eraser, a fill, a transform: the engine makes the
    layer plain then, as the current app asks to) saves the layer as a plain one; only the
    drawings whose pixels changed lose their line data, every other drawing's is kept byte
    for byte.
  - **A plain layer's editable strokes** (the file keeps them with the pixels under them):
    opening puts those pixels back in the painter, so a brush stroke there (not alpha-locked,
    no selection, as in the current app) is one more editable stroke, the pixels it went
    over joining them, as the engine does it; saving writes the strokes and those pixels.
    Other paint that lands on the strokes makes all that drawing's strokes plain pixels.
  - The round-trip test makes real strokes with the engine, opens the file here, paints on
    the line layer and the plain one, saves, and reads the file as the current app does,
    replaying every stroke it would draw from: none changes a pixel; the line layer's new
    stroke is its third; the old save (strokes kept as they were) would have redrawn both
    drawings over the new paint; painting and undoing leaves the line data as it was. Every
    other kind of layer, untouched, comes back as the file had it (settings, masks in every
    drawing of the layer, groups, adjustment settings and masks, styles, text, line data, the
    cut). Masks edited here are written into every drawing of their layer, in every cut.
  - **Adjustment layers' masks:** read from the layer's cel on the first frame (a still keeps
    them so) or, in an animation, from a new optional part of the file, `layerMasks` (by layer
    id: an adjustment layer has no drawings to keep one in; `crates/ppstudio` `FORMAT.md`);
    written back the same way (a project without scenes is saved with one, as the current
    app saves it). The current app's writer dropped an adjustment layer's mask in every animation; it now writes
    and reads `layerMasks` too (`apps/studio/src-tauri/src/project.rs`, with a test).
- **Layers panel** (`shell/panel.rs`, `frames/mod.rs` ops): thumbnails (the frame's drawing;
  the mask's beside it), rename (double-click, F2, menu), duplicate, delete, merge down,
  visibility, lock, opacity, blend mode, clip to below, alpha lock; masks: add, paint on
  (click its thumbnail), apply, delete; groups: new, leave, ungroup, rename, eye, opacity,
  collapse, move, merge, delete; drag to reorder (joins the group it lands in). Each is a
  painter undo step (a slider drag one step).
- **Timeline undo** (`frames/history.rs`): exposure changes, holds, marks, static layers, the
  loop range, sound clip moves / mutes / removes, new / duplicated / removed drawings are
  steps in the painter's history (its notes), in order with painting; a timeline change
  made by the same action as a painter step (a duplicated layer's cels, a new drawing
  started by painting a blank frame) is one step with it. Others' changes (drawing
  together) aren't steps.
- **Menu items nothing handled, hidden:** Cycle…, Add a marker, Markers…, Pin this frame,
  Unpin all, Show as outlines, Lip sync from a sound…, New cut, New scene, the camera, pin
  and flip buttons.
- **The budget misses of the first pass, fixed:**
  - **Pen on a styled layer** (19.5–35.6 / 34–60 ms p99): the frame's work was the engine
    restyling around the stroke: 3–35 ms a frame for one or two changed tiles. Two causes in
    `crates/brush` `style.rs`: every pixel looked its tile (and its mask's) up in the layer's
    map, and a few rows of tiles were styled as one band on one core. Now tiles are looked up
    once a tile and a short span is styled a row a band, side by side: 3.1 / 17.6 ms (p50 /
    p99, a 4K stroke, release) → 0.34 / 0.68 ms. The restyled tiles reach the GPU as the
    painter says them (`Changes::styled`), not every tile changed some other way. The rare
    slow frame had widened the pacer's margin (5 ms against 2 without styles): it's 2.6–3.1 ms
    now.
  - **Resting after scrubbing** no longer styles a styled layer's new drawing whole on the
    window's thread (~40–60 ms at 4K): with the GPU compositing, the painter leaves it
    (`Painter::set_defer_restyle`; the GPU has it styled ahead on other threads) and styles
    only what changes after; its own picture styles the rest when something needs it
    (`flush`: saving, the eyedropper, a PNG), or at once when the CPU composites again.
  - **Memory:** ~70 MiB of it was freed tiles held in the allocator's per-thread arenas (the
    threads decoding and styling ahead free hundreds of tiles a moment after making them).
    The allocator is kept to two arenas (`crates/window` `memory`, glibc only, set before any
    thread starts): 594–617 → 535–547 MiB.
  - **The 60 Hz pen on an unstyled layer of the styled project** (39–50 ms in two of three
    runs): not found to be the app. Those runs shared the machine with a QA build and another
    app instance (their load wasn't recorded; the styled-layer runs just before them were at
    load 7–8). Run again with each run started at load ≤ 2.5, all six are within budget,
    before the other fixes (19.2–19.4 ms) and after (below), with each frame's own work
    under 1.7 ms (`--stats` `workNs`) and nothing missed.
- **Measured** (release, headless mutter 1440 × 900, private D-Bus; the 4K × 20 layers project
  with three full-canvas masks, two groups, two adjustment layers and, "styled", an outline on
  an animated layer and a drop shadow on a still: `fidelity_tests::make_fx_4k`; 3 runs each,
  each started at load average ≤ 2.5, the range):

  | What | Budget | Styled | Without the styles |
  |---|---|---|---|
  | Scrubbing 165 Hz: frame change work p50 / p99 | the display's rate | 1.4–1.5 / 6.7–6.9 ms | 1.6–2.0 / 5.5–5.8 ms |
  | — key to shown p99; never shown; changes over 1.5 refreshes apart | | 8.0–9.1 ms; 0; 0–2 of 45 | 5.2–7.2 ms; 0; 1 |
  | Scrubbing 60 Hz: key to shown p99; never shown | | 7.4–8.7 ms; 0 | 3.7–8.5 ms; 0 |
  | Playback 24 fps, 165 / 60 Hz: skipped; worst against its time | 0; 3.03 / 8.33 ms | 0; 1.3–1.8 / 1.9–2.1 ms | 0; 1.4–1.9 / 2.3–4.1 ms |
  | — first frame; CPU of one core | 0.5 s; 25 % | 49 ms; 4 % | 49–50 ms; 4 % |
  | Memory (PSS) open / playing, peak | 600 MiB (peak 1 GB) | 535–547 MiB | 500–510 MiB |
  | Pen to screen p99 on the outlined layer, 165 / 60 Hz | 10.06 / 20.67 ms | 9.2–10.0 / 19.7–19.9 ms; missed 0–2 / 0 | — |
  | Pen to screen p99 on an unstyled layer, 165 / 60 Hz | 10.06 / 20.67 ms | 8.5–8.6 / 19.2–19.3 ms; 0 missed | 8.4–8.5 / 19.1–19.3 ms; 0 missed |

  The baseline projects with this build (3 runs): 4K × 20 layers scrubbing work p99 5.4–5.9
  ms, key to shown p99 3.5–3.8 ms; 500 drawings 4.1–4.6 / 2.4–4.1 ms; playback 0 skipped,
  worst 0.5–0.6 / 0.1–0.2 ms; PSS 347–352 / 170–171 MiB.
- **Found by QA against the real current app, fixed** (QA's `tools/native-qa/b1.py budgets`
  on its 4K test project `b1-anim-2160`: 23 layers with every kind, sound, a loop range;
  3 runs each started at load ≤ 2.5):
  - **A scrub step stalled 366 ms at 165 Hz** (the same step every run: the second key after a
    0.3 s pause). After any 80 ms rest the painter's own picture caught up 32 tiles a tick,
    and with 23 layers and adjustments those took 4–5 ms; two such ticks between keys made
    the window take two keys in one frame, so a frame was never shown. Going from frame to
    frame now counts as input (the painter's catching up and the thumbnails wait for 0.4 s
    of rest, as they do for the pen), and the tiles a tick follow what they cost (about 0.8
    ms). Key to shown p99 now **2.7–3.2 ms** (165 Hz) / **2.7–2.8 ms** (60 Hz), no slow
    step, none never shown.
  - **Playback's first frame came 14 ms early** (165 Hz; QA's fit: 13.8–19.6 ms off): playing
    from a frame outside the loop range jumped to the range's first frame at once, before the
    play's clock had moved to when its sound could be heard. The jump now waits for the clock
    (the frame showing holds, as it does for the sound), and the pass Play starts in uses the
    lead playing frames are made with. Worst against the schedule now **0.1–1.9 ms** (165 Hz)
    / **0.5–0.6 ms** (60 Hz), none skipped.
  - **Pen to screen after scrubbing** (QA, strokes inside the canvas on its project's active
    plain layer: p99 11.0–11.6 ms at 165 Hz, 32.9–33.2 ms at 60 Hz, the first second or so of
    drawing a refresh late). The pacer's margin (how long before the refresh a frame starts)
    follows the 95th percentile of recent frames' work, counted from each frame's planned
    start. A key during scrubbing comes at any moment and its frame is drawn at once, often
    well after the start planned for that refresh: counted from there, the frames "took" most
    of a refresh, the margin grew past three quarters of one (60 Hz), frames were drawn as
    soon as the compositor asked, and the pen's first strokes after it showed a refresh late,
    until 64 frames had pushed those out. A frame now counts from its planned start only when
    the window slept until then; otherwise from when it started (`shell/mod.rs`); and the
    slack is at least a tenth of a refresh (1.7 ms at 60 Hz: the GPU's part of a frame comes
    after it's handed over). Now, on QA's project, its plain layer with editable strokes, QA's
    harness (load average 0.4–1.4): **8.8–9.8 ms at 165 Hz** (0–1 missed), **20.4, 26.4,
    20.5 ms at 60 Hz** (budget 20.67). The run over had two refreshes missed, each the frame
    just after a stroke ended, with no long frame or tick to show for it: not found yet (open).
    (The earlier note here, that QA's strokes partly missed the canvas, was true of that run
    but wasn't the cause.)
  - Memory with the project open: 364–368 MiB.
- **Chosen (owner may change):**
  - Brush strokes on a line layer are kept as line strokes; Eraser strokes there (the current
    app's line eraser cuts strokes into pieces) and strokes with symmetry are other paint, which
    makes the layer plain, as other tools do in the current app. Other paint on a plain
    layer's editable strokes makes all that drawing's strokes plain pixels (the current app
    bakes only those under it and older ones sharing their tiles).
  - An adjustment layer's mask in an animation is kept in the file's new `layerMasks`; the
    current app's reader before this change doesn't know it (it opens such a mask as none, as
    it saved them).
  - A layer's mask comes from the drawing it shows on the project's first frame, as the current
    app's reader takes it (a layer with no drawing there opens unmasked, as there).
  - Rarer layer actions are in the row's right-click menu; blend mode is a second menu from it;
    the panel keeps six buttons; adding a mask goes on to paint it, as in the current app.
  - Changing frame ends painting a mask (the painter can't show other drawings meanwhile).
  - Merge down and merge group in an animation merge the drawings on the current frame (the
    engine's behaviour, as in the current app).
  - After undoing or redoing a timeline step the frame stays where it is; colour status
    changes aren't undo steps; undoing an older step brings back the whole timeline as it was
    (others' later changes too), as in the current app.
  - A timeline change made by the same action as a painter step undoes with it.
- **Open:**
  - The 60 Hz pen on QA's project: one run in three over budget (26.4 ms p99), from a
    refresh missed just after a stroke ends now and then.
  - Drawing on a styled layer at 4K is within budget but close at 165 Hz (p99 9.2–10.0 ms,
    0–2 missed frames): the outline is still styled around the stroke on the window's
    thread.
  - Not built: editing styles, making or editing adjustment layers, converting text and line
    layers to pixels, making new line layers, the Select line tool and the line eraser; File › Import… still does nothing; the
    Scene and Cut trays keep their placeholders (the multi-cut model).
  - Layer edits in a shared session aren't asked of the others first, as the current app asks.

## Phase 7 batch 2: a real app (2026-11-29)

The minimum for a Linux beta, and the GPU and interface crates portable to Windows.

- **No demo on launch: a start page** (`shell/home.rs`). The app opens on it (in the design's
  language: the design has none): unsaved work found (every recovery copy, thumbnail, size,
  layers, when; Recover or Discard), New (the current app's six templates, Custom, Draw
  together: a new HD canvas and the session's dialog), Recent (thumbnails, size, when; "Moved or
  deleted"; × takes one off the list, the file stays), About, Settings, Open…. Its lists are
  read off the window's thread (each file's manifest and thumbnail only). The header's mark
  (and File › Start page) brings it back over the open project ("Back to …"). A project named
  on the command line, or the last one when Settings says so, opens instead. Checks
  (`--quit-after`, `--stats`) still start on the demo unless `--start-page`, so the harnesses
  keep working. `--render home|new|settings|about|licences` draws them for screenshots.
- **File › New… (Ctrl+N): New project** (`shell/dialogs.rs`): the templates and Custom (64–8192 px
  a side, 1–60 fps; Settings' new-project size to start with).
- **Settings** (`settings.rs`, `shell/dialogs.rs`; File › Settings…, Ctrl+,, the start page):
  `settings.json` in the config folder, the current app's names, read once, written off the
  thread when one changes, anything wrong falling back to its default. General: theme (light,
  dark, as the system: the portal's `color-scheme`, asked off the thread and only on a normal
  start), size of everything (80–150 %), left-handed (the tool column and the panel swap sides),
  tooltips, ask "Save first?" (off: a recovery copy is kept instead), the sound snippet when
  stepping, open the last project at start, recent projects shown. Pen and canvas: pressure and
  tilt, the scroll wheel (moves the view, as the current app, or zooms; Ctrl zooms either way),
  zoom towards the pointer, zoom speed, steady lines (the Brushes panel's slider, both ways).
  Files: recovery copy interval, versions kept, new-project size and rate, where the files are.
  Drawing together: your name (the dialog's field, both ways). The window's size and whether
  it's maximized are kept in the state folder (Wayland gives no position to keep).
- **The dark theme** (`crates/ui` `Theme::dark`): the shell's light pieces take their colours
  from the theme now (the timeline and the tool column were dark already; the canvas's page
  stays white).
- **Versions** (`engine/files/versions.rs`): before a save replaces a file, the file is copied
  aside on the save's own thread, the newest 20 kept (Settings: 0–100), in the current app's
  layout (`versions/<16 hex of BLAKE3(path)>/v<ms>.ppstudio`, `path.txt`) so each project's
  history carries on at the switch. File › Versions… lists them (thumbnail, when, size); one
  opens as the project with its changes unsaved.
- **Recovery** (`engine/files/recovery.rs`): a copy every 20 s while there are unsaved changes
  (Settings: never, 10 s, 20 s, 1 min, 5 min), not again when nothing changed since the last; one
  per project, one per document never saved (keyed by the run and the document, so two such
  survive). All are offered on the start page; started on a project instead, a question offers
  them (one: Open / Discard; several: Show them).
- **Its own app id** (`paths.rs`): `app.pencilpilot.native` for the window and its folders
  (Linux `$XDG_CONFIG_HOME/app.pencilpilot.native`, `$XDG_STATE_HOME/app.pencilpilot.native`;
  Windows `%APPDATA%`, `%LOCALAPPDATA%`; macOS Application Support). Drawing together's key is
  still read from the current app's folder (the same member); when there's none yet, it's made
  there, so this computer is the same member in both apps (intended, the lead decided). `PENCILPILOT_HOME` puts all of it
  in one folder (checks); unit tests use a folder of their own.
- **About and licences**: About (version, credits: the six built-in brushes are all CC0 —
  David Revoy's Brushkit, Aotz by Anderson Prado, the Rough pencil derived from Revoy's 2B; the
  fonts under OFL 1.1; FFmpeg is the system's, its own licence). Licences lists every crate built
  in with its licence's text and the fonts' OFL: `apps/native/licences/third-party.txt`, made
  by `tools/licences/notices.sh` (cargo-about, offline) and checked by a test against
  `cargo tree` (388 crates for Linux today).
- **Menus:** File › Import… (Ctrl+I): a PNG, JPEG or WebP as a new layer named after it,
  fitted to the canvas, floating in its middle with the Transform tool (Enter keeps it).
  File › Project settings…: the frame rate (the canvas size is shown; changing it is
  drawing.md §15's Canvas size, not built). The View menu's items work the canvas (Zoom in /
  out, Fit, Actual size, Rotate, Flip, Onion skin); Full screen and F11 work; R is no longer
  shown for Rotate view.
- **Portability:** `crates/gpu` builds on Windows: the dmabuf presentation (`DmabufImage`, its
  device extensions, the DRM node) is `gpu::dmabuf`, Linux only; the device, renderer and
  compositor draw into a `FrameImage` (off-screen on any system; a dmabuf derefs to one).
  `crates/ui` builds as it is. Both are tested in CI's "Native core (Windows)" job (the GPU
  tests skip without Vulkan); checked here with `cargo check --target x86_64-pc-windows-gnu`.
  `crates/window` stays the Linux layer; the app's own crate isn't built for Windows yet.
- **Measured** (release, headless mutter 1440 × 900 at 165 Hz, private D-Bus, load average
  2.3–2.5; screenshots of the start page, New project, Settings, About and Licences, light and
  dark, from `--render`):

  | What | Budget | Measured |
  |---|---|---|
  | Startup to the first frame, warm: the start page (5 runs) | under 200 ms | 25–26 ms (the first run 89 ms) |
  | — the demo project, as checks start (5 runs) | | 53–54 ms |
  | Memory (PSS) on the start page, 2 s after starting (3 runs) | under 150 MiB | 49–51 MiB |
  | A recovery copy of the 4K × 20 layers project: the window's part (3 runs of 5 copies) | | 4.1–4.6 ms, the first after opening too |
  | — written on its own thread after that | | 59–75 ms |
  | — QA's pen steps with a copy at the pen's up (3 rounds) | a frame | 5.3–7.5 ms (without: 2.0–2.2 ms) |

  A copy is never written during a stroke, a move or a transform. Its window part is the
  changed tiles read from the painter; a copy of a project with a file keeps that file's
  thumbnail rather than making one (making one first had the painter composite its whole
  picture: 42–52 ms the first time after opening a 4K project, found by QA). Cold startup wasn't measured
  (dropping the page cache would have disturbed the QA run sharing the machine).
- **Left out of Settings, and why** (the current app's other preferences): the keymap
  (rebinding isn't built: drawing.md §1); workspaces, the panels' layout and the reference
  pictures' place (a different model here: animation.md §10, drawing.md §16); accent colour,
  the colour around the canvas, the checkerboard (no such drawing here yet); cursor, brush
  (size follows zoom, largest size, a size per brush, the default brush), rulers, units and
  ppi, smooth zoom, the selection's tint and marching ants, grid size and colours, guide colour,
  the onion skin's defaults (each its own feature in drawing.md / animation.md, not built or
  without these options); undo steps, editable strokes, hold to pick, frame memory and its folder
  (the engine has no such limits to set); touch (fingers, tap gestures: no touch input here);
  the projects folder (the portal's dialog isn't given a start folder yet); export format,
  quality and credits (the dialog has no quality, its format is remembered as used); ask before
  deleting one of My brushes (no My brushes); our own relay (a check-only variable here,
  `PENCILPILOT_RELAY`); updates (no self-update yet).
- **Chosen (owner may change):**
  - The start page is the app's home, in the design's language (the design has none): unsaved
    work first, then New (eight tiles in a row), then Recent, as the current app orders them.
    The header's mark opens it over the open project, with "Back to …".
  - New project is a window from File › New… and Ctrl+N; the start page's tiles make a project
    at once, as the current app's home does.
  - Settings is one window (General, Pen and canvas, Files, Drawing together), from the start
    page, File › Settings… and Ctrl+,; About is its own window (File › About PencilPilot, the
    start page, Settings).
  - The dark theme is this app's own (the design has only light): the paper and cards dark,
    coral kept, the canvas's page white, the timeline as it was.
  - The scroll wheel over the canvas moves the view by default, as in the current app (it
    zoomed here before); Ctrl and the wheel zoom.
  - Versions keep the current app's folder layout, in the state folder; File › Versions… is
    shown only for a project with a file.
  - Recovery copies: one per project and one per unsaved new document; all offered on the start
    page, those older than their project's file marked so; started on a project, a question
    offers the newer ones.
  - The beta's id `app.pencilpilot.native`; the folders from batch 1 (`~/.config/pencilpilot`,
    `~/.local/state/pencilpilot`) aren't carried over (only tests used them).
  - Import places the picture at its own size (fitted to the canvas only when bigger, as
    the native app did; the current app differs), in its middle, on a new layer named after
    the file, ready to move (as a paste); Project settings changes the frame rate only.
  - Checks (`--quit-after`, `--stats`) start on the demo project and never read or write
    settings or the window's size; `--start-page` starts them on the start page.
- **Found by QA, fixed:**
  - **A project made by the current app opened "unsaved"** (from batch 1 on: Quit, New and Open
    asked "Save first?" of an untouched project, and a recovery copy followed): its state was
    noted as saved before the painter's layers came back to the interface (blend, clipping,
    masks, adjustment layers, styles, text, groups: the first tick sets them). Opening now
    takes them first. QA's `an_untouched_project_has_nothing_unsaved` passes on its b1
    fixtures and the baseline's 4K project.
  - A damaged `settings.json` (not JSON, not an object) is kept beside as
    `settings.json.damaged-<time>` before the defaults are used, so the next change loses
    nothing.
  - Settings are cleaned as the current app cleans them: whole numbers rounded and kept in
    range (`versionsKept` −5 → 0, 3.4 → 3; `newWidth` 1000.6 → 1001), `autosaveSeconds` one of
    its choices or the default (45 → 20), up to 50 recent projects.
  - Recovery copies whose writing never finished (`….saving`, older than 5 minutes) are deleted
    at start; the start page says "A copy was kept" for one; the unit tests' folders go when
    their process ends.
  - The theme "as the system" asks the portal once at start; a change while running isn't
    followed. Windows and macOS don't ask yet (light).
  - The app crate itself (`apps/native`) isn't built for Windows: `crates/window` is Wayland
    only; `paths.rs` already knows Windows' and macOS's folders.
  - Canvas size (Project settings) waits for drawing.md §15.

## Phase 7 batch 3: scenes and cuts (2026-11-29)

Every scene and cut is the native app's now, not only the one the file had open.

- **The multi-cut model** (`engine/frames/cuts.rs`, `State::cuts`): every scene and cut in
  memory, as the current app's `Timeline` has them (each layer's cels by the painter's layer
  id, the camera, the transition into the next cut, the action and dialogue notes; a scene's
  sound clips and markers). The open cut's tracks are the sheet's, as before; going to
  another cut writes the sheet back into its slot and puts the other cut's cels in the sheet.
  Opening a project gives every drawing of every cut a painter id and keeps it compressed as
  the file has it (only the drawings showing are decoded), so switching moves cels, not
  pixels; the picture follows the next frame as scrubbing does (on the GPU: each layer's
  drawing goes up as for any frame change).
- **The Scene and Cut trays** (`shell/strips.rs`) list every scene and every cut of the open
  scene (each cut with its length in seconds, as the current app's picker), and a New scene /
  New cut option at their end. A right-click on a tray or one of its scenes or cuts opens its
  menu (`shell/scenes_ui.rs`): go to it, Cut settings…, rename, duplicate, a new one after it,
  move earlier / later, delete, and the transition into the next cut. **The Cut window**
  (Cut settings…, the timeline's camera button's ▾ or right-click): its name, its length in
  frames, the transition (Cut, White flash, Dissolve), the camera (Whole canvas, 16:9, 4:3,
  1:1, 2.39:1, 9:16, X · Y · W · H, zoom in / out about its centre), the camera frame shown and
  its safe areas. **The Scene window**: its name.
- **Every edit is an undo step** (`frames/history.rs`): the timeline's step keeps the scenes
  (shared, copied on write: a step costs a pointer) and which cut was open; undoing a step
  made in another cut changes that cut and leaves the open one open, as the current app's
  `putTimeline` does. Going to another cut isn't a step, nor an unsaved change.
- **Save and open** (`files/load.rs`, `files/save.rs`): every scene and cut is written from the
  model (cameras, transitions, notes, sound clips and markers as the file had them unless
  edited); a drawing unchanged since it was read keeps the file's tiles. The open scene and cut
  are kept in `extra` as before.
- **Drawing together** (`together/serve.rs`): the session's timeline is the model now, every
  cut edited for real in any cut; what the session has besides (mouth charts, stages,
  palettes, a clip's own id) still goes round as it came. Joining opens the session's first
  cut.
- **The camera** (`shell/scenes_ui.rs` `overlay`, `shell/canvas.rs` `play_view`): the open
  cut's camera drawn over the canvas (outside it dimmed when the view isn't turned; its frame;
  the safe areas, action 90 % and title 80 %, with the centre's cross), hidden while playing.
  Playing shows only what's inside the camera, fitted to the card (the whole scene: every cut
  through its own camera, the whole canvas for a cut with none).
- **Play the whole scene** (the play options' "The whole scene"; `frames/mod.rs` `play_tick`):
  from the scene's start, cut after cut, the timeline following along; the transitions as the
  current app's `outputFrames` lays them, in place (the scene keeps its length): a white flash
  (the outgoing shot darkened over its last 3 frames, then white over the next's first 3) and
  a dissolve (an eased half second about the cut). A dissolve's held frames are made off the
  window's thread when Play is pressed (`frames/held.rs`: a painter of its own, at most 1280 px
  across, in the order playback needs them; the clock starts once the scene's first frame's
  drawings are in) and shown over the live one on the GPU (the quad shader's second picture, faded: `Quad::second_faded`). The
  sound plays along on the scene's clock (scene frames from 0), as the current app plays the
  scene's clips. The drawings of the next cut go up to the GPU ahead while the cut before
  plays (`gpu::ahead` looks along the scene's frames).
- **Export** (`export/mod.rs`, `export/worker.rs`, `shell/export_ui.rs`): the cut (or its loop
  range), the scene, or everything, each cut through its camera, fitted into the first cut's
  camera's size (scaled by the size chosen; bars round a cut framed another shape, white or
  clear), with the flash and dissolve made as playback makes them, and the sound of every
  scene in turn (`sound::for_export_scenes`). Frames with no camera and no transition go the
  old way (FFmpeg scales a video).
- **Not hidden any more:** New cut, New scene, the camera button (pin and flip stay hidden).
- **Round trip with the real current app** (`apps/native/tests/b3_qa.rs`
  `round_trip_in_every_cut`, `tools/native-qa/b3.py`; the current app built from dev with
  batch 1's QA, `pencilpilot-studio`, on its own headless mutter; evidence in
  `tools/native-qa/evidence/b3/round-trip.json`): a project with three scenes (Opening: Wide,
  Close, Reverse; Chase: A, B; Ending: Last), cameras (16:9, 4:3, 1:1 and none), a flash and
  two dissolves, action and dialogue notes, a sound clip, markers, a static layer and a mark.
  1. The current app opens it and saves it: nothing it had is lost (the project is one it
     writes).
  2. The native app opens it, goes to every cut, paints a stroke on its first Ink drawing and
     holds its last Ink drawing a frame longer, and saves: every scene, cut, camera,
     transition, note, sound clip and file, marker, static layer and mark as it was; the six
     painted drawings changed and no other; each Ink track one frame longer at its end (the
     static layer as long as its cut).
  3. The current app opens the native app's file and saves it: nothing lost.
- **Measured** (release; 3 runs, each started at load average ≤ 2.3; headless mutter at
  1440 × 900, private D-Bus; the 4K project: 20 layers in 6 cuts of 24 frames, every layer a
  drawing on twos, cuts framed whole / 80 % / 4:3 in turn, into the next with a dissolve, a
  flash, a hard cut: `b3_qa::make_wide`; the drawings are small shapes, about 30 tiles each):

  | What | Budget | Measured |
  |---|---|---|
  | Going to another cut, 4K × 20: the sheet swapped and the frame composited (the CPU's path; the GPU shows it as any frame change) | under 100 ms | p50 17.8–18.0, max 18.6–18.7 ms (18 switches a run) |
  | The whole scene playing, 165 Hz: skipped; worst against its time | 0; 3.03 ms | 0 of 301–304; 0.7–1.3 ms |
  | — 60 Hz | 0; 8.33 ms | 0 of 304; 2.4–3.2 ms |
  | — Play to its first frame (the dissolves' held frames made first) | 0.5 s | 247–248 ms |
  | — memory (PSS) while playing | 600 MiB (peak 1 GB) | 439–441 MiB |
  | A scene's export, MP4, 4K × 20, 144 frames through three cameras, 2 dissolves, 2 flashes | 100 ms a 4K frame; peak under 1 GB | 75.6–76.2 ms a frame (10.9–11.0 s); the app's peak 841–880 MiB (FFmpeg's own aside) |
  | — the scenes project at 1080p (36 frames, sound) | 30 ms a 1080p frame | 27.5–28 ms a frame (0.99–1.01 s, the start included); peak 160–196 MiB |
  | A long project open: 4K, 20 layers, 30 cuts, 7 200 drawings; then every cut gone to | 600 MiB (peak 1 GB) | 239 MiB open; 324 MiB after every cut |

  - **Found while measuring, fixed:** playing the whole scene kept every drawing it had shown on
    the GPU up to the compositor's 920 MiB (PSS 1.18 GB on this machine); leaving a cut now lets
    its drawings go there (those the next cut shows stay), and the drawings ahead go up ahead
    round the scene's loop too: 440 MiB. A play started by the check's `PENCILPILOT_PLAY` before
    the project's cuts were known played its first cut only; it starts again once they are.

- **Chosen (owner may change):**
  - Design question 2: the Scene and Cut trays list every scene and cut (a number each, the
    name and length in its tooltip) and end with a New option; everything else about a scene
    or cut is in its right-click menu and the Cut window. A project with dozens of cuts gets a
    long tray.
  - The camera is set with the Cut window's shapes, numbers and zoom (as the current app), not
    dragged on the canvas (design question 10).
  - A duplicated cut (and scene) gets its own copies of the drawings (the current app has no
    duplicate); the copy goes after the original and opens.
  - A cut's length is set in frames: longer holds the cels that reach its end longer (an empty
    cut gets a blank on the active layer); shorter cuts what's past the end.
  - Going to a cut opens it on frame 0, as the current app's pickers do; New cut / New scene
    open the new one; deleting the open cut opens the one after it (else before).
  - The whole scene plays from its start (as the current app), in the play mode chosen (once,
    loop, ping-pong over the scene); the loop range is the cut's only.
  - The camera frame's being shown and the safe areas are the view's (kept for the session, not
    in the project), as the current app keeps them in its own settings.
- **Found by QA, fixed** (QA's `apps/native/tests/b3_cuts_qa.rs`, `tools/native-qa/b3_studio.py`
  and `b3_oracle.mjs`, with the real current app's own fixtures `scenes3` and `long4k`;
  evidence in `tools/native-qa/evidence/b3-fixes/`; 3 runs each at load ≤ 2.4):
  - **Static layers lost their exposures** (data loss): the "one cel per cut" choice is gone.
    A static layer keeps its track as the file has it (a layer made static after it was
    animated keeps every exposure), shows its first drawing all cut long (`Track::drawing_at`,
    as the current app's `staticDrawing`), and a drawing started on it goes in place of its
    first (`setStaticDrawing`). No track is rewritten unless it's edited: a cut that had no
    track for a layer gets none. `static_layers_keep_their_exposures` and
    `edits_in_several_cuts_round_trip` pass (the untouched cuts' tracks and 18 drawings as the
    file had them).
  - **Sound on the wrong scene after a scene action** (New scene before the open one,
    Duplicate scene, the undo of Duplicate or Delete scene): the open scene's clips were put
    back by index after the scenes had moved. Now every scene's clips are kept in the model
    before any scene or cut action and the open scene's are read back from it after; an undo
    puts the step's clips in its own scene. `scenes_keep_their_sound` (9 cases, in memory and
    in the file) and `every_action_undoes_and_redoes` pass.
  - **Play skipped a scene's first frames** (long4k: to frame 7; a dissolve at every cut: to
    frame 19): the dissolves' held frames were made on the window's thread while the clock
    ran. They're made off it now (`frames/held.rs`), and the clock starts once the first
    frame's drawings are in. Play to its first frame 18.8–18.9 ms (long4k) and 23.9–24.4 ms
    (every cut dissolving), first frame 0, none skipped (`play_scene_from_its_first_frame`).
  - **Scaled cameras in scene and everything exports differed** (up to 42 / 165 / 70 levels at
    line edges): each frame is now rendered as small as the current app renders it
    (`floor(1 / scale)`, per cut), its camera's part drawn into `placeCamera`'s rectangle with
    the fractional source and destination it uses, smoothed with a Catmull-Rom cubic on
    premultiplied colour (what WebKit's canvas does for "high" quality), the rectangle's edges
    antialiased; dissolves, darkening and white blended in 8 bits as a canvas does. Against
    the current app's own PNG exports of `scenes3` (`b3_studio.py native-export`): every cut
    0 levels apart; scenes and everything at most **2** (mean under 0.5) in the dissolve and
    flash frames between scaled cuts (11 of 49, 4 of 31, 17 of 105 frames over 1); End's
    scene 0. The last level or two is the canvas's own rounding in the blends, not matched.
  - **A dissolve into a cut with no tracks** showed the cut before's static layers: the
    export merged layers that look the same all through, but a dissolve's second frame
    wasn't counted. It is now; End › Fade → Empty fades to white paper, 0 levels apart.
  - **An odd-width camera's MP4** (Land, 1500.5 px): sides are rounded, then made even by
    rounding down, as `outputSize` (1500, was 1502).
  - **A native host didn't send the scenes' sound files**: the session asks the window for a
    sound it hasn't (`port::Req::Sound`), which answers from the project's file; a joiner gets
    them as from the current app's host (`a_host_sends_its_projects_sound_files`).
  - **Memory:** a duplicated cut's drawings share what the store keeps of the originals (a
    drawing changed since is copied and packed at once): five duplicates of long4k's cuts
    and their undos no longer grow it. Cut and scene actions and their undos let go of what
    the cut left had decoded and give the freed memory back to the system (glibc's
    `malloc_trim`), as the held-frames thread does when it's done. `memory_long4k` (run with
    the app's two allocator arenas, `MALLOC_ARENA_MAX=2`): opened 398–403, every frame of
    every cut 491–514, after the duplicates and undos 417–420 MiB (was 1 485). The whole scene
    playing in the window, long4k: PSS **436–457 MiB** (165 and 60 Hz; was 666–679), every
    cut dissolving 445–467 MiB (was 845–852); 0 skipped, worst against its time 0.9–2.1 ms
    at 165 Hz, 1.7–3.0 ms at 60 Hz.
  - Going to another cut at 4K (QA's `switching_cuts_at_4k`, long4k): median 45, max 56 ms.
- **Chosen (owner may change), from the fixes:** a static layer keeps every exposure and
  shows its first drawing (as the current app); the timeline shows it as one cel all cut long.
- **Not built (said here so it isn't assumed):** dragging the camera on the canvas; camera
  moves (neither app has them); a cut's own frame rate (the project has one); the X-sheet's
  action and dialogue columns (the notes are kept and go round, not edited: animation.md §3);
  markers on the ruler (kept, not shown: §7); copying a scene to another project.
- **Portability:** the model, the trays, the Cut window, the export's framing and transitions
  are plain Rust; the GPU part is a shader parameter (`Quad::second_faded`). The GPU and
  interface crates still check for Windows.
- **Open:**
  - Going to another cut was measured on the CPU's path in the library (the GPU's path is
    measured as whole-scene playback, where each cut change is a frame like any other).

## Phase 7 batch 4: brushes (2026-11-29)

Every brush the current app ships, set up and fed exactly as the current app does it.

- **The brush library** (`shell/engine/brushes`, `build.rs`): the 312 bundled brushes in their
  11 categories, read from `apps/web/static/brushes/manifest.json` at build time and compiled
  in (3 MB of `.myb` text; the binary is 28 MB). Nothing is read or parsed at start: a brush
  is parsed the first time it paints or is drawn as a picture, then kept.
- **The picker** (the Brushes tab, `shell/brushes_ui.rs`): a category menu (Favourites,
  Recent, My brushes, then the eleven), a search over every brush's name and author ("Search
  312 brushes…"), a grid of the brushes, each a stroke drawn with it by the engine as the
  current app's `BrushPreview` draws one (`brushes/preview.rs`: off the window's thread, only
  for the tiles on screen, kept in memory and on disk in the state folder's
  `brush-previews/`), a star for Favourites, a right-click menu (favourite, Duplicate into My
  brushes; mine also Rename… and Delete), Import brushes…. Favourites, the last 12 brushes
  picked and each brush's own size are kept in Settings (`favouriteBrushes`,
  `recentBrushes`, `brushSizes`). The atlas starts over when the pictures fill it
  (`crates/ui`: `Text::start_over`, `Frame::picture_kept`, which doesn't hash a kept
  picture's pixels every pass).
- **Brushes set up as the current app sets them up** (`brushes::setup`: `setSizeScale`,
  `setOpacity`, `setColor`, `setEraser`): the size is the current app's (a multiple of the
  brush's own, `radius = file + log2(size)`), the opacity is `opaque_multiply` (no longer a
  multiplier with linearizing), no steady lines put into the brush's slow tracking. Project
  files keep `brushId`, `size` (the multiple) and `opacity` as the current app keeps them.
  Hair strands paints strands (its built-in texture setting). Drawing together sends and
  receives the same style (one of My brushes goes as the brush it's based on, as
  `sharedBrushId`).
- **Size and handling:** ¼× to Settings' largest (6400 % by default; the current app's
  choices: 100, 200, 400, 606, 1600, 3200, 6400 %) on a log slider shown in pixels (the panel
  and the canvas's pop-up); `[` and `]` (×1.25, two decimals); Ctrl+Alt+drag and
  Alt+right-drag resize (`size × e^(dx/120)`), the outline staying where the drag began. One
  size for every brush unless Settings › Brushes › "Each brush remembers its own size and
  opacity" (the current app's `perBrushSize`, off by default). The opacity slider runs from 5
  to 100 %.
- **The brush's outline** (`shell/canvas.rs` `cursor_quads`): a ring the brush's radius on
  screen (dark outside, light in, a dot at its middle), a crosshair or a dot as Settings says
  (the current app's `cursor`, `cursorWhilePainting`, `crosshairWhenSmall`; a brush under
  3 px on screen shows a dot or crosshair). It's drawn over the interface at the pointer's
  newest position when the frame is drawn, after the late read of the pen's samples, so it
  follows the pen in the same frame; a pointer moving over the canvas with nothing else to
  draw is a frame. The system's arrow is hidden while it shows (`crates/window`
  `set_cursor_hidden`: `wl_pointer.set_cursor` / the tablet tool's with no surface; brought
  back through `wp_cursor_shape_v1`, and never hidden where the compositor hasn't it).
- **Pen feel** (Settings › Pen and canvas): the current app's curve, `pressure^firmness`
  (Light touch 0.55, Normal 1, Heavy hand 1.8, and a 0.3–3 slider), on the pen's pressure
  before anything sees it (a mouse stays at 0.5). Kept as `pressureFirmness`.
- **Steady lines** as the current app's model: the pulled string (`brushes/stabilizer.rs`,
  `stabilizer.ts` ported, worked out in f64 as it is there), one amount per tool (brush,
  eraser; the smudge's is kept for when there's a Smudge tool), 0 by default, the string
  `80 · amount^1.5` screen pixels; the tip catches up at pen-up. Kept as `smoothing`
  (`steadyLines` is gone). The panel's and the pop-up's slider are the current tool's.
- **The Eraser** erases with a brush of its own, picked from the library while the Eraser is
  the tool (the Large hard eraser to start with), set up with `setEraser(true)`.
- **My brushes and imports** (`brushes/mine.rs`, `brushes/import.rs`): kept in the config
  folder in the current app's shape (`my-brushes.json`: id, name, base, tweaks, source;
  pictures in `brush-textures/` as grey PNGs; `brush-texture-settings.json`), the current
  app's `applyTweaks` / `tweaksOf` ported. Import brushes… reads `.myb`, `.abr` (versions
  1, 2, 6–10: sampled tips, PackBits), `.brush` / `.brushset` (zip, Shape and Grain
  pictures), PNG / JPEG / WebP (a picture tip), up to 40 brushes a file, off the window's
  thread, as `brush-import.ts` does; each becomes one of My brushes with its picture tip and
  grain, the first is picked. Textured brushes paint through the engine's `set_texture` /
  `set_dab_style` (`brushes::style`, the current app's `styleStrokes`).
- **Pixels against the current app** (`apps/native/tests/b4_brushes.rs`
  `every_brush_paints_as_in_the_current_app`; the reference from
  `tools/native-qa/b4_brushes.mjs`: the engine's WebAssembly build that the current app
  loads, fed by the current app's own `stabilizer.ts` and `pressure.ts`, each brush on a
  fresh instance): a coral base stroke, then each brush's scripted stroke over it, in three
  cases: plain (size 1×, opacity 100 %), tuned (2.5×, 60 %, steady lines 50 %, Light touch)
  and as the Eraser (1.5×). Evidence: `tools/native-qa/evidence/b4/pixels.json`.

  | Case | The native app's path = the engine's native build | Within ±1 of the current app (identical) | Where the engine's two builds agree: worst |
  |---|---|---|---|
  | plain | 312 of 312 | 299 (202) | 1 level |
  | tuned | 312 of 312 | 297 (58) | 1 level |
  | eraser | 312 of 312 | 304 (253) | 1 level |

  The brushes outside ±1 (13 in the plain case: Fur, DNA brush, WateryFlatbrush, the Tanda
  oils, Aotz oil brush, fur, fur 2, hatch mesh, surface sketch 2, Dirty's crosshatch blender
  and nervous crosshatch) differ between the engine's **own two builds**, not the native
  app's path: the same Rust, compiled natively and to WebAssembly, rounds `exp`, `pow`,
  `sin`… differently in the last bit (WebAssembly's maths library is its own, natively the
  system's), and brushes with random, direction, speed or smudging inputs carry that along
  the stroke. Matching them would need the engine (hokusai) to do its maths the same way on
  both (e.g. the `libm` crate everywhere): a change to the shared engine, left for the
  owner (it would change what every platform's current app paints too).
- **Found:** the engine's colour sampling for smudging (`hokusai::brushmodes::c_rand`) draws
  from a per-thread random sequence that's never reset between strokes, so a smudging
  brush's stroke depends on every smudge stroke before it in the session, in both apps (the
  test runs each brush on a thread / instance of its own). And the native app had "pressure
  changes opacity" off by default (every brush's own opacity dynamics dropped); it's on now,
  as the current app paints.
- **Heavy brushes** (`measure_every_brush_at_4k`: the baseline's 4K × 20 layers project,
  every bundled brush at its own size, a 0.6 s stroke across 2 400 px with the pen's
  samples 2 ms apart, the engine's work for each display frame's samples and the GPU
  compositor's picture; release, three runs at load ≤ 3; all rows in
  `evidence/b4/brush-work-*.json`): the median brush's frame costs 0.35 ms at 165 Hz
  (0.7 at 60), 9 in 10 under 1.7 ms (4.3); its stroke's end 0.13 ms (9 in 10 under 0.5). In the window
  (`tools/native-qa/b4_window.py`, headless mutter, 3 runs, the pointer every 2 ms):

  | Brush | Engine work per frame p99, 165 / 60 Hz (ms) | Pen to screen p99 in the window, 165 Hz (budget 10.06) | 60 Hz (budget 20.67) |
  |---|---|---|---|
  | 2B pencil | 0.3 / 0.3 | 10.0–10.3 (dev before this batch: 9.1–10.3) | 21.7–22.2 (dev: 20.0–21.3; in Animate 20.1–20.2) |
  | Clean-up pen | 0.3 / 0.4 | 10.2–10.3 | 20.9–22.0 |
  | Airbrush press (`kaerhon-v1-airbruch-press-a`) | 2.3 / 11.3 | 10.2–10.5 | 21.9–22.4 |
  | Coarse bulk (`classic-coarse-bulk-1`) | 3.0 / 4.8 | 12.1–12.3 | 22.7–22.9 |
  | WateryFlatbrush | 3.3 / 4.9 | 12.4–12.5 | 22.5–22.8 |
  | Concept brush (`aotz-010-paint`) | 6.5 / 18.3 | 12.4–12.5 | 22.0–23.0 |
  | Fur (`experimental-fur`) | 7.9 / 17.7 | 70–138 (5–7 missed) | 352–909 |

  **Over budget** (engine work alone more than the frame can take; slowest first, p99 ms a
  frame at 165 / 60 Hz, three runs): Oil brush 961–1 876 / 2 976–3 018 (its stroke's end
  6–61 ms), Surface sketch 65 / 105, Wet line 16 / 29, Dirty knife 14 / 29, Water diffuser 12 / 36, Gouache 12 / 27,
  Blocky eraser 9 / 21, Fur 8 / 18, Concept brush 6.5 / 18, Surface sketch 2, Meadow, Sparse
  hatching, Grainy blender, Concept eraser, WateryFlatbrush, Broad surface (3.2–5.7 / 5–16);
  every brush whose frame work passes about 1 ms at 165 Hz adds to pen to screen. Where the
  time goes (the Oil brush, profiled): 66 % the engine's pigment blending
  (`hokusai_core::brushmodes::blend_normal_and_eraser_paint`: a spectral conversion and 20
  `pow`s per pixel), 17 % its stroke, 9 % its dab masks. These brushes grow with speed
  (`speed1`/`speed2` inputs: the Oil brush's dabs reach ~200 px at a fast stroke at 4K), so
  the cost is per pixel per dab. **Not made to fit in this batch:** the work is in the shared
  engine (`hokusai`, outside `crates/brush`) and making it fit without changing a pixel needs
  either its pigment blend spread over the tiles a dab touches (every core; same output) or
  painting off the window's thread with the stroke shown as it lands; both are larger than
  this batch. The pencil itself is at its budget's edge on this project (as before this
  batch: dev measured the same way 9.1–10.3 / 20.0–21.3; the Draw workspace, with the
  Brushes tab showing, costs about 1 ms more at 60 Hz than Animate in this run's noise).
- **Heavy brushes, made faster without changing a pixel (2026-11-30):** the engine core is now
  PencilPilot's copy of the published `hokusai-core` 0.3.0 (`third_party/hokusai-core`, through
  `[patch.crates-io]`; its `PENCILPILOT.md` lists every change): a blend memo in the pigment
  blends; a dab's tiles masked and blended side by side on every core; a round dab's mask only
  within its circle; the legacy colour sampler summed tile by tile in parallel; the pigment
  colour sampler (the Oil brush's main cost: libmypaint draws a random number for every pixel
  of a ~340 px sample) swept tile by tile in parallel from jumped-to places in the same
  Park–Miller sequence. Every bundled brush paints exactly what the published crate paints
  (`crates/brush/tests/engine_pixels.rs`, fingerprints from the published crate; the
  WebAssembly build, single-threaded, shares the non-parallel speed-ups). A fast stroke on a
  4K canvas, p99 ms of a 165 Hz frame's samples (`crates/brush/examples/heavy_brushes.rs`,
  3 runs, load ≤ 6):

  | Brush | Before | After |
  |---|---|---|
  | Oil brush | 405 | 20–27 |
  | Surface sketch | 25 | 4–5 |
  | Wet line | 15 | 3–4 |
  | Dirty knife | 17 | 9–10 |
  | Water diffuser | 11–14 | 7–8 |
  | Fur | 7 | 3–5 |
  | Gouache | 12 | 12–15 |

  **Why the Oil brush is still over a 165 Hz frame:** its dabs are spaced by its small base
  radius (5.88 a radius of ~5.5 px) but grow with speed to ~340 px, so a fast stroke lays a
  ~360 000-pixel dab, and samples as many pixels, about every pixel the pen moves — what its
  author made, and what the current app does too (single-threaded: 405 ms). Matching it
  exactly costs the work of those pixels; the next step, if wanted, is painting off the
  window's thread with the stroke shown as it lands.
- **Screenshots** (`--render brushes`, `brushes-paint`, `brushes-search`,
  `brushes-favourites`, `settings-pen`, `settings-brushes`; the brushes' pictures are waited
  for), in `tools/native-qa/evidence/b4/`.
- **Licences checked:** every bundled brush (312): the MyPaint brush pack v2.0.2 (196, CC0-1.0
  per its `Licenses.dep5`, as `docs/planning/LICENSING.md` records), Aotz (43: each file's
  notes say "License: CC0 / Public domain"), Dirty (49: its readme's CC0 waiver; the notes of
  every file say CC0), Concept Design (16: its brush settings CC0 by its readme's exception,
  the notes say so; its CC-BY previews aren't used — pictures are drawn by the engine), and
  PencilPilot's own 8. About's credits now name the packs and their artists (a test checks
  every bundled brush's author is credited). No picture texture is bundled (the current
  app's paper and tip pictures, some CC-BY 3.0, wait for the brush editor).
- **Portability:** the library, picker, imports, stabilizer and settings are plain Rust;
  hiding the arrow is in `crates/window` (Wayland). The GPU and interface crates check for
  Windows.
- **Chosen (owner may change):**
  - The picker lives in the side panel's Brushes tab (3 columns at its width), Pen feel in
    Settings › Pen and canvas (the current app shows it under the picker), the cursor, largest
    size and per-brush size in a new Settings › Brushes section.
  - Design question 7: steady lines are per tool, as the current app (brush, eraser), and the
    current app's pulled string replaces the native slow tracking; 0 % to start, as the
    current app.
  - Design question 8: the slider covers the whole range (¼× to 6400 %), on a log scale, shown
    in pixels, as the current app.
  - Design question 15: the Eraser keeps a brush of its own from the library (any brush,
    erasing); picking an Erasers-category brush with the Brush paints with it, as the current
    app does.
  - One size for every brush unless Settings says each keeps its own (the current app's
    default; the native app kept one per brush before).
  - "Pressure changes opacity" is on for the Brush and the Eraser (it was off).
  - My brushes' menu has no "Edit brush…" or "Export brush…" (no editor yet); Duplicate makes
    one of My brushes from any brush.
- **The opacity slider, changed in both apps (the owner's decision, 2026-11-30):** it used to
  set a brush's `opaque_multiply` base, which most bundled brushes' pressure curves add to (the
  liner: +1 from 1.5 % pressure up), so above the lightest touch it barely changed anything.
  Now `brush::set_opacity` (shared: the native app's `setup` and the WebAssembly
  `PaintBrush.setOpacity`) puts `opaque_multiply`'s base at 1 — what the slider at 100 % always
  gave, so **100 % paints exactly as before** (checked for every brush that repeats itself) —
  and scales the brush's own `opaque` (its base and every input curve) by the slider. Measured
  over the 257 bundled brushes that paint (`crates/brush/tests/opacity.rs`): at 40 % the
  typical brush paints 44 % as dark (p10 19 %, p90 85 %); brushes whose dabs overlap most (the
  liner) stay darker, because overlapping dabs build up. Exactly 40 % for every brush needs the
  stroke painted whole and then laid down at the slider's opacity (a stroke buffer in the
  shared engine): open.
- **QA gate (2026-11-30, `native/b4-qa-work`):** passed:
  - the library, search, favourites, sizes, pen feel and steady lines;
  - imports: 39 files in every format;
  - startup;
  - the new engine against the published crate (312 of 312 identical);
  - the parallel path against the serial one (120 pictures byte-identical).

  Found:
  - **Heavy brushes in the window: delay steady, but over budget.** At a quiet load (4),
    Surface sketch at 165 Hz with QA's test stroke (about 5,000 px a second, which makes its
    dabs huge) gives pen to screen p99 74.5 ms, level over the stroke (60 / 75 / 65 ms by
    third). Of a slow frame's time, the engine's dabs take 17–36 ms; the GPU takes under
    1 ms and the interface pass 0.3 ms. The 1.8 s growth first measured came from builds
    competing for the cores the engine's dab work is split over (load 3–16).
  - **Merging queued moves was tried and taken out.** A merged move is a longer, faster
    segment, and these brushes' dabs grow with speed: one could cost seconds, and strokes came
    out about 12 % fatter and overshot the path. Open: making heavy brushes cheaper at speed
    without changing their pixels.
  - **A tap paints a dot.** The current app paints nothing for 298 of 312 brushes, because a
    brush lays down nothing without moving. Kept on purpose: a tap that leaves a mark is what
    people expect of a pen.
  - **The default pencil at 165 Hz, 4K × 20 layers:** p99 9.9 ms against 10.06 (one run of
    three at 12.5 ms).
  - **Missing settings:** `defaultBrush` (the brush a new canvas starts with) and
    `brushFollowsZoom`.
  - **Harmless differences:** the native search also covers My brushes, and there's a Recent
    tab.
- **Not built (left for later):** the brush editor (`BrushCreator.svelte`: shape, stroke,
  pressure and colour settings, the test pad, textures and strands; `mine::apply_tweaks` and
  `tweaks_of` are ready for it), the bundled picture textures and the drawn grains
  (`brush-textures.ts`) that its texture picker needs, Export brush…, the Smudge tool's own
  steady lines in the interface, "the brush keeps its size on screen when zooming", heavy
  brushes within budget (above), the engine's maths matched across its builds (above).

## Phase 7 batch 5: the timeline and production stages (2026-11-29)

Batch 5 brings the timeline's frame tools, the onion skin, the light table, markers, the
exposure sheet and production stages to the current app's behaviour. Each piece is ported
from the current app's own code (`frametools.ts`, `stages.ts`, the timeline panel) and tested
against the current app's own test cases where it has them.

- **Frames:**
  - **Picking frames.** Shift+click picks a range of frames on a layer, drawn in coral; Esc
    lets go of it.
  - **Frame tools.** Copy, paste, duplicate, reverse and cycle work on the range (cycle has
    ×1–×3 and back-and-forth). Paste goes in before the playhead's frame, as in the current
    app, and reuses the same drawings. Duplicate makes new copies.
  - **Shortcuts.** Alt+C, Alt+V, Shift+D, and Shift+K (which cycles a drawing's mark).
  - **Dragging cels.** A cel's right edge is dragged to change its hold (1–999) as you drag.
    A cel dragged by its body is dropped before or after the exposure it reaches. Dragging
    along the frame numbers scrubs. Each drag is one undo step.
  - **Flipping.** Hold R to flip through the drawings around this one at 8 a second
    (Shift+R: keys and breakdowns only).
- **Onion skin:**
  - 0–5 drawings before and after, its strength and colours;
  - the active layer or every visible layer;
  - keys and breakdowns only;
  - kept in Settings (`onion`), with the current app's keys and defaults.
- **Light table:** frames pinned from the ruler's menu show their drawings in blue
  (`#3d6bff`) under everything, even with the onion skin off. Pins belong to the open cut, as
  in the current app.
- **Sync markers:**
  - Shift+M on the scene's frame (while playing, only added);
  - shown on the ruler with their labels;
  - the ruler's menu adds or removes one and goes to them;
  - each an undo step.
- **Exposure sheet:** Animate's Sheet tab reads the cut down the page:
  - columns for action, dialogue and each layer;
  - a drawing's number where it starts, a line while it's held, × for an empty cel;
  - typing a number sets the key (the next free number makes a new drawing), and X or Delete
    empties a cel;
  - notes are written at the foot.
- **Production stages:** the owner's design applies (one canvas; a stage view is a view
  only):
  - **A stage per layer.** Set from the layer's menu. "Sort layers into stages" guesses them
    from the names, with the same answers as the current app's tests.
  - **Kept and shared.** Stages are saved as `layerStages`, can be undone, and are shared
    while drawing together.
  - **Viewing by stage.** The timeline's Stage menu shows All, a preset, or picked stages,
    through the painter's view filter. That covers the canvas, playback (the GPU's
    `composite_layers`) and the onion skin. Layers with no stage always show, and a shown
    clipped layer brings in its base. A new layer made in a one-stage view goes in that
    stage, and the active layer moves into the view.
  - **The stage light table.** A stage the view leaves out can be shown faintly under it, in
    non-photo blue (25–100 %). It reuses the onion skin's tinted pass, and is never exported.
  - **New layer from this.** It makes a layer in the next stage, right above, named as the
    current app names it. Its drawings are new and empty, timed as the source's in every
    cut.
  - **Export by stage.** Every layer, Final, what the view shows, or each stage as its own
    file (`x_Rough.png`), one after another.
- **QA gate (2026-11-30, `native/b5-qa-work`):** the current app's own `frametools.ts`,
  `timeline.ts`, `stages.ts`, `onion.ts` and `exporting.ts` were run on about 3000 cases
  each, against the native functions (`b5_oracle_qa`), and the engine was driven as the
  window drives it (`b5_engine_qa`). Native saves were opened and saved again by the real
  current app. The undo steps, round trips, flip, markers, sheet, stage views and the
  4K timings pass; scrubbing's CPU work stays under 0.3 ms p99 with every view and onion
  setting. Fixed from what it found:
  - "Each stage" exports keep the layers with no stage.
  - The onion skin counts a drawing seen again, takes layers bottom first, and takes the
    view's layers whatever their eyes.
  - `guess_stage` matches the current app's patterns with JavaScript's word boundaries
    (`_` is part of a word; "Tie" is a tie-down).
  - A cel dragged leaves no empty cel at the end.
  - Pins go on any scene or cut change.
  - New layer from this offers each later stage, guesses an unstaged layer's stage from
    its name, and switches a view that would hide the new layer to its stage.
  - The onion settings are cleaned field by field; X, Delete and Backspace empty a sheet
    cel and move on (and "0" empties it); a custom view starts from what the view shows.

  Differences kept (notes for later): frame tools on the active layer only (the current
  app has "every layer" too); marks per cel rather than per drawing; a flip ends on R
  only; the stage light table's choices (stages left out, four opacities, always tinted).
- **Not built (left for later):**
  - **Remembering the views.** The stage view and the light table are not yet kept with the
    project; the current app keeps them in the project's settings.
  - **Boil settings.** Variants, step and amount: native boils with fixed values.
  - **Marker labels.** They can't be edited yet.
  - **Pins while drawing together.** Native pins are this app's own; the current app's are
    as well.
