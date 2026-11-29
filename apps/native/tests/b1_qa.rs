//! QA for Phase 7 batch 1 ("Safe to use"): projects from the current app look right and are
//! never damaged.
//!
//! The test projects and their reference pictures come from `tools/native-qa/b1-ref` (the
//! current app's own engine calls, through `brush_wasm::PaintCanvas`; checked against the
//! real current app's canvas by `tools/native-qa/b1.py studio-pixels`):
//!
//! ```sh
//! cargo build --release --offline --manifest-path tools/native-qa/b1-ref/Cargo.toml
//! target/b1-ref/release/b1-ref make /tmp/claude-1000/q7/fx      # (CARGO_TARGET_DIR=target/b1-ref)
//! PP_B1_FIXTURES=/tmp/claude-1000/q7/fx PP_B1_REF=target/b1-ref/release/b1-ref \
//!   env -u DISPLAY -u WAYLAND_DISPLAY dbus-run-session -- \
//!   cargo test --release -p pencilpilot-native --test b1_qa -- --include-ignored --test-threads 1
//! ```
//!
//! - `pixels_cpu` / `pixels_gpu`: every frame of every test project opened through File ▸
//!   Open, the canvas's picture (the engine's CPU picture; the GPU compositor's, read back)
//!   against the reference, ±1 a channel.
//! - `roundtrip_untouched`: opened and saved as a copy with nothing changed: every layer's
//!   settings, group, drawing, mask, line data, the stroke log, sound, the timeline and the
//!   app's `extra` the same, byte for byte; and the copy opened as the current app opens it
//!   draws the same frames.
//! - `roundtrip_painted`: a stroke on a line layer, on a plain layer with editable strokes, on
//!   a masked layer in a group and on an alpha-locked clipped layer, then saved: only those
//!   drawings changed; the editable strokes the file keeps redraw exactly what it shows
//!   (`b1-ref strokes`: the current app redraws from them); the current app shows what the
//!   native app showed; alpha lock held.
//!
//! `PP_QA_OUT` = a folder for the measurements (`b1-*.json`) and pictures of what differed.

#![cfg(target_os = "linux")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use pencilpilot_native::shell::engine::{Engine, Phase, Sample, files};
use pencilpilot_native::state::{Action, State, Tool};
use ppstudio::Project;
use serde_json::{Value, json};

fn out_dir() -> PathBuf {
    let d = std::env::var_os("PP_QA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("pp-b1-qa-{}", std::process::id())));
    let _ = std::fs::create_dir_all(&d);
    d
}

fn init() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let d = out_dir();
        // (the tests run on one thread: --test-threads 1)
        unsafe {
            std::env::set_var("XDG_CONFIG_HOME", d.join("config"));
            std::env::set_var("XDG_STATE_HOME", d.join("state"));
            std::env::set_var("PENCILPILOT_NO_SYSTEM_WINDOWS", "1");
            std::env::set_var("PENCILPILOT_NO_SOUND", "1");
            std::env::set_var("PENCILPILOT_RELAY", "off");
        }
    });
}

/// The test projects (`b1-ref make`'s folder): (project, its reference frames).
fn fixtures() -> Vec<(PathBuf, PathBuf)> {
    let Some(d) = std::env::var_os("PP_B1_FIXTURES").map(PathBuf::from) else {
        eprintln!("PP_B1_FIXTURES not set: nothing to check");
        return Vec::new();
    };
    let mut v: Vec<(PathBuf, PathBuf)> = std::fs::read_dir(&d)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "ppstudio"))
        .map(|p| {
            let stem = p.file_stem().unwrap().to_owned();
            (p, d.join(stem))
        })
        .filter(|(_, r)| r.join("frames.json").exists())
        .collect();
    v.sort();
    v
}

fn answer(p: Option<&Path>) {
    unsafe {
        std::env::set_var(
            "PENCILPILOT_DIALOG_ANSWER",
            p.map(|p| p.as_os_str().to_owned()).unwrap_or_default(),
        )
    };
}

