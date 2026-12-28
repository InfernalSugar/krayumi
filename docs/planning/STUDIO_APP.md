# The Krayumi app: plan and milestones

A drawing and frame-by-frame animation app with the website's look and feel. Decisions:
[ADR-0010](adr/0010-studio-app.md) (app, platform, file format).

Each `##` heading below is a GitHub milestone (`S0`–`S11`). Each bullet is an issue titled
`Sx-Tyy — …`. Labels: `app` (shell, files, platform), `anim` (animation core),
`brush` (engine), `design`, `infra`, `legal`.

---

## The idea in one page

**What you do in it:** draw (everything the website's studio does, natively and faster), and
animate: scenes, cuts, a timeline / exposure sheet, onion skin, light table, playback with
sound, and export to MP4, GIF or a PNG sequence.

---

## Architecture

```
apps/studio            Tauri 2 shell + SvelteKit (static SPA): the app
apps/web               the website (unchanged in purpose)
packages/ui            design tokens + Fun components (moved from apps/web)
packages/paint         PaintCanvas, panels, tool UIs (moved from apps/web)
crates/brush           the engine (pure Rust, native); crates/brush-wasm = its browser bindings
crates/anim            frame store, timeline, onion skin, playback cache, export
crates/grader          reused: stroke checks in Coach mode, style / on-model checks
```

- **Frame store:** sparse 64×64 tiles per drawing. Identical tiles are shared through content
  hashes, so held frames and copies cost almost nothing. Frames near the playhead stay in
  memory; the rest are compressed to disk. Line art touches about 5–20% of tiles, so a 1080p
  drawing is ≈0.4–1.6 MB instead of 8 MB.
- **Playback:** flattened frames are cached as GPU textures at view size. The rate is fixed
  (24 fps, timed on 1s / 2s / 3s) and sound is synced.
- **Export:** native ffmpeg in the app (MP4/H.264, ProRes 4444 with alpha, WebM), plus GIF,
  APNG and PNG sequences. On the web build: WebCodecs.
---

## S0 — Foundations (≈2 weeks)
- **S0-T01** ADR-0010 accepted; the name and platforms order decided `infra`
  ✅ Accepted: the name is Krayumi, desktop first.
- **S0-T02** Split the engine: `crates/brush` (pure Rust) + `crates/brush-wasm` (bindings); native build and tests `brush` `infra`
  ✅ `crates/brush` (`krayumi-brush`, lib `brush`) holds the engine and its tests; `crates/brush-wasm` is only the wasm-bindgen bindings. The web package is unchanged.
- **S0-T03** Move the design system and studio components into `packages/ui` and `packages/paint`; the website keeps passing every test `design` `infra`
  ✅ `@krayumi/ui` (theme, Button, Logo, Tile) and `@krayumi/paint` (the whole studio, plus the tracing and grayscale helpers it used from the site). The site imports them; root lint / check / test cover both packages.
- **S0-T04** Tauri 2 spike: the studio running natively on Windows, macOS and Linux, plus an iPad and Android build `app` `infra`
  🟡 `apps/studio`: Tauri 2 + SvelteKit (single-page) with the shared studio; runs and packages on Linux (`.deb`, 4.2 MB). Windows / macOS builds come with CI (S0-T06); iPad / Android builds need Xcode and the Android SDK.
- **S0-T05** Native pen input spike: pressure, tilt and barrel button, latency budget (<16 ms), palm rejection on tablets `app`
  🟡 The app's **Pen test** page measures pressure levels, tilt, twist, buttons, sample rate (with coalesced events) and event delay; results per system to be recorded here.
- **S0-T06** CI for the app: build matrix, Rust + UI tests, nightly artifacts `infra`
  ✅ `.github/workflows/app.yml`: the shell's fmt / clippy / tests, then installers on Linux (deb, rpm, AppImage), Windows (msi, exe) and macOS (dmg) for every app change, nightly and on demand; the app's UI is linted and type-checked by the main CI.

## S1 — The app shell, same UI (≈3 weeks)
- **S1-T01** Studio layout in the app: the same top bar, tool rail, options bar, dock and themes as the website `app` `design`
  ✅ The app's studio is the website's: every tool's options (fill, gradient, transform / distort / warp, liquify, selections, smudge, pen path, measure, lasso fill), Guides (grid, perspective, ruler, symmetry), QuickShape, Adjust (colour, curves, levels, gradient map, adjustment layers), the quick menu, paste / import, Timelapse. The tool options and Adjust live once in `@krayumi/paint` (`ToolOptionsBar`, `tool-options.svelte.ts`) for both. Tooltips show the keys chosen in Settings; more actions can have keys (gradient, adjust, copy / cut, selection, view). One theme, as on the website.
  ✅ Smoothing as a pulled string (Photoshop's Smoothing, Procreate's StreamLine): the tip trails the pointer, pressure too, and catches up where the pen lifts; the brush, eraser and smudge each keep their own amount. Drawing assist is per layer (Layers, or Assist in Guides; kept in the project): strokes snap across / down on a square grid, to the three isometric axes, and to the perspective lines.
  ✅ More from Photoshop and Procreate: selections grow / shrink, Select colour (the current colour, this layer or all layers) and Select contents (Ctrl/⌘+click a layer's picture; Shift adds, Alt takes away); the **Clone** tool (J: Alt+click the source, aligned or not, this layer or all layers, **Heal** matches the copy to the mean colour around where it lands; an engine stroke, so undo, selection and locks work as for any stroke); ColorDrop fills the selection when dropped inside it and can **Continue filling** with taps.
  ✅ Filters in the Adjust panel (sharpen, motion blur, noise, halftone, chromatic aberration, bloom, glitch; the engine's `filters.rs`, previewed live, one undo step, selection and alpha lock respected) and layer styles in the layer options (stroke / outline outside, inside or centred, drop shadow, outer glow; the engine's `style.rs`): editable any time, drawn wherever the layer shows (canvas, frames, exports), baked in by merging and in PSD files, kept in `.ppstudio` (a layer's `style`) and shared when drawing together. The styled pixels are kept per layer and redrawn only around what changed.
  ✅ **Text tool** (T, Procreate's Add Text / Photoshop's Type tool): click to place a text, type, and it shows live on a new **text layer** (font, size, colour, bold / italic, alignment, line and letter spacing, wrap width, turn; drag the box to move it); Done keeps it as one undo step. A text layer opens again with the tool (or its T in Layers). Painting on one asks to rasterize it first; other changes (transform, filters) rasterize it, undo brings the text back. The text is kept on the layer (engine prop, saved as `text` in the manifest); fonts are the generic families, installed system fonts and imported font files (kept in the project under `fonts/`). Text layers are ordinary layers on the timeline (editing changes the drawing on the current frame); in Draw together others see the pixels but can't change the text.
- **S1-T02** Home: a project browser with thumbnails, recent files, templates (canvas sizes, frame rates) `app` `design`
  ✅ Home is the first screen: New (HD, 4K, square, vertical, storyboard, A4 illustration, custom size and fps), Recent (thumbnails, size, layers, when; missing files marked, remove from list), Open…, and unsaved work to recover. Saves and opens add to Recent. The studio opens from here and its back button asks before losing changes.
- **S1-T03** `.ppstudio` format v1 (zip: manifest, tiles, strokes, references, provenance) + a format spec doc `app` `anim`
  ✅ `crates/ppstudio` reads and writes it (spec: `crates/ppstudio/FORMAT.md`): 64×64 tiles, empty ones skipped, repeats stored once (a 1080p line drawing is under 64 KB); timeline-shaped for S2. The app saves (Ctrl+S / Ctrl+Shift+S) and opens (Ctrl+O) with native dialogs.
- **S1-T04** Autosave, crash recovery, version history (snapshots), native open / save / export dialogs `app`
  ✅ Unsaved work is copied to the app's data folder every 20 s and offered back at the next start (Recover / Discard / Decide later); each save keeps the replaced file as a version (last 20, Versions menu); closing or opening over unsaved work asks first; Export → PNG or layered PSD.
- **S1-T05** The native engine behind PaintCanvas (same API as WASM), with multi-threaded compositing `brush` `app`
  ✅ Re-scoped by measurement (ADR-0012): live painting stays in the window (0.1 ms a sample for pencils and inks); the native engine composites on every core (whole-canvas recomposite 149 → 23 ms, 8× the window) for playback, export and thumbnails in S2/S3. Benchmarks: `cargo run --release -p krayumi-brush --example bench`, the app's `/dev/bench`, `PP_BENCH=1`.
- **S1-T06** Settings: keyboard shortcuts editor, pen curve, tablet gestures, storage location `app`
  ✅ A Settings screen (from home and the studio): every shortcut can be changed (a taken key swaps), pen pressure on / off and the pressure curve, what one finger does and the tap gestures, the projects folder (dialogs start there), how often unsaved work is copied, and how many versions are kept. Kept in the app's data folder.
  ✅ Preferences (each group its own component in `apps/studio/src/lib/settings/`): size of everything, accent colour, left-handed layout, tooltips, the colour around the canvas and the see-through checkerboard; the brush cursor (outline, crosshair or dot; hidden while painting; a crosshair when tiny); the brush keeping its size on screen when zooming, the largest brush size, size and opacity per brush; zoom towards the pointer, the wheel zooming or scrolling, zoom speed, smooth zoom, rulers, units (px / cm / in at a chosen ppi, for rulers, new canvas sizes and measuring); how strongly the area outside a selection is shaded and still or marching ants; grid size and colour, the perspective guide colour, the onion skin's counts and colours (moved into the settings), new projects' size, frame rate and brush; undo steps (the engine's limit is now set from here), a memory limit for frames that's never passed (the frame store makes room before tiles come in and spills to disk; the window keeps only the drawings that fit in a quarter of it) and where frames past it go; the animation export's starting format and video quality, credits written into exports (PNG text, video metadata), exports tagged sRGB; reopening the last project, how many recent ones show; switching off "Save before…?" (a recovery copy is kept instead) and the brush-delete question, and the scrubbing sound. No graphics-card switch (painting runs on the processor) and no Display P3 (the engine is sRGB).

## S2 — Animation core (≈4–5 weeks)
- **S2-T01** `crates/anim` frame store: sparse tiles, hash dedup, memory / disk tiers, tests at 1080p and 4K `anim`
  ✅ `crates/anim`: every drawing as 64×64 tiles, each kept once (held frames and copies cost nothing), in memory up to a budget (1 GB in the app) and on disk past it, oldest first; tested on 1080p and 4K cuts (40 4K frames under a 4 MB budget come back exactly). The app keeps it in its Rust side: the window's engine holds the drawings showing plus a few recent ones and fetches the rest when their frames show; undo brings back the drawing it changes first. Saving makes the file from the store (tiles go in by hash, no pixels cross from the window); opening fills it.
- **S2-T02** Timeline: scenes → cuts → layers × frames; exposures (1s / 2s / 3s), hold, insert, delete, drag `anim` `app`
  ✅ A timeline under the canvas: scenes and cuts, a row per layer with its exposures. New drawing, hold on 1s / 2s / 3s or ±1, a whole layer on ones / twos / threes, insert / delete frames, remove a drawing; drag a drawing to move it or its edge to hold it longer; `,` / `.` step frames, `N` new drawing. Drawing on an empty cel starts a drawing there. The engine keeps every drawing and swaps them when the frame changes (nothing copied); undo steps remember their drawing, and undoing one from another frame goes to that frame first. Saved in `.ppstudio` (`timeline.scenes`, FORMAT.md). (Resizing the canvas of an animation is still to come.)
- **S2-T03** Exposure-sheet view (X-sheet) alongside the timeline, with dialogue and action columns `anim` `design`
  ✅ An "X‑sheet" dock tab beside the timeline: the cut read down the page, a row per frame (a heavy line every second, a lighter one every half), with Action and Dialogue columns and a column per layer (top layer first). Drawing numbers are written where a drawing starts, a line runs down while it's held, × is an empty cel, S a static layer. You write on it like a paper sheet: pick a cell, type a drawing number (Enter / ↓ goes down; the next number makes a new drawing), X or Delete for an empty cel, arrow keys to move; type straight into Action and Dialogue. Notes move with inserted and deleted frames and are kept in the file (a cut's `action` / `dialogue`). Fixed on the way: the canvas wrote an old drawing back onto the timeline if a layer was picked before a frame change had shown.
- **S2-T04** Onion skin (red before, green after, how many, opacity, tint) and a light table to pin any frames `anim`
  ✅ Onion skin (O): the drawings before in red and after in green, counted in drawings (a held drawing is one step), 0–5 each way, fading with distance; opacity, both colours, and this layer or all layers. Light table: pin any frames (Shift+O, "Pin frame") to show them in blue while drawing others. The engine tints and blends them into one picture over the canvas (multiplied, so it never hides your lines); hidden while playing.
- **S2-T05** Playback: fixed fps, loop a range, ping-pong, scrub, frame-step keys, playback cache `anim`
  ✅ Play / stop (Shift+Space, Esc stops), 6–60 fps, once / loop / ping-pong, a loop range (In / Out, Alt+I / Alt+O), scrubbing along the frame numbers, `,` / `.` frame steps. Frames are rendered once each, small (at most 960 px wide), by the engine without touching the canvas, and kept by what's on them, so playing again is instant and only changed frames render again (24 frames at 1080p get ready in about 0.4 s in the window).
- **S2-T06** Cel layers (one drawing per exposure) vs static layers (backgrounds, overlays), and per-cut camera frame (safe areas) `anim`
  ✅ Each timeline row has a C / S switch: a static layer (a background, an overlay) shows its first drawing in the cut on every frame, draws as one bar across the cut, doesn't make the cut longer, and is left alone by insert / delete frame, timing and the onion skin. Its other drawings are kept, so making it a cel layer again animates it as before. Each cut has a camera (whole canvas, 16:9, 4:3, 1:1, 2.39:1, 9:16, exact numbers, zoom in / out; a new cut starts with the last one's): outside it is dimmed on the canvas, safe areas (action 90%, title 80%) can be shown, and playback shows only what's inside. Both are kept in the file (`staticLayers`, a cut's `camera`; FORMAT.md).
- **S2-T07** Frame tools: copy / paste / duplicate / reverse frames, cycles, "boil" (redraw-looking jitter on held frames) `anim`
  ✅ "Frames ▾" in the timeline, on the frames chosen with Shift+click (or the drawing on this frame), for this layer or all layers: copy / paste (Alt+C / Alt+V: the same drawings, as on an exposure sheet), duplicate (Shift+D: new drawings to change), reverse, cycle ×N (a loop or back and forth, holds kept) and boil (2–4 drawings, on ones / twos / threes, subtle to strong). A boil is the engine redrawing a copy of the drawing through a smooth ~1 px wobble (scaled to the canvas), so a held drawing breathes without moving; the defaults (3 drawings on twos, light) follow the house style of 12 changes a second and restrained motion. Ranges can start or end mid-hold. A drawing exposed again keeps its number in the timeline.

## S3 — Sound and export (≈2–3 weeks)
- **S3-T01** Audio track: import, waveform, scrub audio, sync markers `anim`
  ✅ "+ Sound" in the timeline adds sound files (WAV, MP3, OGG, M4A, FLAC: what the webview decodes) starting on the current frame. Clips belong to the scene (its cuts play one after another, so music runs under several cuts): each shows as a row with its waveform for the frames of this cut, slides along by dragging, mutes, and comes out. Playback plays them in step (a ping-pong's way back is silent); stepping or scrubbing plays a short snippet at the frame, to find a word or a beat by ear. Markers (Shift+M, or the Marker button; tapping Shift+M while playing adds one on the beat) show on the frame numbers and in a list with labels. Video exports carry the mixed sound of the same frames (AAC in MP4, PCM in ProRes, Opus in WebM). Sound files are kept in the project as imported (`audio/<hash>.<ext>`), with the clips and markers in each scene (FORMAT.md).
- **S3-T02** Lip-sync: Rhubarb → mouth shapes on the X-sheet, linked to your drawn mouth chart `anim`
  ✅ A mouth button on each sound row opens Lip-sync: pick the mouth layer and say which of its drawings is each mouth shape (A–F, and G, H, X if drawn; "Fill in order" matches drawings A, B, C… as drawn, with thumbnails of each). Rhubarb Lip Sync (MIT) listens to that clip's frames in the cut — English (it hears words, helped by the line typed in, which starts from the X-sheet's dialogue) or any other language (it hears sounds) — and the mouths go onto the layer, on twos by default (ones and threes too, and 0–2 frames of lead), never losing a closed mouth (M B P) to the twos; a shape with no drawing gets the nearest one. The cut can grow to hold the whole line. The chart is kept in the file (`mouthCharts`), with drawings no frame shows. **Rhubarb is bundled** like ffmpeg: `scripts/fetch-rhubarb.mjs` fetches 1.14.0 per platform (SHA-256 pinned) into the app's resources with its speech models (~90 MB); CI runs it on a made-up recording. Its macOS build is Intel-only, so Apple silicon Macs need Rosetta (the app says so).
- **S3-T03** Export: MP4, ProRes 4444 (alpha), WebM, GIF, transparent GIF, APNG, PNG sequence; range, scale and fps options `anim` `app`
  ✅ Export → Animation…: MP4 (H.264), ProRes 4444, WebM (VP9), GIF, animated PNG and a PNG sequence, for this cut, the loop range, the scene or everything, at 100 / 75 / 50 / 25% of the cut's camera and the project's or another frame rate (frames follow time), with or without the paper (transparency for everything but MP4), looping or once. The window renders each distinct frame once (a drawing on twos crosses once, held for 2) and the app's Rust side writes the file (`src-tauri/src/export.rs`): PNG / GIF / APNG itself, video by piping frames into ffmpeg. Transparent frames come from the engine compositing over white and over black. Cuts framed at another shape are fitted with bars. **ffmpeg is bundled** in the installers (a GPL v3 build, so MP4 has H.264): `scripts/fetch-ffmpeg.mjs` fetches a pinned build per platform (BtbN for Linux and Windows, Martin Riedl's for macOS) and checks its SHA-256; it ships as `krayumi-ffmpeg` next to the app with `ffmpeg/NOTICE.md` and the GPL text. An installed ffmpeg (or `KRAYUMI_FFMPEG`) is used when running from source.
- **S3-T04** Per-frame PSD and layered PNG export; import of image sequences and video frames for rotoscoping `anim` `app`
  ✅ Export → Animation… has two more formats: **PSD per frame** (a layered Photoshop file for each frame, groups kept, cropped to the cut's camera and scaled like the rest, `name_0001.psd`…) and **PNG per layer** (each layer that shows anything as its own transparent sequence, `name_Layer_0001.png`…, to composite elsewhere). Held frames are written once per output frame, so the numbering follows time. **Import** (top bar) brings frames in to trace over: an **image sequence** (pictures put in number order, `walk2` before `walk10`) or a **video's frames** (the bundled ffmpeg decodes it at the project's frame rate, at most 2000 frames, `src-tauri/src/video_in.rs`). Either way each frame is fitted inside the canvas as a drawing on a new layer named after the files, under the others and half see-through, from the current frame on; the layer being drawn on stays picked. Frames go to the frame store as they come, so long clips don't fill the window; Stop keeps the frames already in.
- **S3-T05** Timelapse of the whole project (from the stroke log) and a "drawn live" export `anim`
  ✅ Export → **Film of the drawing…**. **Timelapse:** the canvas takes a small picture after every change (as on the website); the studio now keeps them in the project (`timelapse/<n>.jpg`, at most 540 px, with when each was taken), so the timelapse covers the whole project across sessions, thinned evenly past 1200 pictures. It exports at 10 / 15 / 30 / 60 seconds through the app's own exporter (MP4, WebM with the bundled ffmpeg, or GIF), ending on the finished picture for 1.5 s. (Recovery copies leave the timelapse out, to stay light.) **Drawn live:** the strokes of the frame showing are drawn again on a canvas out of sight, at the speed they were drawn (pauses between strokes kept to 0.1–0.5 s, a pen held still to 0.25 s; as drawn, 2×, 4× or 8×), cropped to the cut's camera; then, after a beat, the finished frame (fills and everything that isn't a stroke) eases in over 0.6 s and holds — the eased dissolve of the house style. Each stroke now notes the drawing its layer showed, so an animation's frame replays only its own strokes. Replay is from the stroke log, so it is as faithful as the log: fills, transforms and selections arrive with the dissolve.

## S7 — Coach mode: guided drawing (≈4 weeks)
- **S7-T01** Vectorise a guide: line extraction → centreline → Bézier strokes with width estimates `brush`
- **S7-T02** Stroke order: passes (gesture → big shapes → contours → details → clean-up), then a large → small, top → bottom heuristic inside each pass `brush`
- **S7-T04** "Ink this stroke" / "ink this pass": the vector stroke replayed through *your* brush (pressure from the width estimate), as real, editable strokes `brush`
- **S7-T05** Pace and detail controls: how many hints, show the whole guide or one stroke, sketch-first or ink-first `design`
- **S7-T06** Works on any picture: coach yourself through a reference, a guide or a rough frame of your own (cleanup)

## S8 — In-betweens and timing (≈4 weeks)
- **S8-T01** Timing / spacing charts on the timeline (ease in / out, thirds, custom) that drive the in-betweens `anim`
- **S8-T02** Line-art in-betweens (thin-plate-spline style, local) between two of your inked keys → guides `anim`
- **S8-T04** Smear and motion-blur frames for fast actions (procedural) `anim`
- **S8-T05** Review strip: accept, re-time or redo each in-between; cleanup in Coach mode `design`

## S9 — Colour and finishing (≈3 weeks)
- **S9-T01** Character palettes from the model sheet; region fill that follows regions across frames (fill once, colour the cut) `anim` `brush`
- **S9-T02** Shadow / highlight layers with tone lines (coloured trace lines), clipped to flats `anim` `brush`
- **S9-T04** Compositing: background / cel / effect layers per cut, glows, gradients, film grain `anim`
- **S9-T05** Camera: pan, zoom, truck and multiplane parallax over large backgrounds; camera shake `anim`

## S11 — Beta and release (≈3 weeks)
- **S11-T01** Installers, code signing, notarisation, auto-update (Windows, macOS, Linux); app store builds for iPad / Android `infra` `app`
- **S11-T02** Crash reporting (opt-in), performance budgets (playback at 1080p / 24 fps with 30+ layers), memory tests on tablets `infra` `anim`
- **S11-T04** Docs: getting started, keyboard map, the file format `design`
- **S11-T05** Licence review of every dependency; privacy policy for the app `legal`
- **S11-T06** Closed beta with a few animators; fix list; v1.0 `app`

## S12 — Solo and shared projects (≈6–8 weeks)
Two kinds of project: **solo** (private, on your computer, as today) and **shared** (several
people drawing live, the work and the credits belong to everyone), peer to peer over iroh. Design:
[ADR-0013](adr/0013-solo-and-shared-projects.md).
- **S12-T01** Solo stays private, provably: start screen with **My projects** / **Shared projects**; a test that fails if the window's CSP gains a network origin; the shell opens no connection for a solo project; **Share a copy…** leaves the private original untouched `app`
- **S12-T02** The peer-to-peer connection (`crates/share`): a key per computer, invite codes, the session over iroh (the host numbers edits, cursors as datagrams, joins and leaves), tested locally and through iroh's public relays `infra`
  ✅ First version: identity, invites, host ordering, presence, refusals; an app joined through the public relay in 1.4 s
- **S12-T03** The session in the app: Tauri commands and events in the Rust shell (the window stays offline), every member's full copy and change log, joining downloads the project, host hand-over, our own `iroh-relay` on the VPS before release `app` `infra`
  ◐ First part: the session in the Rust shell (`share_*` commands, "share-event"), **Draw together** (host / join with a code, who's here), everyone's live cursors on the canvas; `cargo run -p krayumi-share --example demo` to try it alone. Still to do: a VPS for the relay; merging two copies that were each hosted apart (whoever rejoins finds one of them)
  ✅ Strokes and layers: each member's own layer; layers stack in the order they were made, the same everywhere; changed tiles (64×64, deflated) sent after each change (fills, transforms and imports too); Ask to draw here → Let them draw / Hand it over / No, Take back; others' layers locked; Add layer goes through the session; a closed list of edits (anything else dropped)
  ✅ Rejoining later: the project file keeps its session (invite, members' addresses, shared layers and drawings); Rejoin finds a member who's online, or hosts the project again from this copy; what you drew on your own layers meanwhile is kept and sent, the rest catches up (the session's timeline wins)
  ✅ The timeline in a session (S12-T08): scenes, cuts, exposures, timing, cameras, notes, transitions, marks, mouth charts and static layers travel with shared layer and drawing ids; every frame's drawing syncs (tiles carry their drawing), the host shares all its frames on starting, joining gets them all; each timeline change is applied by everyone in the session's order (the later wins); undo on another frame is caught too
  ✅ Everything else shared: layer settings (visibility, opacity, blend, alpha lock, clip), masks, adjustment layers, sound (clips and files, so lip-sync works together); shorter codes (under 100 characters) with a QR code; a member who drops is noticed in about 10 s. Groups shared too (each with an owner, like a layer), and merging or grouping others' layers asks first: the owner sees why (to merge, to group, to delete) and says yes (leave to draw, or hand it over) or no; the change happens on yes. Merge down, merge group, delete group, duplicate layer all work in a session
  ✅ Live strokes: each stroke streams as it's drawn (as datagrams, like cursors) and shows on a preview layer per person until its real pixels arrive
  ✅ Deleting and moving shared layers (their owner): the same everywhere; the engine moves / removes them without undo steps, and the undo history is cleared then (its steps place layers by position)
  ✅ Joining downloads the project (a snapshot from the host: layers, access, tiles), then the edits after it; everyone keeps a full copy (Save works as usual; leaving keeps the layers, unlocked); your work from before joining stays, hidden and unshared
  ✅ Host hand-over: any member lets a joiner in (passing them to the host); edits signed and numbered by their author (no forging, never applied twice); when the host leaves, the longest-connected member takes over and everyone catches up
  ✅ Shorter codes: 140 characters instead of 642; relay only, no home IP addresses; the project id comes from its secret
  ✅ Our own relay, ready to deploy: `deploy/relay` (config, sandboxed systemd service, install script for a KVM VPS), Settings → Drawing together → Relay; tested with the same relay server run in-process (join, draw, hand-over)
- **S12-T04** The engine for shared mode: the tile hashes a change touched; put in other people's tiles outside the local undo; layers you can't draw on are locked; undo kept per layer you can draw on `brush`
- **S12-T05** Live layers on one frame: live strokes as previews, tile changes as the record, late joiners load hashes then tiles near the playhead `app` `brush`
- **S12-T06** Layer access: owner, the people allowed to draw, **Ask to draw here** → let them / hand it over / no, take it back; adding layers as in solo `app` `design`
- **S12-T07** Cursors and presence: named, coloured cursors (~20/s, newest wins), who is on which layer and frame, badges on the timeline, **Follow** `app` `design`
- **S12-T08** The timeline and project shared: layers, groups, masks, scenes, cuts, frames, exposures, marks, transitions, dialogue and sound as small edits in the server's order (later wins; destructive edits to others' work refused) `anim` `infra`
- **S12-T09** Your own undo (never someone else's; refuses to wipe work drawn over since), going offline and back (queued changes; drawing on a layer you lost becomes a new layer of yours) `app` `brush`
- **S12-T10** Credits: who made each change; a credits panel; credits in exports' metadata and an optional end card; any member exports or saves a solo copy with the credits `app` `anim`
- **S12-T11** Limits and safety: 8 people, upload size per project, rate limits, removing a member, a load test (8 people drawing, 1080p), a security review, the joining note's wording (legal) `infra` `legal`

## S13 — Pro parity: what Adobe, Procreate and Krita have that we don't
Compared on 2026-12-01: the app on `dev` against Photoshop / Fresco, Procreate (and Procreate
Dreams) and Krita 5. Krayumi already leads on coaching (grader, lessons, drills), drawing
together, the animation pipeline (X-sheet, lip-sync, light table, stages) and brush imports
(`.abr`, `.brush`, `.brushset`). These are the gaps, biggest first. Adobe's generated-art
features (Generative Fill and the like) are left out on purpose: the plan has no generated art.
Suggested order: T02 → T04 (blur) → T06 → T07 (wrap-around, assistants) → T08 (open
`.procreate` / `.kra`) → T03 → T05 → T01 → T09 → T10.

- **S13-T01** Tablets and devices: the iPad app, then Android; a project that follows you between devices `app` `infra`
  - **Why:** Procreate is iPad-only, and Fresco and Krita run on tablets. We can't compete with Procreate without an iPad app. S0-T04 (#151) and S0-T05 (#152) are the spikes it starts from.
  - **iPad:** the Tauri 2 iOS build of the studio (or the native app once it reaches parity); Apple Pencil pressure, tilt and azimuth; **hover** (the brush outline and a preview of the stroke before the tip touches); Pencil Pro **squeeze** (opens the quick menu or a chosen tool) and **barrel roll** (turns flat and chisel tips); double-tap on the Pencil (switch to eraser / last tool / colour); palm rejection; Procreate's familiar gestures (two-finger tap undo, three-finger redo, pinch to zoom and turn, four-finger tap hides the interface, three-finger scrub to clear, two-finger pinch on a layer to merge). Shown in the App Store; Files app and drag-and-drop import / export; Split View with Photos or Safari for references.
  - **Android / ChromeOS:** the same build for Samsung tablets (S Pen pressure, tilt, side button) and Chromebooks.
  - **Between devices:** an optional "My projects in the cloud" for signed-in users (opt-in, encrypted at rest): projects, My brushes, palettes and settings. Start on the iPad, carry on at the desk. Solo projects stay local-only unless sync is switched on (ADR-0013's "provably private" rule holds for anyone who leaves it off).
  - **Memory:** tablets have 4–8 GB; the frame store's budget and the S11-T02 memory tests decide the largest canvas and layer counts we allow on each device.
  - **Done when:** a beta tester draws, animates and exports a 1080p cut on an iPad and a Galaxy Tab; a project made on one opens on the desktop.

- **S13-T02** Blend modes: from 7 to the full set `brush` `app`
  - **Why:** we have Normal, Multiply, Screen, Overlay, Darken, Lighten and Add. Procreate and Photoshop have about 27, and Krita has 70+. Artists use Color, Hue and Add/Glow Dodge every day for shading and lighting.
  - **Add:** Color Burn, Linear Burn, Darker Color; Color Dodge, Linear Dodge (Add, renamed), Lighter Color; Soft Light, Hard Light, Vivid Light, Linear Light, Pin Light, Hard Mix; Difference, Exclusion, Subtract, Divide; Hue, Saturation, Color, Luminosity. Krita extras worth having later: Grain Merge / Grain Extract, Behind, Erase.
  - **Where:** the engine's compositor (CPU per-core path and the native app's GPU shaders, kept in lockstep with a pixel-match test per mode), the layer menu grouped as Photoshop does (darken, lighten, contrast, compare, colour), brush blend modes (paint with Color or Hue onto a layer), PSD read / write mapping for every mode (round-trip test against files saved by Photoshop), `.ppstudio` (FORMAT.md), drawing together.
  - **Maths:** the W3C Compositing and Blending spec formulas in linear light, the same as the existing modes; an "as Photoshop" check on test files.
  - **Done when:** every mode matches Photoshop within ±1/255 on the test images, and the canvas, export, PSD and the native app all agree.

- **S13-T03** Colour: Display P3, 16-bit, colour profiles, CMYK for print `brush` `app`
  - **Why:** we're sRGB and 8-bit only, and a CMYK PSD is refused ("save it as RGB first"). Procreate offers P3 and 16-bit; Krita and Photoshop have everything. 8-bit gradients and soft brushes band, and illustrators need P3 for modern screens and CMYK for print.
  - **Steps:** (1) a project colour space: sRGB or Display P3, tagged in exports (PNG `iCCP` / `cICP`, video metadata) and shown correctly on P3 screens; (2) 16-bit integer layers (and later 32-bit float for HDR / glow work) in the engine, tiles, frame store and `.ppstudio`; a per-project choice, with memory warnings; (3) ICC profiles via a colour-management library (lcms2 / qcms): convert on import, soft-proof the canvas against a print profile (FOGRA39, US Web Coated SWOP), and a gamut warning; (4) CMYK: open CMYK PSDs and TIFFs (converted), export a CMYK PDF / TIFF for printers, colour pickers that can show CMYK values.
  - **Done when:** a P3 project shows the wider colours on a P3 screen; a soft-brush gradient at 16-bit shows no banding; a CMYK PSD opens; a print-ready CMYK PDF exports.

- **S13-T04** Filters and Liquify: catching up `brush`
  - **Why:** we have sharpen, motion blur, noise, halftone, chromatic aberration, bloom and glitch, but no **Gaussian blur**, the filter painters use most. Procreate also has Perspective Blur and eight Liquify modes; Krita ships G'MIC (hundreds of filters); Photoshop has Blur Gallery.
  - **Blur:** Gaussian (live, with a selection-aware edge), box, lens / bokeh, **perspective blur** (Procreate: positional and directional), surface blur (smooths keeping edges), radial / spin and zoom blur. Gaussian by drag across the canvas, as in Procreate.
  - **More filters:** unsharp mask with threshold, median / noise reduction, posterize, threshold, invert, emboss, pixelate / mosaic, oil paint, find edges, high pass, clouds / fractal noise, displace, lens distortion, vignette, colour-to-alpha (Krita: lifts a paper colour out of a scan), and a "Remove white" for scanned line art.
  - **Liquify modes:** push (have), twirl left and right, pinch, expand, crystals, edge, reconstruct (paints back toward the original), and pressure, distortion and momentum settings.
  - **G'MIC (later):** consider G'MIC-Qt as an optional plug-in (it's CeCILL / GPL-compatible; check the licence against ours first, S11-T05).
  - **Done when:** each filter previews live, respects selections, alpha lock and masks, is one undo step and works on frames, in the native app and in drawing together.

- **S13-T05** Non-destructive editing: smart layers, filter and transform masks, more layer kinds `brush` `app`
  - **Why:** Photoshop has smart objects and smart filters; Krita has filter masks, transform masks, file layers, fill layers, clone layers and vector layers. Our filters and transforms bake into the pixels.
  - **Filter layers / masks:** a filter as a layer (or attached to one, with its own mask): blur, sharpen, any S13-T04 filter, editable any time, toggled, reordered. Builds on adjustment layers (tone.ts).
  - **Transform masks / smart layers:** scale, rotate, skew, warp a layer and keep the original pixels, so a second scale doesn't blur it again.
  - **Fill layers:** a solid colour, gradient or pattern that fills the canvas, with a mask.
  - **Clone layers:** a live copy of another layer (Krita), for effects that follow the source.
  - **File / linked layers:** a picture or another `.ppstudio` placed and refreshed when the file changes (backgrounds shared across cuts).
  - **Vector shape layers:** rectangles, ellipses, polygons and pen paths with editable fill and stroke (beyond line layers), exported as SVG.
  - **Layer styles still missing:** inner shadow, inner glow, bevel and emboss, satin, colour / gradient / pattern overlay.
  - **Photoshop extras:** layer comps (saved visibility / position sets) and artboards (several canvases in one project; for character sheets).
  - **Done when:** each kind is saved in `.ppstudio`, survives a PSD round-trip as Photoshop does (smart objects become linked or baked as noted), and works on frames and in drawing together.

- **S13-T06** Colorize mask: flat colours from rough hints `brush` `anim`
  - **Why:** Krita's Colorize Mask flats a whole line drawing from a few rough strokes of colour. For our colour stage it would turn S9-T01's region fill into "scribble once, colour the cut".
  - **How:** a mask on a line layer; the artist scribbles colour hints (and a "transparent" hint for the background); a graph segmentation (watershed / lazy-brush style, as Krita's) floods each region to the nearest hint, closing gaps under a set width. Live update as hints change; Update / Edit buttons; the result as flats on a layer (under the lines, as Set up colour layers makes).
  - **For animation:** hints carry to the next drawing (matched by region position and size) so a cut colours with corrections only; character palettes (#201) as the hint colours.
  - **Done when:** a clean line drawing at 1080p flats in under a second from about ten hints, gaps up to the set width don't leak, and a 24-drawing cut colours with only a few fixed hints.

- **S13-T07** Drawing aids: more assistants, wrap-around and 3D `brush` `app` `design`
  - **Why:** Krita's assistants and wrap-around mode, Procreate's 3D painting and Photoshop's selection tools.
  - **Assistants (Krita):** ellipse and concentric ellipses (wheels, cylinders), fisheye / curvilinear perspective (2- and 5-point), parallel ruler, infinite ruler, spline (a curve to follow), vanishing point that strokes converge to, and two-point perspective with its own horizon. Assistant sets saved and shared like composition guides. Snap strength per assistant.
  - **Wrap-around mode (Krita W):** the canvas tiles in every direction; strokes, fills, smudge and liquify wrap around the edges, for seamless patterns and game textures. Export a tile and a 3×3 preview.
  - **3D painting (Procreate):** import OBJ / glTF / USDZ; paint on the model's texture with the usual brushes; light and rotate it; export the textures. A large item; it could follow the 3D mannequin idea below.
  - **Selections:** magnetic lasso (follows edges), Bézier selection, select by colour range (Photoshop Color Range), feather and "Refine edge" (smooth, contrast, shift edge), quick mask (paint a selection), save / load selections.
  - **Done when:** each assistant snaps strokes as perspective does now (per-layer assist), wrap-around paints a seamless tile in all tools, and the selection tools work in the native app too.

- **S13-T08** Files: open `.procreate` and `.kra`, more export formats, multi-page projects, text on a path `app` `anim`
  - **Why:** switching apps means bringing your work. We open PSDs and import brushes, but not Procreate or Krita files, and export only PNG and PSD for stills.
  - **Open `.procreate`:** a zip with Document.archive (an NSKeyedArchiver plist) and per-layer LZO-compressed tiles; layers, blend modes, opacity, masks, clipping, groups, canvas size, and Procreate's animation frames as timeline drawings. **Open `.kra`:** a zip with maindoc.xml and per-layer tiles (LZF); layers, groups, masks, blend modes and Krita animation frames. Write tests from files made by each app.
  - **Export:** JPEG (quality), WebP, AVIF, TIFF (layers optional, 16-bit after S13-T03), SVG (line layers and vector shapes; vectorised ink from the engine), PDF (single page or multi-page, with CMYK after S13-T03), and **Export for screens** (several sizes in one go: 1×, 2×, 3×, chosen layers or slices).
  - **Multi-page projects (Procreate Page Assist, Krita comics):** pages in one project, a page strip, facing pages, bleed and trim, panel tools (cut a page into panels with gutters, each panel a clipping area), speech balloons with tails tied to text layers; export as PDF / CBZ. Storyboards use it too (panels with action / dialogue notes, the X-sheet's fields).
  - **Text:** text on a path (follows a pen path or a QuickShape), warped text (arc, flag, bulge), paragraph and character styles, outlined text, and better text in the native app.
  - **Done when:** files made by Procreate 5.x and Krita 5.2 open with their layers right, every export is tested, and a 24-page comic exports as one PDF.

- **S13-T09** Plugins, scripting and actions `app` `infra`
  - **Why:** Krita has a Python API with a large plugin scene; Photoshop has UXP plugins, Actions (recorded steps replayed) and batch processing. (The old plugins folder was removed in #335; `ppstudio` CLI stands on its own.)
  - **Actions first:** record the steps you take (filters, adjustments, transforms, layer changes, exports), save as an action, play it on this project, on every frame or on a folder of files (batch). Shortcut keys for actions.
  - **Scripting:** a sandboxed scripting API (Lua or JS through a WASM sandbox; no file or network access without permission) over the engine and project model: layers, frames, selections, exports, dialog widgets. A folder of user scripts; a docs page and examples.
  - **Plugin packages:** signed, installable from a file, with a permission prompt; later a plugin page on krayumi.com.
  - **Safety:** plugins never get credentials or drawing-together keys; they're off in shared projects unless every member allows them (as AI is solo-only, #255).
  - **Done when:** an action records and replays across frames and a folder; a sample script adds a menu item and changes layers; a plugin installs and asks for its permissions.

- **S13-T10** Animation extras from Krita and Procreate Dreams `anim`
  - **Why:** we're already ahead of Krita and Procreate's Animation Assist; these round it out. S8 (in-betweens, timing charts) and S9-T05 (camera moves) are already planned and stay there.
  - **Keyframed properties (Krita, Dreams):** opacity, position, scale, rotation and blur per layer on keys, with easing curves, for fades, pans of a cel and effects without redrawing.
  - **Performance recording (Dreams):** move, scale or turn a layer live with the pen while playback runs, recorded as keys.
  - **Flipbook / scratch playback** of selected drawings only; a reference-video layer that plays in sync with sound.
  - **Done when:** a layer fades and slides across a cut on keys with ease-in / ease-out, exports the same in video and PNG, and syncs in drawing together.

## S14 — Extra features
Chosen by the owner on 2026-12-01 from the ideas found while comparing with Adobe, Procreate,
Krita and Clip Studio. Small ones first; any order within a size.

**Small**
- **S14-T01** Navigator: an overview of the whole canvas `app` `design`
  - **Why:** on a big or zoomed-in canvas it's easy to get lost (Krita Overview, Photoshop Navigator).
  - **What:** a dock panel with a live thumbnail of the whole canvas and the current view as a box; drag the box to pan, drag its corner or use the slider to zoom, turn with the view; click anywhere to jump there. It shows the frame being drawn on, and the cut's camera as a faint frame.
  - **Done when:** it keeps up while drawing at 4K (updated from the dirty tiles, not a full redraw each stroke), in both apps.

- **S14-T02** Align and distribute layers and selections `app`
  - **Why:** Photoshop's Move tool lines things up and spaces them evenly; we only have free moving and Shift-constrained moves.
  - **What:** with the Move tool, or several layers picked: align left / centre / right, top / middle / bottom, to each other, to the selection or to the canvas (or the cut's camera); distribute evenly by centres or by the gaps between them. Works on a layer's painted pixels (its bounds), on line-layer lines and on text layers. One undo step; shared when drawing together.
  - **Done when:** three layers picked and "distribute horizontally" leaves equal gaps, on any frame.

- **S14-T03** Stroke a selection `brush`
  - **Why:** Photoshop's Edit → Stroke draws an outline around a selection; we have outline layer styles but nothing that paints along a selection's edge.
  - **What:** Selection → Stroke…: width in px, inside / centre / outside, the current colour, either a hard line or the current brush run along the edge (with pressure as a set value or tapering). Previews live; one undo step; respects alpha lock and masks.
  - **Done when:** a lasso selection gets a 4 px outside line with clean corners, and a brush-run stroke shows the brush's texture.

- **S14-T04** Eyedropper anywhere on the screen `app`
  - **Why:** Photoshop and Krita can pick a colour from other windows, e.g. a reference in a browser.
  - **What:** in the colour panel, a "Pick from screen" button (and a shortcut): the pointer becomes a magnifier over the whole desktop; click to take the colour into the current colour and recent colours. Through the OS: the XDG Desktop Portal screenshot / pick-colour on Linux (Wayland included), the screen capture API on Windows and macOS (asks for permission on macOS).
  - **Done when:** it picks the right colour from another app's window on Linux (Wayland and X11), Windows and macOS.

- **S14-T05** Colour-blindness and greyscale previews `app` `design`
  - **Why:** artists check values in grey, and check their picture still reads for colour-blind viewers (Photoshop's Proof Colors).
  - **What:** View → Preview as: greyscale (values), protanopia, deuteranopia, tritanopia (and the weaker "-anomaly" forms), shown on the canvas only; never saved or exported, not an undo step. A shortcut to flick greyscale on and off while painting. Uses the standard simulation matrices (Machado et al. 2009) in linear light.
  - **Done when:** each preview is a view-only filter on the canvas and in playback, with no slowdown while drawing.

- **S14-T06** Gamut masks on the colour wheel `app` `design`
  - **Why:** Krita's gamut masks limit the wheel to a shape (a triangle, a few blobs), so every colour picked belongs together. A great teaching tool for colour lessons.
  - **What:** shapes laid over the colour wheel (triangle, square, circle, free polygons, several at once), turned around the wheel; colours outside are dimmed and can't be picked. Ready-made masks (triad, complementary, split complementary, a "mood" set), your own masks saved and imported, a mask kept with the project. Linked to the colour-harmony helper and a lesson about limited palettes.
  - **Done when:** with a mask on, the wheel only gives colours inside it, and turning the mask changes the whole palette at once.

- **S14-T07** Colour mixer pad `brush` `app`
  - **Why:** Krita's digital colour mixer and Fresco's mixing let you blend colours like real paint and pick the in-between shade.
  - **What:** a dock panel with a small canvas of its own: paint blobs with the current colour, smudge and blend them (the engine's smudge, with a pigment-like mix option, e.g. a Kubelka-Munk / Mixbox-style model so blue and yellow make green), tap to pick. Cleared or kept with the project; a few slots for saved mixes.
  - **Done when:** blue and yellow blended on the pad give a green, and picking from the pad sets the current colour.

- **S14-T08** Comment pins on the canvas `app` `design`
  - **Why:** for feedback (Photoshop's Notes tool), and much more useful because of drawing together: friends and teachers can leave notes right where a fix is needed.
  - **What:** a Notes tool: drop a pin, type a note; it shows the author and time, can be replied to and marked done; pins can belong to a frame (animation notes) or the whole project. A Notes panel lists them; click to jump there. Kept in `.ppstudio`, shared in drawing together, never exported or flattened.
  - **Done when:** two members of a session add and resolve notes on a frame, and they're there after reopening the project.

- **S14-T09** Buttons on tablets, keypads and controllers `app`
  - **Why:** many artists use tablet express keys, the Wacom touch ring, TourBox, Xencelabs Quick Keys or a game controller as a one-hand shortcut pad.
  - **What:** Settings → Input devices: the app lists buttons, dials and sticks it sees (HID / evdev on Linux, Raw Input on Windows, IOKit / Game Controller on macOS; the vendor drivers' key output too), press one to map it to any action (tools, undo, brush size up / down, zoom, rotate, frame step, play). Dials map to sliders (size, opacity, zoom, timeline scrub). Profiles per device; a quick on-screen overlay of what each button does.
  - **Done when:** a TourBox and an Xbox controller each drive tool switching, brush size and timeline scrubbing on Linux and Windows.

**Medium**
- **S14-T10** Pixel-art mode `brush` `app`
  - **Why:** game makers draw pixel art; Krita and Photoshop do parts of it, Aseprite owns it. A project setting would make Krayumi good at it.
  - **What:** a pixel-art project (or layer) setting: pixel-perfect pencil (removes doubled corners), aliased brushes and fills, nearest-neighbour zoom and transforms (no blur when scaling or turning), a pixel grid at high zoom, indexed palettes (limit to the palette, swap a colour everywhere, colour cycling), dithering brushes and an ordered-dither fill, tile mode (ties to wrap-around in S13-T07), and exports: sprite sheets (rows / grid, with a JSON for game engines), scaled ×2 / ×4 / ×8 PNG and GIF. Works on the timeline, so sprite animations use the onion skin and playback.
  - **Done when:** a 64×64 walk cycle is drawn pixel-perfect, played back and exported as a sprite sheet with its JSON.

- **S14-T11** Image-hose brushes `brush`
  - **Why:** Krita's image hose places a set of pictures as you paint: leaves, grass, stones, crowds, sparkles.
  - **What:** a brush kind that holds several tips (pictures) and picks one per dab in order, at random, by pressure, by angle or by speed; with scatter, size and rotation jitter and colour (tinted or as drawn). Built on the stamp engine (`set_stamp`); tips imported from PNGs or a sheet; in the brush creator. Krita `.gih` import.
  - **Done when:** a "leaves" brush paints varied leaves along a stroke, and the same stroke replays the same leaves.

- **S14-T12** Thick paint (impasto) and wet oils `brush`
  - **Why:** Fresco's Live Oils and Rebelle paint with thickness that catches the light, and colours that mix wet on the canvas. Our watercolour wash shows the engine can do physical paint.
  - **What:** a height channel per layer (paint thickness); oil brushes that lay down and push height and mix with the wet paint under them; a light direction and strength that shades the height (shown live, baked on export); a "dry" button / timer that stops mixing. Optional per layer so normal layers cost nothing.
  - **Done when:** thick strokes show ridges in the light, and dragging one colour through another mixes them like wet oil, within the drawing budgets (BUDGETS.md).

- **S14-T13** Normal-map painting `brush`
  - **Why:** Krita's Tangent Normal brush paints surface direction, which game and 2D-lighting artists (Godot, Unity 2D lights, Sprite Lamp style) use to light flat art.
  - **What:** a brush mode that paints the pen's tilt (or the stroke's direction) as a tangent-space normal colour; a normal-map layer kind with a normalise filter, a "generate from height / from shading" helper, and a lit preview (move a light over the drawing). Exports as a separate PNG next to the colour picture and in sprite sheets (S14-T10).
  - **Done when:** a painted normal map lights correctly in the preview and in Godot.

- **S14-T14** Two views and several projects at once `app`
  - **Why:** Krita's New View shows the same canvas twice (zoomed in to work, zoomed out to judge); Photoshop and Krita keep several projects open in tabs.
  - **What:** View → New view: a second view of the same project, side by side or in its own window, with its own zoom, turn, flip and frame (handy for animators: the key frame in one view, the in-between in the other). Projects in tabs across the top bar, each with its own undo and autosave; drag a layer or selection from one tab to another.
  - **Done when:** drawing in one view updates the other live, and two projects stay open with their own history.

- **S14-T15** Moodboard `app` `design`
  - **Why:** artists collect references, notes and colour chips before drawing (PureRef). We already have reference pictures per project; a board pulls them together.
  - **What:** a project page beside the canvas, or popped out: drop pictures (files, the clipboard, from a browser), text notes and colour chips anywhere; zoom and pan; group, crop, flip, greyscale a picture; pick colours from it. Kept in the project (pictures stored once, by hash, like sounds); the website's licence rules apply to anything shared.
  - **Done when:** a board with 30 pictures opens instantly and stays with the project.

- **S14-T16** Accessibility of the native app `app` `design`
  - **Why:** the native app draws its own interface (its own widget toolkit), so screen readers and other assistive tools can't see it unless we tell them. It must be at least as accessible as today's app before it replaces it.
  - **What:** AccessKit for every widget (names, roles, values, focus) on Linux (AT-SPI), Windows (UI Automation) and macOS; full keyboard use (focus order, visible focus, every panel reachable); a high-contrast theme and larger sizes; reduced motion; checked with Orca, NVDA and VoiceOver; an accessibility check in CI like the website's axe audit.
  - **Done when:** a screen-reader user can make a project, pick tools and colours, and export, and CI fails on unlabelled widgets.

**Large**
- **S14-T17** 3D pose mannequin `app` `brush` `design`
  - **Why:** Clip Studio's posable figures are loved for figure drawing; none of Adobe, Procreate or Krita has one. It fits Krayumi's teaching side: the grader's keypoints and the lessons already think in joints.
  - **What:** a 3D figure (male, female, child, and hands) in a reference panel or as a guide layer: pose by dragging joints (with sensible limits), body proportions (heads tall, build), camera angle and lens (wide to telephoto, for foreshortening), light direction; ready-made poses and your own saved; render as a faint guide to draw over, or set as a practice reference on the website (gesture drills with endless poses). Our own licence-clean model and rig (glTF), drawn with the app's GPU path.
  - **Done when:** a pose set with a low camera angle draws as a guide on the canvas, and a gesture session can use random mannequin poses.

- **S14-T18** Screentone layers for manga `brush` `app`
  - **Why:** Clip Studio's tones are a layer property: dots, lines or noise at a set size and angle, print-accurate. We have a halftone filter, but it bakes.
  - **What:** a tone setting on a layer (or a tone fill layer): dot / line / cross / noise / gradient tones, lines per inch and angle, tied to the page's print resolution (S13-T08 multi-page), drawn from the layer's greys so painting lighter or darker changes the tone; tone brushes and scraping (erasing to white); exports exact for print (1-bit at 600 dpi) and in PSD as a pattern overlay.
  - **Done when:** a grey shading layer shows as 60 lpi dots at 45°, and a 600 dpi 1-bit export has crisp dots.

### Ideas not chosen (yet)
- **Translations:** the interface in other languages; right-to-left layouts.
- **Live drawing streams:** share your canvas read-only to viewers with a link, using the drawing-together relay.

## S15 — Ahead of the field: what none of them do
Chosen by the owner on 2026-12-01: features that make Krayumi better than Adobe, Procreate and
Krita rather than equal to them. No generated art: everything comes from maths, the artist's
own strokes, or people (ADR-0002). Suggested first five: T01, T02, T03, T04 + T05.

**Teaching built into the tool**
- **S15-T01** Critique on your own drawings: "Check my drawing" without a reference `grader` `feedback` `app`
  - **Why:** the grader and the feedback rules only judge copies of a reference today. Checking original work makes the app a teacher every time you draw, and no other app has this.
  - **Checks (maths only, each one a rule with tips, lessons and drills as on the website):** tangents (lines touching or nearly touching without crossing); value grouping (the squint test: a blurred greyscale with too many mid-values, or a subject that doesn't stand out); silhouette readability (the filled shape of a character layer, judged for overlaps that hide limbs); perspective consistency (straight lines checked against the project's perspective guides, or their own vanishing points found from the lines); colour (picked colours against the harmony or gamut mask in use, S14-T06); proportions (keypoints marked or found against the character's model sheet, the on-model check the plan already mentions, or the mannequin's, S14-T17); line quality (wobble, feathered strokes, uneven weight) from the stroke log.
  - **How it shows:** a button and a shortcut; marks on an overlay layer (never part of the picture), ranked fixes as on the Results page, one tip per skill, praise; each check can be switched off; works on any frame. Results kept in progress (/progress), so drawing in the studio counts too.
  - **Done when:** each check finds its problem on a set of test drawings and stays quiet on clean ones (a labelled test set, like the grader's calibration), and a full check of a 4K picture takes under two seconds.

- **S15-T02** Animation coach: checks on the animation you drew `anim` `grader`
  - **Why:** animators learn arcs, spacing and volume from a mentor's notes. No app checks them.
  - **What:** pick a layer and a range of frames; the coach finds matching parts between drawings (centres of shapes, marked points, or a point you click and it follows) and draws: the **path of action** (with a smooth arc fitted; jumps off it flagged), the **spacing** chart (gaps between positions, ease-in / ease-out read off, uneven steps flagged), **volume** (area of the tracked shape between frames; shrinking or swelling by accident flagged), **unwanted jitter** (a held part that shifts by a pixel or two, unless it's a boil on purpose), **timing** (holds and drawings per second against the cut's exposure). Notes link to lessons on the principles of animation.
  - **Ties:** S8's timing charts (use a found spacing as a chart), S8-T05's review strip, S15-T03's replays.
  - **Done when:** on test cuts (a bouncing ball, a pendulum, a head turn) it finds a broken arc, an uneven ease and a volume change, and on a clean version it finds none.

- **S15-T03** Interactive replays: learn from another artist's strokes `app` `anim` `web`
  - **Why:** timelapses are videos. We record every stroke, so a replay can be explored: the brush, size and colour of each stroke, step by step, and you can try the stroke yourself. Nobody else can do this.
  - **What:** an artist chooses to share a replay (a project's stroke log with its brushes, or one frame's); viewers scrub it, step stroke by stroke, pause, see each stroke's brush, size, opacity, colour and speed, filter to one layer or one pass, and press **Draw along**: the next stroke shows as a ghost and you draw it on your own layer (S7's coach check scores how close). Shared as a file or a link on the website; the creator's credit stays on it; sharing can be turned off and never includes hidden layers or other members' work without their yes.
  - **Done when:** a shared replay of a 30-minute painting opens on another computer, scrubs smoothly and its strokes can be drawn along.

**The stroke record as a superpower**
- **S15-T04** Redraw at a higher resolution `brush` `app`
  - **Why:** raster apps can only stretch pixels. Our strokes are recorded, so a picture drawn at 1080p can be drawn again at 4K or 8K with crisp lines, like vector art but with painterly brushes.
  - **What:** Canvas → Redraw at… (×2, ×3, ×4 or a size): each layer is redrawn from its stroke log at the new size, with brush sizes scaled; pixels that didn't come from strokes (imports, fills, filters, liquify) are scaled as pictures, and the dialog says which layers those are; a before / after preview. Fills and transforms are recorded in the log first (today they aren't: M11 notes), so more of a picture can redraw exactly.
  - **Done when:** a line-and-brush drawing redrawn at ×4 matches a drawing made at ×4 within the brush's randomness, and a mixed picture redraws its strokes and scales the rest.

- **S15-T05** Change the past: edit any old stroke `brush` `app`
  - **Why:** in every other app, changing a stroke from an hour ago means undoing everything since. Editable strokes already exist on line layers; this extends the idea to every stroke in the log.
  - **What:** the History panel lists strokes (with thumbnails), or pick a stroke on the canvas; change its brush, size, colour, opacity or pressure curve, or delete it; the layer redraws from the log with the change, keeping every later stroke (a "rebase" of the layer). Redraw is incremental (only tiles that stroke and later strokes touch). Refuses with an explanation where a later non-stroke edit (a filter, a liquify) would make it inexact, unless the artist accepts that those parts are kept as they are.
  - **Done when:** recolouring a stroke drawn 200 strokes ago on a 4K layer updates in under a second and every later stroke stays exactly as drawn.

- **S15-T06** Branches: try versions side by side `app`
  - **Why:** artists save "v2_final_FINAL" copies. Branches (like save points that split) let you try two directions, compare and keep the best parts. None of the three have it.
  - **What:** Versions → New branch from here; switch between branches; compare two side by side or with a slider, differences highlighted; take layers or frames from one branch into another; merge where layers didn't both change. Stored in the project by sharing tiles (the frame store already de-duplicates), so a branch costs only what changed. Works with the existing version history (S1-T04).
  - **Done when:** two branches of a 30-layer project cost little more than one, comparing them is instant, and a layer moves from one to the other with one undo step.

- **S15-T07** Automatic line weight `brush`
  - **Why:** good line art is thicker on outside edges and where lines overlap, and tapers at the ends. Doing it by hand is slow.
  - **What:** on line layers (and vectorised ink, crates/brush vectorise): thicken outer contours (found from the filled silhouette), thicken lines in shadow (from a light direction) and where one line passes behind another, taper ends, and a single "line weight" slider on a selection of lines. Each change stays editable (it adjusts the strokes' widths, not pixels), with a before / after toggle.
  - **Done when:** a clean even-width drawing gets a convincing outer-contour weight in one click, and every line can still be reshaped.

**Studio-grade animation**
- **S15-T08** Drawing library: draw once, reuse everywhere `anim` `app`
  - **Why:** Toon Boom's drawing substitutions and libraries let animators reuse hands, mouths and eyes across scenes. Krita and Procreate have nothing like it.
  - **What:** a project library of drawings (and groups of layers): drag one into any cel; library drawings are linked, so changing the original changes every use (or "make a copy" to break the link); sets (mouth charts, hand poses, eye blinks) with thumbnails, swapped on a frame with a picker; the lip-sync mouth chart becomes a library set. Kept in `.ppstudio` (drawings by id, as the frame store already shares them), shared in drawing together, exportable as a pack between projects.
  - **Done when:** a mouth set used in 40 cels across three scenes is fixed once and every cel updates.

- **S15-T09** Bones for drawings (cut-out rigs and deformers) `anim` `brush`
  - **Why:** bending a drawn arm with a skeleton saves redrawing it for small moves (Toon Boom deformers, Spine, Live2D). None of the three do it for drawings.
  - **What:** draw bones over a drawing (or over layers for cut-out parts); bind with automatic weights (painted weights to fix); pose the bones on keys, interpolated with S13-T10's keyframe easing; mesh deformation on the GPU (the native app) and the CPU (exports). Pieces on their own layers rotate at pivots for cut-out style. Works with the drawing library (S15-T08) for part swaps.
  - **Done when:** an arm drawing bends at the elbow cleanly over a 24-frame move, exports the same as it plays, and a cut-out character walks with part swaps.

- **S15-T10** Game and web export: sprite atlases, Godot / Unity, Lottie and Rive `anim` `app`
  - **Why:** game makers and web designers draw animations then fight to get them into engines. A direct, correct export wins them.
  - **What:** texture atlases (packed, trimmed, with JSON / XML for Godot, Unity, Phaser and the TexturePacker format), a Godot `SpriteFrames` resource and a Unity sprite sheet with import settings; per-animation names from cuts; pixel-art aware (S14-T10). Lottie (JSON, for web and apps) and Rive from line layers and vector shapes (S13-T05), keyframed properties (S13-T10) and bones (S15-T09); a check that lists what can't go into Lottie and is baked as pictures instead.
  - **Done when:** an exported walk cycle plays in Godot and Unity without manual set-up, and a line-layer animation plays as Lottie on a web page.

- **S15-T11** Beat detection for music and sound `anim`
  - **Why:** animators time actions to music by tapping markers by hand (we support that, Shift+M while playing). Finding the beats automatically saves the work.
  - **What:** on a sound clip: Find beats (onset detection plus tempo tracking, e.g. a spectral-flux onset detector and a beat tracker, in Rust, no network), markers placed on beats and bars, with strength shown; snap drawings and keys to markers; a tempo readout and "every 2nd / 4th beat" thinning.
  - **Done when:** on test tracks at 90–160 BPM, beat markers land within one frame of the real beats.

- **S15-T12** Colour script and grading a whole cut `anim` `brush`
  - **Why:** films plan their colours with a colour script, a strip of key frames' palettes across the film. Adjusting a whole cut at once is a pro compositing feature.
  - **What:** a Colour script view: every cut (or every N frames) as a thumbnail with its main colours, read off the frames, along the film; compare moods at a glance; click to jump. Cut-level adjustments (curves, hue / saturation, colour balance, gradient map) that apply over every frame of a cut, editable later, in exports, and copied between cuts.
  - **Done when:** a 3-minute film's colour script builds in seconds, and a cut's grade shows the same in playback and export.

- **S15-T13** Production tracking built into the project `anim` `app`
  - **Why:** small studios pay for separate tools (ShotGrid, Kitsu, spreadsheets) to track who does which shot and where it's at.
  - **What:** a Production view: each cut with an assignee, status (layout, rough, tie-down, clean-up, colour, comp, done; tied to the existing production stages), due date, notes and versions; a board and a list; filters "my shots"; status changes logged; reports (done this week, behind schedule). Shared in drawing together so the whole team sees it; exports to CSV.
  - **Done when:** a three-person team runs a 20-cut short from the Production view without another tool.

**Speed and freedom**
- **S15-T14** Infinite canvas sketchbook `brush` `app`
  - **Why:** an endless page to zoom out on for ideas and thumbnails (like Concepts or Infinite Painter). None of the three do it well.
  - **What:** a Sketchbook project kind with no edges: tiles exist only where drawn (the frame store already stores sparse tiles), zoom from 1% to 6400%, pan forever, a navigator (S14-T01); frames to export any area as a picture or send it to a new project; pages or boards inside it.
  - **Done when:** a sketchbook with hundreds of drawings spread far apart stays fast to pan and zoom, and saving costs only the drawn tiles.

- **S15-T15** Perspective from a photo `brush` `app`
  - **Why:** setting up perspective guides to match a reference or a background photo is fiddly. Finding them by maths is quick.
  - **What:** on a reference or an imported picture: Find perspective; straight edges are detected (an LSD / Hough line detector), grouped into directions and their vanishing points estimated (RANSAC); the 1-, 2- or 3-point guides are set to match, horizon included; the artist can drag to fix. Works on the camera frame of a cut too.
  - **Done when:** on a set of architecture photos the guides match within a few pixels at the image's edge.

- **S15-T16** Your phone as a helper `app` `server`
  - **Why:** everyone has a phone beside them. Pairing it turns it into a free accessory.
  - **What:** pair with a QR code (as drawing together joins); the phone opens a page (no install): a **shortcut pad** (buttons you choose: undo, redo, tools, brush size dial), a **reference screen** (the project's references, zoomable), a **colour picker camera** (point at a real object, take its colour), and **frame preview** (play the cut on the phone). Talks directly to the app on the local network, or through the server (S16-T01) when it can't.
  - **Done when:** a phone paired in under ten seconds undoes, switches tools and sends a colour from its camera.

- **S15-T17** Measured speed, published `infra` `brush`
  - **Why:** "faster than Procreate" only counts with numbers. The baseline (tools/baseline, BUDGETS.md) already measures pen-to-pixel time and frame times.
  - **What:** a public benchmark page on krayumi.com: pen-to-screen time, largest canvas and layer counts, start time, open and export times, playback at 4K, measured the same way every release on reference machines (and a published method); the same measured on other apps where it can be done fairly (a high-speed camera on the same tablet for pen-to-screen). Regressions fail CI against the budgets.
  - **Done when:** each release updates the page automatically and a slower build can't be released.

- **S15-T18** Easier on your body: comfort and accessibility for drawing `app` `brush`
  - **Why:** shaky hands, one-handed use and repetitive strain shut people out of drawing. Accessible drawing (not just an accessible menu, S14-T16) wins loyal users.
  - **What:** smoothing presets for tremor (a stronger, adaptive filter that keeps intent: averaging over time and direction, ignoring tiny reversals), a one-handed layout (the main actions reachable from one side or on a phone pad, S15-T16), sticky modifier keys, larger hit areas, and optional **voice commands** ("undo", "new layer", "brush bigger", "next frame") with a small speech model running on the computer (whisper.cpp or Vosk; nothing sent anywhere; off by default). Break reminders if wanted.
  - **Done when:** a drawing test with simulated tremor gives clean lines, and voice commands work offline on all three systems.

**A fairer deal**
- **S15-T19** No subscription, your files are yours `legal` `infra`
  - **Why:** Adobe's subscription and Procreate's iPad-only limit are real complaints. Saying clearly what Krayumi promises can win people on its own.
  - **What:** write the promises down and keep them (a page on krayumi.com and in the app's About): the `.ppstudio` format documented and open (FORMAT.md published, a reader library under a permissive licence), every feature works offline, no account needed for the app, exports to standard formats always free, Linux, Windows and macOS (and tablets, S13-T01) as equals, and the pricing model (one-time, or free with paid packs) decided by the owner. A check in CI that the app makes no network calls in a solo project (S12-T01 already plans the test).
  - **Done when:** the promises page is live, the format spec and reader are published, and the offline test runs in CI.

- ~~**S15-T20** Creator shop~~: dropped by the owner on 2026-12-17 (#444). Krayumi never sells anything for users or handles their money: creators link their own Patreon, Buy Me a Coffee or PayPal, and supporters pay them directly.

## S16 — Play together: drawing games and Krayumi's own server
Chosen by the owner on 2026-12-01: drawing for fun, together or against one another. **The
games themselves will be specified by the owner later**; this milestone holds the server and
everything the games will share. Today's lobbies (ADR-0008: Competition and Free draw, in the
website's Node server, in-memory rooms, scores graded in the browser) are the starting point.

- **S16-T01** Krayumi's server on a VPS, replacing iroh's relay `server` `infra`
  - **Why:** the owner's decision: one Krayumi server on a VPS takes over from the iroh relay (today iroh's free public relays, with our own `deploy/relay` ready but not running). Games need a server anyway: matchmaking, fair scoring and rankings can't run peer to peer.
  - **What:** an ADR first (ADR-0015), covering: the server (Rust, axum + WebSockets / QUIC; the website's lobby socket moves into it), what it carries (game rooms, matchmaking, presence, friends; drawing together's introduction and relaying instead of iroh-relay), and what that means for drawing together (still direct between apps where possible with the server as the meeting point, or always through the server); end-to-end encryption of shared projects kept either way (the server sees no drawings in private sessions); accounts shared with the website (M7); hosting (#56): the VPS size, a domain (e.g. `play.krayumi.com`), TLS, a systemd service with sandboxing, backups, logs and monitoring, a second region later.
  - **Migration:** the app talks to the new server; old app versions keep working through iroh until a cut-off; the Relay setting (Settings → Drawing together) points at it; `deploy/relay` replaced by `deploy/server`.
  - **Done when:** drawing together and the lobbies both run through the VPS, a load test with 50 rooms of 8 players stays under its budgets, and iroh-relay is retired.

- **S16-T02** Fair scores: grading on the server `server` `grader`
  - **Why:** today each browser grades its own drawing (ADR-0008's known limit), fine among friends but open to cheating with strangers and in rankings.
  - **What:** strokes stream to the server as they're drawn (they already travel as stroke data); the server redraws them with the same engine (native `krayumi-brush`) and grades with the same grader, so scores can't be faked; the browser's own score shows at once and the server's confirms it. Checks for impossible input (strokes too fast or too perfect for a hand, pasted pictures).
  - **Done when:** server and browser scores match on the calibration set, and a doctored score is refused.

- **S16-T03** Matchmaking, ranks and seasons `server` `web` `app`
  - **Why:** playing against strangers needs fair matches, and ranks give a reason to come back.
  - **What:** quick play (join an open game of the chosen mode), ranked play (matched by a rating, Glicko-2, per game mode), private rooms as today; seasons with soft resets; leaderboards (global, friends, weekly); skill tiers matching the practice tiers (Beginner → Hard) so beginners meet beginners.
  - **Done when:** two dozen test players get matched within a set wait, ratings move sensibly over simulated games, and leaderboards update live.

- **S16-T04** Profiles, friends, parties and spectating `server` `web` `app` `design`
  - **What:** a player profile (name, avatar drawn in Krayumi, rank, favourite drawings, badges), friends and invites, parties that queue together, spectating a game (watch live strokes, with a delay in ranked), replays of finished games (S15-T03's player), sharing a game's gallery.
  - **Done when:** friends see each other online, party up, play a ranked game together and others watch it live.

- **S16-T05** Rewards and progress: XP, achievements and cosmetics `server` `design`
  - **Why:** gamified progress keeps people drawing. Rewards must never be pay-to-win.
  - **What:** XP from playing and from practice (lessons, drills, daily challenge, so learning and playing feed one level), achievements (first win, 7-day streak, 100 drawings, every category), cosmetics only (profile frames, cursor trails in drawing together, name colours, studio themes); seasonal rewards; no loot boxes or paid randomness.
  - **Done when:** XP and achievements are awarded the same on the website and in the app, and cosmetics show to other players.

- **S16-T06** Safety for playing with strangers `server` `legal`
  - **Why:** drawings shared with strangers need moderation, and younger players need protection.
  - **What:** the NSFW guard (ref-filters' model, already used by community sharing) on every drawing revealed to strangers, reporting and blocking players, a moderation queue, mutes and bans (ban evasion checks), word filters on names and chat, age settings (no chat with strangers for under-16s by default; guardians' controls), rate limits; terms of use and a privacy update for online play; the community critique rules (ADR-0006) extended.
  - **Done when:** an unsafe drawing is held back before reveal, reports reach the moderation queue, and a banned player can't rejoin ranked.

- **S16-T07** The games: to be specified by the owner `design`
  - **Status:** waiting for the owner's list of games. Each game becomes its own issue (S16-T08 onward) with: players, rules, round flow, scoring (the grader, votes, or both), what the server checks, and which shared parts (S16-T02 to T06) it uses.
  - **Already built and reusable:** Competition (rounds, time limit, reveal, likes, the grader decides) and Free draw (a shared live canvas) from ADR-0008; the daily challenge; timed and gesture sessions.

- **S16-T08** Ten games in one lobby, for friends with a code, in a live collaboration session (the host's app deals and scores): **Sketch It** (one draws a word, the others race to guess it), **Battle** (everyone draws one prompt, then votes), **Telephone** (a drawing passed on without its word), **Spy** (one stroke each; one doesn't know the word), **Memory** (draw a picture from memory; the least like it is out), **Copycat** (copy a picture; the closest wins), **Mashup** (a head, a body and legs by different people), **Flipbook** (draw the next frame of someone else's), **Blind Guide** (one describes a picture, the others draw it unseen), **Finish It** (make something of the same squiggle, then vote). Sketch It can be played in two teams, Battle with a silly rule a round. `drills::precise` scores `app`

### Ideas not chosen (yet)
- **Classroom mode:** a teacher sees every student's canvas in a grid, draws corrections on an overlay and sends out a lesson.

---

## Order and first usable version
- **MVP (≈3 months):** S0 → S1 → S2 → S3, then S7 on your own rough frames (Coach mode).
  A complete hand-drawn animation app with guided cleanup.
- **Full (+≈3 months):** S8 → S9 → S11.
- **Pro parity (after v1.0, sizes not estimated yet):** S13 in its suggested order, then S14.
- **Ahead of the field and play (sizes not estimated yet):** S15 (its first five first) and S16 (the server first; the games once the owner specifies them).

## Risks
| Risk | Plan |
|---|---|
| Memory on tablets with long cuts | Tile dedup, disk tier, view-size playback cache |
| Tauri mobile and pen latency | S0 spikes before committing; fall back to desktop-first if tablets lag |

## Decided (2026-11-21)
- The app is called **Krayumi**. Desktop first; tablets after the pen test (S0-T05).

## Open questions for the owner
1. Should finished animations be shareable back to the website (a gallery)?