fn settle(
    e: &mut Engine,
    s: &mut State,
    limit: Duration,
    done: impl Fn(&Engine, &State) -> bool,
) -> bool {
    let t = Instant::now();
    loop {
        e.tick(s, Instant::now());
        let _ = e.picture(s);
        if done(e, s) {
            return true;
        }
        if t.elapsed() > limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// A new engine with `path` opened through File ▸ Open (as the app opens it).
fn open(path: &Path) -> (Engine, State) {
    init();
    let mut s = State::demo();
    s.onion = false;
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    settle(&mut e, &mut s, Duration::from_millis(50), |_, _| false);
    let m = Project::peek(path).expect("the test project").0;
    answer(Some(path));
    let id = s.doc_id;
    assert!(e.apply(&mut s, &Action::File(files::OPEN.into())));
    let ok = settle(&mut e, &mut s, Duration::from_secs(60), |e, s| {
        s.doc_id != id && e.painter.width() == m.canvas.width && !s.project.saving
    });
    answer(None);
    assert!(ok, "{} didn't open: {}", path.display(), s.project.note);
    s.onion = false;
    (e, s)
}

fn go_to(e: &mut Engine, s: &mut State, f: u32) {
    e.apply(s, &Action::GoToFrame(f));
    // (drawings not showing are decoded when shown)
    settle(e, s, Duration::from_millis(30), |_, _| false);
}

/// The picture the canvas shows now (CPU), RGBA.
fn shown(e: &mut Engine, s: &State) -> Vec<u8> {
    match e.picture(s) {
        Some((p, _)) => p.to_vec(),
        None => e.painter.rgba().to_vec(),
    }
}

fn read_png(path: &Path) -> (Vec<u8>, u32, u32) {
    let d = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
    let mut r = d.read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    (buf, info.width, info.height)
}

fn save_png(path: &Path, rgba: &[u8], w: u32, h: u32) {
    let f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut enc = png::Encoder::new(f, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    enc.write_header().unwrap().write_image_data(rgba).unwrap();
}

/// RGB against the reference (alpha left out): the largest difference, channels over 1,
/// where the largest is.
fn diff(a: &[u8], b: &[u8], w: u32) -> (u8, usize, (u32, u32)) {
    let (mut worst, mut n, mut at) = (0u8, 0usize, (0, 0));
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        if i % 4 == 3 {
            continue;
        }
        let d = x.abs_diff(*y);
        if d > 1 {
            n += 1;
        }
        if d > worst {
            worst = d;
            let p = (i / 4) as u32;
            at = (p % w, p / w);
        }
    }
    (worst, n, at)
}

/// A picture of where two differ (white: the same; red: more than 1).
fn diff_png(path: &Path, a: &[u8], b: &[u8], w: u32, h: u32) {
    let mut out = vec![255u8; a.len()];
    for (i, (pa, pb)) in a.chunks(4).zip(b.chunks(4)).enumerate() {
        let d = (0..3).map(|c| pa[c].abs_diff(pb[c])).max().unwrap();
        if d > 1 {
            out[i * 4..i * 4 + 4].copy_from_slice(&[255, 255 - d, 0, 255]);
        }
    }
    save_png(path, &out, w, h);
}

fn reference_frames(dir: &Path) -> usize {
    let v: Value =
        serde_json::from_slice(&std::fs::read(dir.join("frames.json")).unwrap()).unwrap();
    v["frames"].as_u64().unwrap() as usize
}

/// Every frame of every test project against its reference; `picture` makes the canvas's
/// picture. Writes `b1-<name>.json`.
fn pixels(name: &str, mut picture: impl FnMut(&mut Engine, &mut State) -> Option<Vec<u8>>) {
    let d = out_dir();
    let mut report = Vec::new();
    let mut worst_all = 0u8;
    let fx = fixtures();
    assert!(!fx.is_empty(), "no test projects (PP_B1_FIXTURES)");
    for (project, refs) in fx {
        let stem = project.file_stem().unwrap().to_string_lossy().to_string();
        let t = Instant::now();
        let (mut e, mut s) = open(&project);
        let open_ms = t.elapsed().as_secs_f64() * 1e3;
        let n = reference_frames(&refs);
        let mut rows = Vec::new();
        if s.frames as usize != n {
            rows.push(json!({"length": [s.frames, n]}));
            worst_all = 255;
        }
        for f in 0..n.min(s.frames as usize) {
            go_to(&mut e, &mut s, f as u32);
            let Some(got) = picture(&mut e, &mut s) else {
                rows.push(json!({"frame": f, "skipped": "no GPU"}));
                continue;
            };
            let (want, w, h) = read_png(&refs.join(format!("frame-{f}.png")));
            if got.len() != want.len() {
                rows.push(json!({"frame": f, "size": [got.len(), want.len()]}));
                worst_all = 255;
                continue;
            }
            let (worst, over, at) = diff(&got, &want, w);
            if worst > 1 {
                save_png(&d.join(format!("{name}-{stem}-{f}.png")), &got, w, h);
                diff_png(
                    &d.join(format!("{name}-{stem}-{f}-diff.png")),
                    &got,
                    &want,
                    w,
                    h,
                );
            }
            worst_all = worst_all.max(worst);
            rows.push(json!({"frame": f, "maxDiff": worst, "channelsOver1": over, "worstAt": [at.0, at.1]}));
        }
        report.push(json!({"project": stem, "openMs": open_ms, "frames": rows}));
    }
    let v = json!({"maxDiff": worst_all, "projects": report});
    std::fs::write(d.join(format!("b1-{name}.json")), v.to_string()).unwrap();
    eprintln!("{name}: {v}");
    assert!(
        worst_all <= 1,
        "{name}: pictures differ from the current app's by up to {worst_all}: {v}"
    );
}

#[test]
#[ignore]
fn pixels_cpu() {
    pixels("pixels-cpu", |e, s| Some(shown(e, s)));
}

#[test]
#[ignore]
fn pixels_gpu() {
    init();
    let g = match pencilpilot_gpu::Gpu::new() {
        Ok(g) => g,
        Err(err) => {
            eprintln!("skipped: no GPU ({err})");
            return;
        }
    };
    let mut comp: Option<(u32, u32, pencilpilot_gpu::Compositor)> = None;
    let mut fallbacks = 0;
    pixels("pixels-gpu", |e, s| {
        let (w, h) = (e.painter.width(), e.painter.height());
        if comp.as_ref().is_none_or(|c| (c.0, c.1) != (w, h)) {
            comp = Some((
                w,
                h,
                pencilpilot_gpu::Compositor::new(&g, w, h, brush::srgb_table(), 512 << 20).unwrap(),
            ));
        }
        let c = &mut comp.as_mut().unwrap().2;
        e.tick(s, Instant::now());
        if let pencilpilot_native::shell::engine::frames::gpu::Pic::Cpu(_) = e.picture_gpu(s, &g, c)
        {
            fallbacks += 1;
        }
        Some(c.read_back(&g).expect("read back"))
    });
    eprintln!("pixels-gpu: {fallbacks} frames fell back to the CPU");
}

// ------------------------------------------------------------------------------------------
// round trips

/// Save as `to` (File ▸ Save as…).
fn save_as(e: &mut Engine, s: &mut State, to: &Path) {
    let _ = std::fs::remove_file(to);
    answer(Some(to));
    assert!(e.apply(s, &Action::File(files::SAVE_AS.into())));
    let ok = settle(e, s, Duration::from_secs(120), |_, s| {
        !s.project.saving && !s.project.unsaved && to.exists()
    });
    answer(None);
    assert!(ok, "Save as never finished: {}", s.project.note);
}

/// What differs between two project files, in all a file keeps except `changed` drawings
/// (by name: their tiles and line data may differ). Layer ids may differ: layers are matched
/// by position (the files' order, bottom first).
fn file_diffs(a: &Project, b: &Project, changed: &[String], notes: &mut Vec<Value>) -> Vec<Value> {
    let (ma, mb) = (&a.manifest, &b.manifest);
    let mut bad = Vec::new();
    if ma.canvas != mb.canvas {
        bad.push(json!({"canvas": [format!("{:?}", ma.canvas), format!("{:?}", mb.canvas)]}));
    }
    if ma.layers.len() != mb.layers.len() {
        bad.push(json!({"layers": [ma.layers.len(), mb.layers.len()]}));
        return bad;
    }
    let ids: BTreeMap<u32, u32> = ma
        .layers
        .iter()
        .zip(&mb.layers)
        .map(|(x, y)| (x.id, y.id))
        .collect();
    let gid: BTreeMap<u32, &ppstudio::Group> = mb.groups.iter().map(|g| (g.id, g)).collect();
    for (x, y) in ma.layers.iter().zip(&mb.layers) {
        let mut y2 = y.clone();
        y2.id = x.id;
        y2.group = x.group;
        if *x != y2 {
            // a line layer painted on with a brush may become a plain one (noted)
            let mut y3 = y2.clone();
            y3.lines = x.lines;
            if !changed.is_empty() && *x == y3 {
                notes.push(json!({"layer": x.name, "lines": [x.lines, y.lines]}));
            } else {
                bad.push(json!({"layer": x.name, "was": serde_json::to_value(x).unwrap(), "now": serde_json::to_value(y).unwrap()}));
            }
        }
        let ga = ma.groups.iter().find(|g| g.id == x.group);
        let gb = gid.get(&y.group).copied();
        if ga.map(|g| (&g.name, g.visible, g.opacity))
            != gb.map(|g| (&g.name, g.visible, g.opacity))
        {
            bad.push(json!({"layer": x.name, "group": [format!("{ga:?}"), format!("{gb:?}")]}));
        }
    }
    if ma.groups.len() != mb.groups.len() {
        bad.push(json!({"groups": [ma.groups.len(), mb.groups.len()]}));
    }
    // drawings: the same tiles (hashes) and masks. A file without scenes (one frame, "L<id>"
    // drawings) may come back as an animation of one frame ("D<n>", as the current app saves
    // it too): its drawings are matched through what each layer shows on frame 0.
    let still = ma.timeline.scenes.is_empty();
    let mut pairs: Vec<(String, String)> = Vec::new();
    if still {
        let (fa, fb) = (&ma.timeline.frames[0], &mb.timeline.frames[0]);
        for (la, lb) in ids.iter() {
            match (fa.cels.get(la), fb.cels.get(lb)) {
                (Some(x), Some(y)) => pairs.push((x.clone(), y.clone())),
                (None, None) => {}
                // an adjustment layer's cel (no pixels, its mask) may come back as its mask
                // kept with the layer (`layerMasks`), as the current app saves it now
                (Some(x), None) if ma.layers.iter().any(|l| l.id == *la && l.adjust.is_some()) => {
                    let (rgba, mask) = a.drawing(x).unwrap();
                    let now = b.layer_mask(*lb).unwrap();
                    if rgba.iter().any(|&v| v != 0) || mask != now {
                        bad.push(json!({"adjustmentMask": [la, x, mask.is_some(), now.is_some()]}));
                    } else {
                        notes.push(json!({"adjustmentCelToLayerMask": [la, x]}));
                    }
                }
                (x, y) => bad.push(json!({"frame0": [la, x, y]})),
            }
        }
    } else {
        let na: Vec<&String> = ma.drawings.keys().collect();
        let nb: Vec<&String> = mb.drawings.keys().collect();
        if na != nb {
            bad.push(json!({"drawingNames": [na, nb]}));
        }
        pairs = ma.drawings.keys().map(|n| (n.clone(), n.clone())).collect();
    }
    for (n, m) in &pairs {
        let (Some(da), Some(db)) = (ma.drawings.get(n), mb.drawings.get(m)) else {
            bad.push(json!({"drawing": n, "missing": m}));
            continue;
        };
        let mut ta: Vec<_> = da
            .tiles
            .iter()
            .map(|t| (t.x, t.y, t.hash.clone()))
            .collect();
        let mut tb: Vec<_> = db
            .tiles
            .iter()
            .map(|t| (t.x, t.y, t.hash.clone()))
            .collect();
        ta.sort();
        tb.sort();
        if ta != tb && !changed.contains(n) {
            bad.push(json!({"drawing": n, "tiles": [ta.len(), tb.len()]}));
        }
        let key = |m: &Option<Vec<ppstudio::TileRef>>| {
            m.as_ref().map(|v| {
                let mut k: Vec<_> = v.iter().map(|t| (t.x, t.y, t.hash.clone())).collect();
                k.sort();
                k
            })
        };
        if key(&da.mask) != key(&db.mask) {
            bad.push(json!({"drawing": n, "mask": [da.mask.as_ref().map(Vec::len), db.mask.as_ref().map(Vec::len)]}));
        }
        if a.lines.get(n) != b.lines.get(m) && !changed.contains(n) {
            bad.push(json!({"lines": n, "was": a.lines.get(n).map(Vec::len), "now": b.lines.get(m).map(Vec::len)}));
        }
    }
    for n in b.lines.keys() {
        if !pairs.iter().any(|(_, m)| m == n) {
            bad.push(json!({"lines": n, "new": "line data for a drawing the file didn't have"}));
        }
    }
    if !still {
        // the timeline, with layer ids mapped; tracks with no exposures left out (an
        // adjustment layer's: the current app writes none) and noted
        let mut ta = ma.timeline.clone();
        let mut tb = mb.timeline.clone();
        let map =
            |m: &BTreeMap<u32, Vec<ppstudio::Exposure>>| -> BTreeMap<u32, Vec<ppstudio::Exposure>> {
                m.iter()
                    .map(|(k, v)| (*ids.get(k).unwrap_or(k), v.clone()))
                    .collect()
            };
        for c in ta.scenes.iter_mut().flat_map(|s| s.cuts.iter_mut()) {
            c.tracks = map(&c.tracks);
        }
        let mut empty = 0;
        for c in tb.scenes.iter_mut().flat_map(|s| s.cuts.iter_mut()) {
            let n = c.tracks.len();
            c.tracks.retain(|_, v| !v.is_empty());
            empty += n - c.tracks.len();
        }
        if empty > 0 {
            notes.push(json!({"emptyTracksAdded": empty}));
        }
        for f in ta.frames.iter_mut() {
            f.cels = f
                .cels
                .iter()
                .map(|(k, v)| (*ids.get(k).unwrap_or(k), v.clone()))
                .collect();
        }
        ta.static_layers = ta
            .static_layers
            .iter()
            .map(|k| *ids.get(k).unwrap_or(k))
            .collect();
        if ta != tb {
            bad.push(json!({"timeline": [serde_json::to_value(&ta).unwrap(), serde_json::to_value(&tb).unwrap()]}));
        }
    }
    let mut ea = ma.extra.clone();
    let mut eb = mb.extra.clone();
    // (what the app may well set on every save: the view's place)
    for e in [&mut ea, &mut eb] {
        if let Some(o) = e.as_object_mut() {
            for k in [
                "frame", "scene", "cut", "color", "size", "brushId", "opacity",
            ] {
                o.remove(k);
            }
        }
    }
    // every key the file had, as it had it; keys of the native app's own added are noted
    if let (Some(oa), Some(ob)) = (ea.as_object(), eb.as_object()) {
        for (k, v) in oa {
            if ob.get(k) != Some(v) {
                bad.push(json!({"extra": k, "was": v, "now": ob.get(k)}));
            }
        }
        let added: Vec<&String> = ob.keys().filter(|k| !oa.contains_key(*k)).collect();
        if !added.is_empty() {
            notes.push(json!({"extraAdded": added}));
        }
    } else if ea != eb {
        bad.push(json!({"extra": [ea, eb]}));
    }
    if a.strokes != b.strokes {
        bad.push(json!({"strokes": [a.strokes.len(), b.strokes.len()]}));
    }
    if a.audio != b.audio {
        bad.push(json!({"audio": [a.audio.len(), b.audio.len()]}));
    }
    if a.fonts != b.fonts || ma.fonts != mb.fonts {
        bad.push(json!({"fonts": "differ"}));
    }
    if a.references != b.references || ma.references != mb.references {
        bad.push(json!({"references": "differ"}));
    }
    if a.timelapse != b.timelapse || ma.timelapse != mb.timelapse {
        bad.push(json!({"timelapse": [a.timelapse.len(), b.timelapse.len()]}));
    }
    // (a save after painting has the layer painted on last active)
    if changed.is_empty()
        && ma.active_layer != 0
        && ids.get(&ma.active_layer) != Some(&mb.active_layer)
    {
        bad.push(json!({"activeLayer": [ma.active_layer, mb.active_layer]}));
    }
    bad
}

fn b1_ref() -> Option<PathBuf> {
    std::env::var_os("PP_B1_REF").map(PathBuf::from)
}

/// `b1-ref frames <project> <out>`: the project's frames as the current app shows them.
fn app_frames(project: &Path, out: &Path) -> Option<usize> {
    let r = b1_ref()?;
    let o = Command::new(r)
        .arg("frames")
        .arg(project)
        .arg(out)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "b1-ref frames: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    Some(reference_frames(out))
}

fn app_strokes(project: &Path) -> Option<Value> {
    let r = b1_ref()?;
    let o = Command::new(r)
        .arg("strokes")
        .arg(project)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "b1-ref strokes: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    Some(serde_json::from_slice(&o.stdout).unwrap())
}

#[test]
#[ignore]
fn roundtrip_untouched() {
    let d = out_dir();
    let mut report = Vec::new();
    let mut failed = false;
    for (project, refs) in fixtures() {
        let stem = project.file_stem().unwrap().to_string_lossy().to_string();
        let (mut e, mut s) = open(&project);
        let to = d.join(format!("{stem}-untouched.ppstudio"));
        save_as(&mut e, &mut s, &to);
        drop(e);
        let (a, b) = (
            Project::open(&project).unwrap(),
            Project::open(&to).unwrap(),
        );
        let mut notes = Vec::new();
        let diffs = file_diffs(&a, &b, &[], &mut notes);
        // the copy as the current app opens it: the same frames
        let mut frames = Value::Null;
        if let Some(n) = app_frames(&to, &d.join(format!("{stem}-untouched-app"))) {
            let mut rows = Vec::new();
            for f in 0..n {
                let (x, w, _) = read_png(&refs.join(format!("frame-{f}.png")));
                let (y, _, _) = read_png(&d.join(format!("{stem}-untouched-app/frame-{f}.png")));
                let (worst, ..) = diff(&x, &y, w);
                failed |= worst > 0;
                rows.push(worst);
            }
            frames = json!(rows);
        }
        failed |= !diffs.is_empty();
        report.push(
            json!({"project": stem, "diffs": diffs, "notes": notes, "appFramesMaxDiff": frames}),
        );
    }
    let v = json!(report);
    std::fs::write(d.join("b1-roundtrip-untouched.json"), v.to_string()).unwrap();
    eprintln!("roundtrip untouched: {v}");
    assert!(!failed, "a save changed what it shouldn't: {v}");
}

/// The interface's index (top first) of the layer named `name`.
fn layer_at(s: &State, name: &str) -> usize {
    s.layers
        .iter()
        .position(|l| l.name == name)
        .unwrap_or_else(|| panic!("no layer {name}"))
}

/// A brush stroke across (x0, y) → (x1, y) on the active layer, canvas pixels.
fn stroke(e: &mut Engine, s: &mut State, x0: f32, x1: f32, y: f32, size: f32) {
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(size);
    let n = 60u32;
    for i in 0..=n {
        let ph = match i {
            0 => Phase::Down,
            i if i == n => Phase::Up,
            _ => Phase::Move,
        };
        let p = Sample {
            x: x0 + (x1 - x0) * i as f32 / n as f32,
            y: y + (i as f32 * 0.3).sin() * 8.0,
            pressure: 0.9,
            tilt: (0.0, 0.0),
            ms: i * 4,
        };
        e.pointer(s, ph, p);
    }
    settle(e, s, Duration::from_millis(20), |_, _| false);
}

#[test]
#[ignore]
fn roundtrip_painted() {
    let d = out_dir();
    let mut report = Vec::new();
    let mut failed = Vec::new();
    for (project, _) in fixtures() {
        let stem = project.file_stem().unwrap().to_string_lossy().to_string();
        if !stem.contains("anim") {
            continue;
        }
        let a = Project::open(&project).unwrap();
        let (mut e, mut s) = open(&project);
        let k = e.painter.width() as f32 / 1920.0;
        go_to(&mut e, &mut s, 0);
        // which drawing each layer shows on frame 0 (the file's names)
        let shows = |name: &str| -> String {
            let l = a.manifest.layers.iter().find(|l| l.name == name).unwrap();
            a.manifest.timeline.frames[0].cels[&l.id].clone()
        };
        let targets = ["Ink", "Colour", "Body", "Shade"];
        let mut changed = Vec::new();
        let mut painted = Vec::new();
        for name in targets {
            s.active_layer = layer_at(&s, name);
            // (a pick in the panel reaches the engine on the next pass, before any pen)
            settle(&mut e, &mut s, Duration::from_millis(20), |_, _| false);
            let before = shown(&mut e, &s);
            let layers_before: Vec<(String, Vec<u8>)> = e
                .painter
                .layers()
                .iter()
                .map(|l| (l.props.name.clone(), e.painter.layer_rgba(l.id)))
                .collect();
            stroke(&mut e, &mut s, 560.0 * k, 1300.0 * k, 560.0 * k, 24.0 * k);
            let after = shown(&mut e, &s);
            let moved = before != after;
            // which layers' pixels the stroke changed (it should be the one picked)
            let took: Vec<String> = layers_before
                .iter()
                .filter(|(n, px)| {
                    e.painter
                        .layers()
                        .iter()
                        .find(|l| &l.props.name == n)
                        .is_some_and(|l| e.painter.layer_rgba(l.id) != *px)
                })
                .map(|(n, _)| n.clone())
                .collect();
            if took != [name] {
                failed.push(format!(
                    "{stem}: a stroke with {name} picked changed the layers {took:?}"
                ));
            }
            painted.push(json!({"layer": name, "pictureChanged": moved, "layersChanged": took}));
            if !moved {
                failed.push(format!(
                    "{stem}: a stroke on {name} changed nothing on the canvas"
                ));
            }
            changed.push(shows(name));
        }
        let native_pic = shown(&mut e, &s);
        let to = d.join(format!("{stem}-painted.ppstudio"));
        save_as(&mut e, &mut s, &to);
        let b = Project::open(&to).unwrap();
        let mut notes = Vec::new();
        let diffs = file_diffs(&a, &b, &changed, &mut notes);
        if !diffs.is_empty() {
            failed.push(format!(
                "{stem}: more changed than the painted drawings: {diffs:?}"
            ));
        }
        // the painted drawings did change
        for n in &changed {
            if a.manifest.drawings.get(n).map(|x| &x.tiles)
                == b.manifest.drawings.get(n).map(|x| &x.tiles)
            {
                failed.push(format!(
                    "{stem}: drawing {n} was painted but saved as it was"
                ));
            }
        }
        // alpha lock: the Shade drawing has paint only where it had some
        let sh = shows("Shade");
        let (was, _) = a.drawing(&sh).unwrap();
        let (now, _) = b.drawing(&sh).unwrap();
        let grew = was
            .chunks(4)
            .zip(now.chunks(4))
            .filter(|(x, y)| x[3] == 0 && y[3] > 0)
            .count();
        if grew > 0 {
            failed.push(format!(
                "{stem}: alpha lock: {grew} pixels of Shade got paint where it had none"
            ));
        }
        // the editable strokes the file keeps: the current app redraws exactly what it shows
        let strokes = app_strokes(&to);
        if let Some(st) = &strokes {
            for r in st["drawings"].as_array().unwrap() {
                let n = r["pixelsThatWouldChange"].as_i64().unwrap_or(-1);
                if n != 0
                    || r["plainWithoutBase"].as_bool() == Some(true)
                    || r.get("error").is_some()
                {
                    failed.push(format!("{stem}: stale editable strokes: {r}"));
                }
            }
        }
        // what the current app shows of the file = what the native app showed
        // (as the native app shows the file it saved, opened again: what it showed before
        // saving went through the file's 8 bits since)
        let mut app_vs_native = Value::Null;
        let app_dir = d.join(format!("{stem}-painted-app"));
        let (before_save, w0) = (native_pic.clone(), e.painter.width());
        drop(e);
        let (mut e2, mut s2) = open(&to);
        go_to(&mut e2, &mut s2, 0);
        let native_pic = shown(&mut e2, &s2);
        drop(e2);
        let (saved_vs_shown, ..) = diff(&before_save, &native_pic, w0);
        if app_frames(&to, &app_dir).is_some() {
            let (x, w, h) = read_png(&app_dir.join("frame-0.png"));
            let (worst, over, at) = diff(&native_pic, &x, w);
            if worst > 1 {
                save_png(
                    &d.join(format!("{stem}-painted-native.png")),
                    &native_pic,
                    w,
                    h,
                );
                diff_png(
                    &d.join(format!("{stem}-painted-diff.png")),
                    &native_pic,
                    &x,
                    w,
                    h,
                );
                failed.push(format!(
                    "{stem}: the current app shows the saved file differently (up to {worst})"
                ));
            }
            app_vs_native = json!({"maxDiff": worst, "channelsOver1": over, "worstAt": [at.0, at.1],
                "nativeBeforeSaveVsReopenedMaxDiff": saved_vs_shown});
        }
        report.push(
            json!({"project": stem, "painted": painted, "drawings": changed, "diffs": diffs,
            "alphaLockGrew": grew, "notes": notes, "strokes": strokes, "appVsNative": app_vs_native,
            "layersNow": b.manifest.layers.iter().filter(|l| targets.contains(&l.name.as_str()))
                .map(|l| json!({"name": l.name, "lines": l.lines})).collect::<Vec<_>>()}),
        );
    }
    let v = json!({"projects": report, "failed": failed});
    std::fs::write(d.join("b1-roundtrip-painted.json"), v.to_string()).unwrap();
    eprintln!("roundtrip painted: {v}");
    assert!(failed.is_empty(), "{failed:#?}");
}

/// The GPU's picture against the CPU's (±1) while editing the 1080p animation: strokes on
/// styled layers (an outer glow, a drop shadow in a faded group), on a masked layer and its
/// mask, frames changed and changed back (styled pixels kept across a frame's rest), undo and
/// redo. Two engines get the same edits: one only ever composites on the GPU (as the window
/// does, every tick), the other only on the CPU. Compared at once and once the frame rests.
#[test]
#[ignore]
fn gpu_follows_edits() {
    init();
    let g = match pencilpilot_gpu::Gpu::new() {
        Ok(g) => g,
        Err(err) => {
            eprintln!("skipped: no GPU ({err})");
            return;
        }
    };
    let Some((project, _)) = fixtures().into_iter().find(|(p, _)| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy() == "b1-anim-1080.ppstudio")
    }) else {
        eprintln!("no b1-anim-1080 test project");
        return;
    };
    let (mut ec, mut sc) = open(&project);
    let (mut eg, mut sg) = open(&project);
    let (w, h) = (eg.painter.width(), eg.painter.height());
    let mut comp =
        pencilpilot_gpu::Compositor::new(&g, w, h, brush::srgb_table(), 512 << 20).unwrap();
    let d = out_dir();
    let mut rows = Vec::new();
    let mut worst_all = 0u8;
    let mut falls = 0;
    // the GPU engine's ticks: as the window's, a GPU picture each
    let gpu_run =
        |e: &mut Engine, s: &mut State, comp: &mut pencilpilot_gpu::Compositor, ms: u64| -> bool {
            let t = Instant::now();
            loop {
                e.tick(s, Instant::now());
                let on = matches!(
                    e.picture_gpu(s, &g, comp),
                    pencilpilot_native::shell::engine::frames::gpu::Pic::Gpu(_)
                );
                if t.elapsed() >= Duration::from_millis(ms) {
                    return on;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        };
    type Edit = Box<dyn Fn(&mut Engine, &mut State)>;
    let k = w as f32 / 1920.0;
    let pick = |name: &'static str| -> Edit {
        Box::new(move |_e: &mut Engine, s: &mut State| s.active_layer = layer_at(s, name))
    };
    let paint = |x0: f32, x1: f32, y: f32, size: f32| -> Edit {
        Box::new(move |e: &mut Engine, s: &mut State| {
            s.tool = Tool::Brush;
            s.brush_id = "deevad-liner".into();
            s.set_brush_px(size * k);
            let n = 60u32;
            for i in 0..=n {
                let ph = match i {
                    0 => Phase::Down,
                    i if i == n => Phase::Up,
                    _ => Phase::Move,
                };
                e.pointer(
                    s,
                    ph,
                    Sample {
                        x: (x0 + (x1 - x0) * i as f32 / n as f32) * k,
                        y: (y + (i as f32 * 0.3).sin() * 8.0) * k,
                        pressure: 0.9,
                        tilt: (0.0, 0.0),
                        ms: i * 4,
                    },
                );
            }
        })
    };
    let act = |a: Action| -> Edit {
        Box::new(move |e: &mut Engine, s: &mut State| {
            e.apply(s, &a);
        })
    };
    let edit_mask = || {
        act(Action::Other(
            pencilpilot_native::shell::engine::frames::ops::EDIT_MASK.into(),
        ))
    };
    let steps: Vec<(String, Vec<Edit>)> = vec![
        ("opened".into(), vec![]),
        (
            "stroke on Glow FX (glow + outline)".into(),
            vec![pick("Glow FX"), paint(1200.0, 1700.0, 300.0, 20.0)],
        ),
        (
            "stroke on Shadowed (shadow, faded group)".into(),
            vec![pick("Shadowed"), paint(1200.0, 1700.0, 840.0, 20.0)],
        ),
        (
            "stroke on Body (masked, group)".into(),
            vec![pick("Body"), paint(1200.0, 1700.0, 560.0, 20.0)],
        ),
        (
            "stroke on Body's mask".into(),
            vec![
                pick("Body"),
                edit_mask(),
                paint(600.0, 1300.0, 480.0, 40.0),
                edit_mask(),
            ],
        ),
        ("frame 3".into(), vec![act(Action::GoToFrame(3))]),
        ("frame 6".into(), vec![act(Action::GoToFrame(6))]),
        ("frame 0".into(), vec![act(Action::GoToFrame(0))]),
        ("frame 5".into(), vec![act(Action::GoToFrame(5))]),
        ("frame 0 again".into(), vec![act(Action::GoToFrame(0))]),
        ("undo".into(), vec![act(Action::Undo)]),
        ("undo 2".into(), vec![act(Action::Undo)]),
        ("redo".into(), vec![act(Action::Redo)]),
    ];
    for (label, edits) in &steps {
        for f in edits {
            f(&mut ec, &mut sc);
            settle(&mut ec, &mut sc, Duration::from_millis(10), |_, _| false);
            f(&mut eg, &mut sg);
            gpu_run(&mut eg, &mut sg, &mut comp, 10);
        }
        for (when, wait) in [("now", 1u64), ("rested", 200)] {
            settle(&mut ec, &mut sc, Duration::from_millis(wait), |_, _| false);
            let on = gpu_run(&mut eg, &mut sg, &mut comp, wait);
            falls += usize::from(!on);
            let gp = comp.read_back(&g).expect("read back");
            let cpu = shown(&mut ec, &sc);
            let (worst, over, at) = diff(&gp, &cpu, w);
            if worst > 1 {
                let l = label.replace(' ', "-");
                save_png(&d.join(format!("gpu-edits-{l}-{when}.png")), &gp, w, h);
                diff_png(
                    &d.join(format!("gpu-edits-{l}-{when}-diff.png")),
                    &gp,
                    &cpu,
                    w,
                    h,
                );
            }
            worst_all = worst_all.max(worst);
            rows.push(
                json!({"step": label, "when": when, "onGpu": on, "maxDiff": worst,
                "channelsOver1": over, "worstAt": [at.0, at.1]}),
            );
        }
    }
    let v = json!({"maxDiff": worst_all, "cpuFallbacks": falls, "steps": rows});
    std::fs::write(d.join("b1-gpu-edits.json"), v.to_string()).unwrap();
    eprintln!("gpu follows edits: {v}");
    assert!(
        worst_all <= 1,
        "the GPU's picture differs from the CPU's: {v}"
    );
}
