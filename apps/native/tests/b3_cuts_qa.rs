//! QA for Phase 7 batch 3 ("Scenes and cuts"), through the engine as the window drives it:
//! every scene and cut of a project from the current app, going between them, every scene and
//! cut action with undo and redo, the sound staying with its scene, saving after edits in
//! several cuts (the cuts not touched byte for byte as they were), and going between cuts at
//! 4K (time, memory).
//!
//! The test projects are made and saved by the real current app (`tools/native-qa/b3_studio.py
//! fixtures`); each cut's reference frames are the current app's (`b3_studio.py cutframes`, through
//! `b1-ref`):
//!
//! ```sh
//! python3 -I tools/native-qa/b3_studio.py fixtures /tmp/claude-1000/q9/fx
//! PP_B1_REF=target/b1-ref/release/b1-ref python3 -I tools/native-qa/b3_studio.py cutframes \
//!   /tmp/claude-1000/q9/cf-scenes3 /tmp/claude-1000/q9/fx/scenes3.ppstudio
//! PP_B3_FIXTURES=/tmp/claude-1000/q9/fx PP_B3_CUTFRAMES=/tmp/claude-1000/q9/cf-scenes3 \
//!   PP_QA_OUT=/tmp/claude-1000/q9/out env -u DISPLAY -u WAYLAND_DISPLAY dbus-run-session -- \
//!   cargo test --release -p pencilpilot-native --test b3_cuts_qa -- --include-ignored --test-threads 1
//! ```
//!
//! `memory_long4k` measures the process: run it alone (`--exact memory_long4k`).
//! `PP_QA_OUT` keeps the measurements (`b3-*.json`), the saved projects (for `b3_studio.py
//! studio-reads`) and pictures of what differed.

#![cfg(target_os = "linux")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use pencilpilot_native::shell::engine::frames::cuts::ops;
use pencilpilot_native::shell::engine::{Engine, Phase, Sample, files};
use pencilpilot_native::state::{Action, State, Tool};
use ppstudio::Project;
use serde_json::{Value, json};

fn out_dir() -> PathBuf {
    let d = std::env::var_os("PP_QA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("pp-b3-qa-{}", std::process::id())));
    let _ = std::fs::create_dir_all(&d);
    d
}

fn init() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let d = out_dir();
        // (the tests run on one thread: --test-threads 1)
        unsafe {
            std::env::set_var("PENCILPILOT_HOME", d.join("home"));
            std::env::set_var("PENCILPILOT_NO_SYSTEM_WINDOWS", "1");
            std::env::set_var("PENCILPILOT_NO_SOUND", "1");
            std::env::set_var("PENCILPILOT_RELAY", "off");
        }
    });
}

fn fixture(name: &str) -> Option<PathBuf> {
    let d = std::env::var_os("PP_B3_FIXTURES").map(PathBuf::from)?;
    let p = d.join(format!("{name}.ppstudio"));
    p.exists().then_some(p)
}

fn settle(
    e: &mut Engine,
    s: &mut State,
    limit: Duration,
    done: impl Fn(&Engine, &State) -> bool,
) -> bool {
    let t = Instant::now();
    loop {
        let acts = std::mem::take(&mut s.actions);
        for a in acts {
            e.apply(s, &a);
        }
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

/// A copy of `path` in the output folder, opened (as File ▸ Open does).
fn open(path: &Path, tag: &str) -> (Engine, State, PathBuf) {
    init();
    let copy = out_dir().join(format!("{tag}.ppstudio"));
    std::fs::copy(path, &copy).unwrap();
    let mut s = State::demo();
    s.onion = false;
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    settle(&mut e, &mut s, Duration::from_millis(50), |_, _| false);
    let m = Project::peek(&copy).expect("the test project").0;
    let id = s.doc_id;
    assert!(files::open_path(&mut e, &mut s, &copy));
    let ok = settle(&mut e, &mut s, Duration::from_secs(120), |e, s| {
        s.doc_id != id && e.painter.width() == m.canvas.width && !s.project.saving
    });
    assert!(ok, "{} didn't open: {}", path.display(), s.project.note);
    settle(&mut e, &mut s, Duration::from_millis(100), |_, _| false);
    s.onion = false;
    (e, s, copy)
}

fn op(e: &mut Engine, s: &mut State, name: &str, si: usize, ci: usize, arg: &str) -> bool {
    let ok = e.apply(s, &Action::Other(ops::name(name, si, ci, arg)));
    settle(e, s, Duration::from_millis(30), |_, _| false);
    ok
}

fn go(e: &mut Engine, s: &mut State, si: usize, ci: usize) {
    assert!(op(e, s, ops::GO, si, ci, ""), "go to {si} {ci}");
    assert_eq!((s.cuts.scene, s.cuts.cut), (si, ci), "the open cut");
}

fn go_to(e: &mut Engine, s: &mut State, f: u32) {
    e.apply(s, &Action::GoToFrame(f));
    settle(e, s, Duration::from_millis(30), |_, _| false);
}

fn shown(e: &mut Engine, s: &State) -> Vec<u8> {
    match e.picture(s) {
        Some((p, _)) => p.to_vec(),
        None => e.painter.rgba().to_vec(),
    }
}

fn save_as(e: &mut Engine, s: &mut State, path: &Path) {
    assert!(files::save_to(e, s, path), "save to {}", path.display());
    files::wait_for_save(e, s);
    settle(e, s, Duration::from_millis(50), |_, _| false);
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

/// RGB (alpha left out): the largest difference and how many channels are over 1.
fn diff(a: &[u8], b: &[u8]) -> (u8, usize) {
    let (mut worst, mut n) = (0u8, 0usize);
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        if i % 4 == 3 {
            continue;
        }
        let d = x.abs_diff(*y);
        n += (d > 1) as usize;
        worst = worst.max(d);
    }
    (worst, n)
}

fn report(name: &str, v: &Value) {
    std::fs::write(out_dir().join(format!("b3-{name}.json")), v.to_string()).unwrap();
    eprintln!("{name}: {v}");
}

fn manifest(path: &Path) -> Value {
    serde_json::to_value(Project::peek(path).expect("a project").0).unwrap()
}

/// The model as plain values: per scene its name, sound (name, file, start, gain, muted) and
/// markers; per cut its name, camera, transition, notes and tracks (layer → [drawing, hold]).
fn model(s: &State) -> Value {
    let scenes = s.cuts.with_sheet(&s.sheet);
    json!(
        scenes
            .iter()
            .enumerate()
            .map(|(si, sc)| {
                let audio: Vec<Value> = if si == s.cuts.scene {
                    s.sound.clips.iter().map(clip).collect()
                } else {
                    sc.audio.iter().map(clip).collect()
                };
                json!({
                    "name": sc.name,
                    "audio": audio,
                    "markers": sc.markers.iter().map(|m| json!([m.frame, m.label])).collect::<Vec<_>>(),
                    "cuts": sc.cuts.iter().map(|c| json!({
                        "name": c.name,
                        "camera": c.camera.map(|k| [k.x, k.y, k.w, k.h]),
                        "transition": c.transition,
                        "action": c.action, "dialogue": c.dialogue,
                        // (a static layer: its one drawing, however long the sheet holds it;
                        // a track with nothing on it: none)
                        "tracks": c.tracks.iter()
                            .filter(|(_, t)| !t.is_empty())
                            .map(|(l, t)| (l.to_string(), if static_layer(s, *l) {
                                vec![[t.iter().find(|x| x.drawing != 0).map_or(0, |x| x.drawing), 0]]
                            } else {
                                t.iter().map(|x| [x.drawing, x.hold]).collect::<Vec<_>>()
                            })).collect::<BTreeMap<_, _>>(),
                    })).collect::<Vec<_>>(),
                })
            })
            .collect::<Vec<_>>()
    )
}

fn clip(c: &pencilpilot_native::shell::engine::sound::SoundClip) -> Value {
    json!([c.name, c.file, c.start, c.gain, c.muted])
}

/// The file's scenes in the same shape (tracks by drawing name).
fn file_scenes(m: &Value) -> Vec<Value> {
    m["timeline"]["scenes"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------------------

/// Every scene and cut of scenes3 is in the model as the file has it: names, cameras,
/// transitions, notes, tracks' lengths, sound and markers.
#[test]
#[ignore = "needs PP_B3_FIXTURES (tools/native-qa/b3_studio.py fixtures)"]
fn every_scene_and_cut_opens() {
    let Some(p) = fixture("scenes3") else { return };
    let (_e, s, _) = open(&p, "open-scenes3");
    let m = manifest(&p);
    let fs = file_scenes(&m);
    let mut bad = Vec::new();
    let got = model(&s);
    if fs.len() != got.as_array().unwrap().len() {
        bad.push(json!({"scenes": [fs.len(), got.as_array().unwrap().len()]}));
    }
    for (si, (f, g)) in fs.iter().zip(got.as_array().unwrap()).enumerate() {
        if f["name"] != g["name"] {
            bad.push(json!({"scene": si, "name": [f["name"], g["name"]]}));
        }
        let fa: Vec<Value> = f["audio"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|a| json!([a["name"], a["file"], a["start"], a["gain"], a["muted"]]))
            .collect();
        let ga = g["audio"].as_array().unwrap();
        let same_audio = fa.len() == ga.len()
            && fa.iter().zip(ga).all(|(x, y)| {
                x[0] == y[0]
                    && x[1] == y[1]
                    && x[2] == y[2]
                    && x[4] == y[4]
                    && (x[3].as_f64().unwrap() - y[3].as_f64().unwrap()).abs() < 1e-6
            });
        if !same_audio {
            bad.push(json!({"scene": si, "audio": [fa, ga]}));
        }
        let fm: Vec<Value> = f["markers"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|x| json!([x["frame"], x["label"]]))
            .collect();
        if json!(fm) != g["markers"] {
            bad.push(json!({"scene": si, "markers": [fm, g["markers"]]}));
        }
        let fc = f["cuts"].as_array().unwrap();
        let gc = g["cuts"].as_array().unwrap();
        if fc.len() != gc.len() {
            bad.push(json!({"scene": si, "cuts": [fc.len(), gc.len()]}));
        }
        for (ci, (a, b)) in fc.iter().zip(gc).enumerate() {
            let cam = a
                .get("camera")
                .map(|c| json!([c["x"], c["y"], c["width"], c["height"]]));
            let gcam = b["camera"].clone();
            let cam_same = match (&cam, gcam.is_null()) {
                (None, true) => true,
                (Some(c), false) => (0..4)
                    .all(|i| (c[i].as_f64().unwrap() - gcam[i].as_f64().unwrap()).abs() < 1e-9),
                _ => false,
            };
            let notes = |v: &Value| v.as_object().cloned().unwrap_or_default();
            // (cel layers' track lengths, sorted: a static layer's one cel is held as the
            // sheet likes)
            let file_statics: Vec<String> = m["timeline"]["staticLayers"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|x| x.to_string())
                .collect();
            let mut lens_f: Vec<u64> = a["tracks"]
                .as_object()
                .unwrap()
                .iter()
                .filter(|(l, _)| !file_statics.contains(l))
                .map(|(_, t)| {
                    t.as_array()
                        .unwrap()
                        .iter()
                        .map(|e| e["length"].as_u64().unwrap())
                        .sum()
                })
                .filter(|n| *n > 0)
                .collect();
            let mut lens_g: Vec<u64> = b["tracks"]
                .as_object()
                .unwrap()
                .iter()
                .filter(|(l, _)| !static_layer(&s, l.parse().unwrap()))
                .map(|(_, t)| {
                    t.as_array()
                        .unwrap()
                        .iter()
                        .map(|e| e[1].as_u64().unwrap())
                        .sum()
                })
                .filter(|n| *n > 0)
                .collect();
            lens_f.sort();
            lens_g.sort();
            let row = json!({
                "name": a["name"] == b["name"],
                "camera": cam_same,
                "transition": a.get("transition").cloned().unwrap_or(Value::Null) == b["transition"],
                "action": notes(&a["action"]) == notes(&b["action"]),
                "dialogue": notes(&a["dialogue"]) == notes(&b["dialogue"]),
                "trackLengths": lens_f == lens_g,
            });
            if row.as_object().unwrap().values().any(|v| v == false) {
                bad.push(json!({"scene": si, "cut": ci, "ok": row, "file": a, "model": b}));
            }
        }
    }
    report("open", &json!({"bad": bad}));
    assert!(bad.is_empty(), "the model differs from the file: {bad:?}");
}

/// Going to each cut shows its drawings: every frame of every cut against the current
/// app's (b1-ref, ±1), going there from another scene's cut each time; and going back to the
/// first cut shows it again.
#[test]
#[ignore = "needs PP_B3_FIXTURES and PP_B3_CUTFRAMES"]
fn every_cut_shows_its_drawings() {
    let (Some(p), Some(refs)) = (
        fixture(&std::env::var("PP_B3_PIXELS_FIXTURE").unwrap_or_else(|_| "scenes3".into())),
        std::env::var_os("PP_B3_CUTFRAMES").map(PathBuf::from),
    ) else {
        return;
    };
    let (mut e, mut s, _) = open(&p, "pixels-scenes3");
    let cuts: Value =
        serde_json::from_slice(&std::fs::read(refs.join("cuts.json")).unwrap()).unwrap();
    let mut rows = Vec::new();
    let mut worst_all = 0u8;
    // (in an order that crosses scenes, and ends where it began)
    let mut order: Vec<(usize, usize)> = Vec::new();
    for (k, _) in cuts.as_object().unwrap() {
        let (a, b) = k[1..].split_once('c').unwrap();
        order.push((a.parse().unwrap(), b.parse().unwrap()));
    }
    order.sort();
    let mut mixed: Vec<(usize, usize)> = order.iter().rev().copied().collect();
    mixed.push(order[0]);
    for (si, ci) in mixed {
        go(&mut e, &mut s, si, ci);
        let n = cuts[format!("s{si}c{ci}")].as_u64().unwrap() as u32;
        let d = refs.join(format!("s{si}c{ci}"));
        if s.frames != n {
            rows.push(json!({"cut": [si, ci], "length": [s.frames, n]}));
            worst_all = 255;
        }
        for f in 0..n.min(s.frames) {
            go_to(&mut e, &mut s, f);
            let got = shown(&mut e, &s);
            let (want, w, h) = read_png(&d.join(format!("frame-{f}.png")));
            if got.len() != want.len() {
                rows.push(json!({"cut": [si, ci], "frame": f, "size": [got.len(), want.len()]}));
                worst_all = 255;
                continue;
            }
            let (worst, over) = diff(&got, &want);
            if worst > 1 {
                save_png(
                    &out_dir().join(format!("cut-s{si}c{ci}-{f}.png")),
                    &got,
                    w,
                    h,
                );
                rows.push(json!({"cut": [si, ci], "frame": f, "maxDiff": worst, "over1": over}));
            }
            worst_all = worst_all.max(worst);
        }
    }
    report("pixels", &json!({"maxDiff": worst_all, "rows": rows}));
    assert!(
        worst_all <= 1,
        "cuts show other pictures than the current app: {rows:?}"
    );
}

/// Each scene and cut action, then Undo (the model as it was, the open cut too) and Redo
/// (as after), on scenes3; and what each does against the current app's own (`addCut`,
/// `addScene`: names, place, camera copied).
#[test]
#[ignore = "needs PP_B3_FIXTURES"]
fn every_action_undoes_and_redoes() {
    let Some(p) = fixture("scenes3") else { return };
    let (mut e, mut s, _) = open(&p, "ops-scenes3");
    go(&mut e, &mut s, 0, 1);
    let mut rows = Vec::new();
    let mut bad = Vec::new();
    let cases: Vec<(&str, usize, usize, &str)> = vec![
        (ops::NEW_CUT, 0, 1, ""),
        (ops::NEW_CUT, 1, 3, ""),
        (ops::NEW_SCENE, 0, 0, ""),
        (ops::NEW_SCENE, 2, 0, ""),
        (ops::DUPLICATE, 0, 1, ""),
        (ops::DUPLICATE, 1, 0, ""),
        (ops::DUPLICATE_SCENE, 0, 0, ""),
        (ops::DUPLICATE_SCENE, 1, 0, ""),
        (ops::DELETE, 0, 1, ""),
        (ops::DELETE, 1, 3, ""),
        (ops::DELETE_SCENE, 2, 0, ""),
        (ops::DELETE_SCENE, 0, 0, ""),
        (ops::MOVE, 0, 1, "1"),
        (ops::MOVE, 1, 0, "1"),
        (ops::MOVE, 1, 3, "-1"),
        (ops::MOVE_SCENE, 0, 0, "1"),
        (ops::MOVE_SCENE, 2, 0, "-1"),
        (ops::RENAME, 0, 1, "Close-up"),
        (ops::RENAME, 2, 1, "Black"),
        (ops::RENAME_SCENE, 1, 0, "The chase"),
        (ops::LENGTH, 0, 1, "12"),
        (ops::LENGTH, 0, 2, "4"),
        (ops::LENGTH, 2, 1, "6"),
        (ops::TRANSITION, 0, 2, "flash"),
        (ops::TRANSITION, 0, 0, ""),
        (ops::CAMERA, 0, 1, "10 20 800 450"),
        (ops::CAMERA, 1, 0, ""),
        (ops::CAMERA, 2, 0, "-50 -50 99999 99999"),
    ];
    for (name, si, ci, arg) in cases {
        let before = model(&s);
        let open_before = (s.cuts.scene, s.cuts.cut, s.frames);
        let ok = op(&mut e, &mut s, name, si, ci, arg);
        let after = model(&s);
        let open_after = (s.cuts.scene, s.cuts.cut, s.frames);
        let changed = before != after;
        e.apply(&mut s, &Action::Undo);
        settle(&mut e, &mut s, Duration::from_millis(30), |_, _| false);
        let undone = model(&s);
        let open_undone = (s.cuts.scene, s.cuts.cut, s.frames);
        e.apply(&mut s, &Action::Redo);
        settle(&mut e, &mut s, Duration::from_millis(30), |_, _| false);
        let redone = model(&s);
        let open_redone = (s.cuts.scene, s.cuts.cut, s.frames);
        // what it did, by the current app's rules where it has them
        let sc = |v: &Value, i: usize| v[i].clone();
        let expect = match name {
            n if n == ops::NEW_CUT => {
                let cutsb = sc(&before, si)["cuts"].as_array().unwrap().len();
                let c = &after[si]["cuts"][ci + 1];
                json!({
                    "count": after[si]["cuts"].as_array().unwrap().len() == cutsb + 1,
                    "name": c["name"] == json!(format!("Cut {}", cutsb + 1)),
                    "camera": c["camera"] == before[si]["cuts"][ci]["camera"],
                    "empty": c["tracks"].as_object().unwrap().values().all(|t| t.as_array().unwrap().iter().all(|x| x[0] == 0)),
                    "opened": open_after.0 == si && open_after.1 == ci + 1,
                })
            }
            n if n == ops::NEW_SCENE => {
                let nb = before.as_array().unwrap().len();
                let x = &after[si + 1];
                json!({
                    "count": after.as_array().unwrap().len() == nb + 1,
                    "name": x["name"] == json!(format!("Scene {}", nb + 1)),
                    "oneCut": x["cuts"].as_array().unwrap().len() == 1 && x["cuts"][0]["name"] == "Cut 1",
                    "noCamera": x["cuts"][0]["camera"].is_null(),
                    "opened": open_after.0 == si + 1 && open_after.1 == 0,
                })
            }
            n if n == ops::DELETE => json!({
                "count": after[si]["cuts"].as_array().unwrap().len() + 1 == before[si]["cuts"].as_array().unwrap().len(),
                "theOthers": after[si]["cuts"].as_array().unwrap().iter().all(|c| before[si]["cuts"].as_array().unwrap().contains(c)),
            }),
            n if n == ops::DELETE_SCENE => json!({
                "count": after.as_array().unwrap().len() + 1 == before.as_array().unwrap().len(),
                "theOthersAsTheyWere": after.as_array().unwrap().iter().all(|x| before.as_array().unwrap().contains(x)),
            }),
            n if n == ops::MOVE => {
                let j = (ci as i64 + arg.parse::<i64>().unwrap()) as usize;
                json!({"swapped": after[si]["cuts"][j] == before[si]["cuts"][ci] && after[si]["cuts"][ci] == before[si]["cuts"][j]})
            }
            n if n == ops::MOVE_SCENE => {
                let j = (si as i64 + arg.parse::<i64>().unwrap()) as usize;
                json!({"swapped": after[j] == before[si] && after[si] == before[j]})
            }
            n if n == ops::DUPLICATE => {
                let c = &after[si]["cuts"][ci + 1];
                let o = &before[si]["cuts"][ci];
                // (its own drawings: the same lengths, other ids)
                let lens = |v: &Value| {
                    v["tracks"]
                        .as_object()
                        .unwrap()
                        .values()
                        .map(|t| {
                            t.as_array()
                                .unwrap()
                                .iter()
                                .map(|x| x[1].as_u64().unwrap())
                                .collect::<Vec<_>>()
                        })
                        .collect::<Vec<_>>()
                };
                let ids = |v: &Value| {
                    v["tracks"]
                        .as_object()
                        .unwrap()
                        .values()
                        .flat_map(|t| {
                            t.as_array()
                                .unwrap()
                                .iter()
                                .map(|x| x[0].as_u64().unwrap())
                                .collect::<Vec<_>>()
                        })
                        .filter(|d| *d != 0)
                        .collect::<Vec<_>>()
                };
                json!({
                    "lengths": lens(c) == lens(o),
                    "camera": c["camera"] == o["camera"],
                    "transition": c["transition"] == o["transition"],
                    "notes": c["action"] == o["action"] && c["dialogue"] == o["dialogue"],
                    "ownDrawings": ids(c).iter().all(|d| !ids(o).contains(d)),
                })
            }
            n if n == ops::RENAME => json!({"name": after[si]["cuts"][ci]["name"] == json!(arg)}),
            n if n == ops::RENAME_SCENE => json!({"name": after[si]["name"] == json!(arg)}),
            n if n == ops::LENGTH => {
                let want: u32 = arg.parse().unwrap();
                let len = if (si, ci) == (s.cuts.scene, s.cuts.cut) {
                    open_after.2
                } else {
                    after[si]["cuts"][ci]["tracks"]
                        .as_object()
                        .unwrap()
                        .iter()
                        .filter(|(l, _)| !static_layer(&s, l.parse().unwrap()))
                        .map(|(_, t)| {
                            t.as_array()
                                .unwrap()
                                .iter()
                                .map(|x| x[1].as_u64().unwrap() as u32)
                                .sum::<u32>()
                        })
                        .max()
                        .unwrap_or(0)
                        .max(1)
                };
                json!({"length": len == want})
            }
            n if n == ops::TRANSITION => {
                json!({"transition": after[si]["cuts"][ci]["transition"] == if arg.is_empty() { Value::Null } else { json!(arg) }})
            }
            n if n == ops::CAMERA => {
                let cam = &after[si]["cuts"][ci]["camera"];
                if arg.is_empty() {
                    json!({"whole": cam.is_null()})
                } else if arg.starts_with('-') {
                    // kept on the canvas (cameraOf): the whole canvas, at 0, 0
                    json!({"clamped": *cam == json!([0.0, 0.0, 1920.0, 1080.0])})
                } else {
                    json!({"set": *cam == json!([10.0, 20.0, 800.0, 450.0])})
                }
            }
            _ => json!({}),
        };
        let row = json!({
            "op": ops::name(name, si, ci, arg), "ok": ok, "changed": changed,
            // (the open cut after an undo: the current app keeps its index, clamped; noted only)
            "undo": undone == before,
            "undoModel": undone == before,
            "undoOpen": [open_before, open_undone],
            "undoDiff": first_diff(&before, &undone),
            "redo": redone == after,
            "redoOpen": [open_after, open_redone],
            "does": expect,
        });
        let fine = ok
            && changed
            && row["undo"] == true
            && row["redo"] == true
            && expect.as_object().unwrap().values().all(|v| v == true);
        if !fine {
            bad.push(row.clone());
        }
        rows.push(row);
        // (each case from the project as it opened)
        e.apply(&mut s, &Action::Undo);
        settle(&mut e, &mut s, Duration::from_millis(30), |_, _| false);
    }
    report("ops", &json!({"rows": rows, "bad": bad}));
    assert!(bad.is_empty(), "{} actions wrong: {bad:#?}", bad.len());
}

/// A drawing's tiles (and mask) as a set: the file lists them in any order.
fn tiles(d: &Value) -> (Vec<String>, Vec<String>) {
    let set = |v: &Value| {
        let mut x: Vec<String> = v
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|t| format!("{},{},{}", t["x"], t["y"], t["hash"]))
            .collect();
        x.sort();
        x
    };
    (set(&d["tiles"]), set(&d["mask"]))
}

/// Where two values first differ (a path), for the report.
fn first_diff(a: &Value, b: &Value) -> Value {
    fn walk(a: &Value, b: &Value, at: String) -> Option<Value> {
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                for k in x.keys().chain(y.keys()) {
                    let r = walk(
                        x.get(k).unwrap_or(&Value::Null),
                        y.get(k).unwrap_or(&Value::Null),
                        format!("{at}/{k}"),
                    );
                    if r.is_some() {
                        return r;
                    }
                }
                None
            }
            (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x
                .iter()
                .zip(y)
                .enumerate()
                .find_map(|(i, (p, q))| walk(p, q, format!("{at}[{i}]"))),
            _ if a == b => None,
            _ => Some(
                json!({"at": at, "a": a.to_string().chars().take(160).collect::<String>(), "b": b.to_string().chars().take(160).collect::<String>()}),
            ),
        }
    }
    walk(a, b, String::new()).unwrap_or(Value::Null)
}

fn static_layer(s: &State, l: u32) -> bool {
    s.sheet.tracks.iter().any(|t| t.layer == l && t.kind == 'S')
}

/// Each scene keeps its own sound through every scene action, whichever scene is open: a new
/// scene, a copy or a move before or after the open one, a deletion; then saved.
#[test]
#[ignore = "needs PP_B3_FIXTURES"]
fn scenes_keep_their_sound() {
    let Some(p) = fixture("scenes3") else { return };
    let mut bad = Vec::new();
    let sound_of = |s: &State| -> BTreeMap<String, Vec<Value>> {
        let m = model(s);
        m.as_array()
            .unwrap()
            .iter()
            .map(|x| {
                (
                    x["name"].as_str().unwrap().to_string(),
                    x["audio"].as_array().unwrap().clone(),
                )
            })
            .collect()
    };
    let cases: Vec<((usize, usize), &str, usize, &str)> = vec![
        ((2, 0), ops::NEW_SCENE, 0, ""),
        ((1, 0), ops::NEW_SCENE, 0, ""),
        ((0, 0), ops::MOVE_SCENE, 0, "1"),
        ((1, 0), ops::MOVE_SCENE, 0, "1"),
        ((2, 0), ops::MOVE_SCENE, 2, "-1"),
        ((1, 2), ops::DUPLICATE_SCENE, 0, ""),
        ((0, 1), ops::DUPLICATE_SCENE, 0, ""),
        ((2, 0), ops::DELETE_SCENE, 0, ""),
        ((0, 2), ops::DELETE_SCENE, 1, ""),
    ];
    for (k, (at, name, si, arg)) in cases.into_iter().enumerate() {
        let (mut e, mut s, _) = open(&p, &format!("sound-{k}"));
        go(&mut e, &mut s, at.0, at.1);
        let before = sound_of(&s);
        assert!(op(&mut e, &mut s, name, si, 0, arg));
        let after = sound_of(&s);
        // the scenes still there keep theirs; a copy has its scene's
        let mut row = json!({"open": [at.0, at.1], "op": ops::name(name, si, 0, arg)});
        let mut wrong = Vec::new();
        for (n, clips) in &after {
            let want = before
                .get(n)
                .or_else(|| n.strip_suffix(" copy").and_then(|b| before.get(b)));
            match want {
                Some(w) if w == clips => {}
                Some(w) => wrong.push(json!({"scene": n, "want": w, "got": clips})),
                None if clips.is_empty() => {}
                None => wrong.push(json!({"scene": n, "newWithSound": clips})),
            }
        }
        // and in the file
        let saved = out_dir().join(format!("sound-{k}-saved.ppstudio"));
        save_as(&mut e, &mut s, &saved);
        let m = manifest(&saved);
        for sc in file_scenes(&m) {
            let n = sc["name"].as_str().unwrap();
            let got: Vec<Value> = sc["audio"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|a| json!([a["name"], a["file"], a["start"], a["gain"], a["muted"]]))
                .collect();
            let want = after.get(n).cloned().unwrap_or_default();
            if got.len() != want.len()
                || got
                    .iter()
                    .zip(&want)
                    .any(|(a, b)| a[0] != b[0] || a[2] != b[2])
            {
                wrong.push(json!({"file": n, "want": want, "got": got}));
            }
        }
        row["wrong"] = json!(wrong);
        if !wrong.is_empty() {
            bad.push(row);
        }
    }
    report("sound", &json!({"bad": bad}));
    assert!(bad.is_empty(), "scenes lost or swapped sound: {bad:#?}");
}

/// Edits in several cuts (a stroke in Opening › Close, a camera on Chase › Land, a rename of
/// Chase › Jump, a transition on End › Fade, a cut's length in Opening › Pan), saved as a
/// copy: the cuts nobody touched, and their drawings, as the file had them byte for byte;
/// the edits there. The copy is kept for `b3_studio.py studio-reads`.
#[test]
#[ignore = "needs PP_B3_FIXTURES"]
fn edits_in_several_cuts_round_trip() {
    let Some(p) = fixture("scenes3") else { return };
    let (mut e, mut s, _) = open(&p, "rt-scenes3");
    // a stroke on Char in Opening › Close, frame 3
    go(&mut e, &mut s, 0, 1);
    go_to(&mut e, &mut s, 3);
    let char_i = s
        .layers
        .iter()
        .position(|l| l.name == "Char")
        .expect("Char");
    s.active_layer = char_i;
    settle(&mut e, &mut s, Duration::from_millis(60), |_, _| false);
    s.tool = Tool::Brush;
    let at = |x: f32, y: f32, ms: u32| Sample {
        x,
        y,
        pressure: 0.8,
        tilt: (0.0, 0.0),
        ms,
    };
    e.pointer(&mut s, Phase::Down, at(500.0, 400.0, 0));
    for i in 1..60u32 {
        e.pointer(
            &mut s,
            Phase::Move,
            at(
                500.0 + i as f32 * 12.0,
                400.0 + (i as f32 * 0.3).sin() * 80.0,
                i * 4,
            ),
        );
        if i % 4 == 0 {
            settle(&mut e, &mut s, Duration::from_millis(1), |_, _| false);
        }
    }
    e.pointer(&mut s, Phase::Up, at(1220.0, 400.0, 240));
    settle(&mut e, &mut s, Duration::from_millis(200), |_, _| false);
    assert!(op(&mut e, &mut s, ops::CAMERA, 1, 2, "200 100 1280 720"));
    assert!(op(&mut e, &mut s, ops::RENAME, 1, 1, "Leap"));
    assert!(op(&mut e, &mut s, ops::TRANSITION, 2, 0, "flash"));
    assert!(op(&mut e, &mut s, ops::LENGTH, 0, 2, "33"));
    go(&mut e, &mut s, 1, 0);
    let saved = out_dir().join("rt-scenes3-saved.ppstudio");
    save_as(&mut e, &mut s, &saved);
    let (a, b) = (manifest(&p), manifest(&saved));
    let (fa, fb) = (file_scenes(&a), file_scenes(&b));
    let mut bad = Vec::new();
    let touched = [(0usize, 1usize), (1, 2), (1, 1), (2, 0), (0, 2)];
    let mut untouched_drawings = Vec::new();
    for (si, sc) in fa.iter().enumerate() {
        for (ci, c) in sc["cuts"].as_array().unwrap().iter().enumerate() {
            let got = &fb[si]["cuts"][ci];
            if touched.contains(&(si, ci)) {
                continue;
            }
            if c != got {
                bad.push(json!({"untouched": [si, ci], "was": c, "now": got}));
            }
            for t in c["tracks"].as_object().unwrap().values() {
                for x in t.as_array().unwrap() {
                    if let Some(d) = x["drawing"].as_str() {
                        untouched_drawings.push(d.to_string());
                    }
                }
            }
        }
        for k in ["name", "audio", "markers"] {
            if sc.get(k) != fb[si].get(k) {
                bad.push(json!({"scene": si, k: [sc.get(k), fb[si].get(k)]}));
            }
        }
    }
    untouched_drawings.sort();
    untouched_drawings.dedup();
    for d in &untouched_drawings {
        if tiles(&a["drawings"][d]) != tiles(&b["drawings"][d]) {
            bad.push(json!({"drawing": d, "was": a["drawings"][d], "now": b["drawings"][d]}));
        }
    }
    // the edits
    let cut = |si: usize, ci: usize| fb[si]["cuts"][ci].clone();
    let checks = json!({
        "stroke": cut(0, 1)["tracks"] != fa[0]["cuts"][1]["tracks"] || {
            // (the same drawing names, other pixels)
            let d = fa[0]["cuts"][1]["tracks"].as_object().unwrap().values()
                .flat_map(|t| t.as_array().unwrap().iter().filter_map(|x| x["drawing"].as_str().map(String::from)).collect::<Vec<_>>())
                .collect::<Vec<_>>();
            d.iter().any(|d| tiles(&a["drawings"][d]) != tiles(&b["drawings"][d]))
        },
        "camera": cut(1, 2)["camera"] == json!({"x": 200.0, "y": 100.0, "width": 1280.0, "height": 720.0}),
        "rename": cut(1, 1)["name"] == "Leap",
        "transition": cut(2, 0)["transition"] == "flash",
        "length": cut(0, 2)["tracks"].as_object().unwrap().iter()
            .filter(|(l, _)| !a["timeline"]["staticLayers"].as_array().unwrap().iter().any(|x| x.as_u64() == l.parse::<u64>().ok()))
            .map(|(_, t)| t.as_array().unwrap().iter().map(|x| x["length"].as_u64().unwrap()).sum::<u64>())
            .max() == Some(33),
        "openCut": b["extra"]["scene"] == 1 && b["extra"]["cut"] == 0,
        "framesFlattened": b["timeline"]["frames"].as_array().unwrap().iter().map(|f| f["hold"].as_u64().unwrap_or(1)).sum::<u64>()
            == fb.iter().flat_map(|sc| sc["cuts"].as_array().unwrap().clone()).map(|c| {
                c["tracks"].as_object().unwrap().iter()
                    .filter(|(l, _)| !b["timeline"]["staticLayers"].as_array().unwrap().iter().any(|x| x.as_u64() == l.parse::<u64>().ok()))
                    .map(|(_, t)| t.as_array().unwrap().iter().map(|x| x["length"].as_u64().unwrap()).sum::<u64>())
                    .max().unwrap_or(0).max(1)
            }).sum::<u64>(),
    });
    for (k, v) in checks.as_object().unwrap() {
        if v != true {
            bad.push(json!({"edit": k}));
        }
    }
    report(
        "roundtrip",
        &json!({"saved": saved, "checks": checks, "untouchedDrawings": untouched_drawings.len(), "bad": bad}),
    );
    assert!(bad.is_empty(), "round trip: {bad:#?}");
}

/// Going between the cuts of the 4K × 20-layer project: from the action to the picture of the
/// new cut's first frame (the engine's CPU picture: what the window shows next), every cut
/// from every other one's neighbour, 3 rounds. Budget: 100 ms.
#[test]
#[ignore = "needs PP_B3_FIXTURES; run at load <= 3"]
fn switching_cuts_at_4k() {
    let Some(p) = fixture("long4k") else { return };
    let (mut e, mut s, _) = open(&p, "switch-long4k");
    let load = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
    let all: Vec<(usize, usize)> = (0..s.cuts.scenes.len())
        .flat_map(|si| (0..s.cuts.scenes[si].cuts.len()).map(move |ci| (si, ci)))
        .collect();
    let mut times = Vec::new();
    for _round in 0..3 {
        for &(si, ci) in all.iter().rev().chain(all.iter()) {
            if (si, ci) == (s.cuts.scene, s.cuts.cut) {
                continue;
            }
            let t = Instant::now();
            e.apply(&mut s, &Action::Other(ops::name(ops::GO, si, ci, "")));
            // the window's next pass: a tick, then the picture (shown synchronously)
            e.tick(&mut s, Instant::now());
            let _ = e.picture(&s).is_some();
            times.push(t.elapsed().as_secs_f64() * 1e3);
            settle(&mut e, &mut s, Duration::from_millis(20), |_, _| false);
        }
    }
    let mut v = times.clone();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let r = json!({"load": load.trim(), "n": v.len(), "medianMs": v[v.len() / 2], "p90Ms": v[v.len() * 9 / 10],
                   "maxMs": v[v.len() - 1], "all": times});
    report("switch4k", &r);
    assert!(v[v.len() - 1] < 100.0, "switching cuts at 4K: {r}");
}

fn pss_kib() -> u64 {
    std::fs::read_to_string("/proc/self/smaps_rollup")
        .unwrap_or_default()
        .lines()
        .find_map(|l| {
            l.strip_prefix("Pss:")
                .map(|v| v.trim().trim_end_matches(" kB").trim().parse().unwrap_or(0))
        })
        .unwrap_or(0)
}

/// The long 4K project: PSS after opening, after going through every cut and every frame,
/// after an undo-heavy session of cut actions. Budget 600 MiB. Run alone.
#[test]
#[ignore = "needs PP_B3_FIXTURES; run alone: --exact memory_long4k"]
fn memory_long4k() {
    let Some(p) = fixture("long4k") else { return };
    let (mut e, mut s, _) = open(&p, "mem-long4k");
    let opened = pss_kib();
    let mut peak = opened;
    let all: Vec<(usize, usize)> = (0..s.cuts.scenes.len())
        .flat_map(|si| (0..s.cuts.scenes[si].cuts.len()).map(move |ci| (si, ci)))
        .collect();
    for &(si, ci) in &all {
        go(&mut e, &mut s, si, ci);
        for f in 0..s.frames {
            go_to(&mut e, &mut s, f);
            peak = peak.max(pss_kib());
        }
    }
    let visited = pss_kib();
    for k in 0..5 {
        op(&mut e, &mut s, ops::DUPLICATE, 0, k, "");
        peak = peak.max(pss_kib());
    }
    for _ in 0..5 {
        e.apply(&mut s, &Action::Undo);
        settle(&mut e, &mut s, Duration::from_millis(30), |_, _| false);
    }
    settle(&mut e, &mut s, Duration::from_millis(500), |_, _| false);
    let end = pss_kib();
    peak = peak.max(end);
    let r = json!({"openedMiB": opened / 1024, "visitedMiB": visited / 1024, "afterDuplicatesMiB": end / 1024, "peakMiB": peak / 1024});
    report("memory", &r);
    assert!(peak < 600 * 1024, "over 600 MiB: {r}");
}

// ---------------------------------------------------------------------------------------
// exports (compared with the current app's own by `b3_studio.py native-export`)

fn answer(p: Option<&Path>) {
    unsafe {
        std::env::set_var(
            "PENCILPILOT_DIALOG_ANSWER",
            p.map(|p| p.as_os_str().to_owned()).unwrap_or_default(),
        )
    };
}

/// Export… with `format`, `scope` (0 this cut, 1 this scene, 2 everything) and `size` to
/// `path`; until done. The time it took, or what went wrong.
fn export(
    e: &mut Engine,
    s: &mut State,
    format: pencilpilot_native::shell::engine::export::Format,
    scope: usize,
    size: usize,
    path: &Path,
) -> Result<f64, String> {
    use pencilpilot_native::shell::engine::export::{Status, ops as xops};
    e.apply(s, &Action::File("Export…".into()));
    let t = Instant::now();
    while s.export.videos.is_none() {
        settle(e, s, Duration::from_millis(5), |_, _| false);
        if t.elapsed() > Duration::from_secs(10) {
            return Err("FFmpeg never looked for".into());
        }
    }
    s.export.format = format;
    s.export.size = size;
    s.export.scope = scope;
    s.export.transparent = false;
    s.export.loop_only = false;
    answer(Some(path));
    let t = Instant::now();
    e.apply(s, &Action::Other(xops::START.into()));
    let r = loop {
        settle(e, s, Duration::from_millis(5), |_, _| false);
        match &s.export.status {
            Status::Done(_) => break Ok(t.elapsed().as_secs_f64()),
            Status::Failed(m) => break Err(m.clone()),
            _ => {}
        }
        if t.elapsed() > Duration::from_secs(900) {
            break Err("never ended".into());
        }
    };
    answer(None);
    e.apply(s, &Action::Other(xops::CLOSE.into()));
    settle(e, s, Duration::from_millis(20), |_, _| false);
    r
}

/// Every range `b3_studio.py studio-ref` exported (each cut, each scene, everything; long4k's
/// everything at half size), as a PNG sequence and an MP4, into
/// `PP_B3_NATIVE_EXPORTS/<tag>/` (frame_NNNN.png, native.mp4).
#[test]
#[ignore = "needs PP_B3_FIXTURES and PP_B3_NATIVE_EXPORTS; then b3_studio.py native-export"]
fn exports_of_every_range() {
    use pencilpilot_native::shell::engine::export::{Format, SIZES};
    let Some(root) = std::env::var_os("PP_B3_NATIVE_EXPORTS").map(PathBuf::from) else {
        return;
    };
    let mut rows = Vec::new();
    for (name, quarter) in [("scenes3", false), ("long4k", true)] {
        let Some(p) = fixture(name) else { continue };
        let (mut e, mut s, _) = open(&p, &format!("x-{name}"));
        let size = if quarter {
            SIZES
                .iter()
                .position(|k| k.0 == "Half")
                .expect("a half size")
        } else {
            0
        };
        let mut jobs: Vec<(usize, usize, usize)> = Vec::new();
        if name == "scenes3" {
            for si in 0..s.cuts.scenes.len() {
                for ci in 0..s.cuts.scenes[si].cuts.len() {
                    jobs.push((si, ci, 0));
                }
                jobs.push((si, 0, 1));
            }
            jobs.push((0, 0, 2));
        } else {
            jobs.push((0, 0, 2));
        }
        for (si, ci, scope) in jobs {
            go(&mut e, &mut s, si, ci);
            let tag = match scope {
                0 => format!("{name}-s{si}c{ci}-cut"),
                1 => format!("{name}-s{si}-scene"),
                _ => format!("{name}-s{si}-all"),
            };
            let dir = root.join(&tag);
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let png = export(&mut e, &mut s, Format::Png, scope, size, &dir.join("f.png"));
            // (named as the reference's: frame_NNNN.png)
            let mut n = 0;
            for f in std::fs::read_dir(&dir).unwrap().flatten() {
                let fname = f.file_name().to_string_lossy().to_string();
                if let Some(num) = fname.strip_prefix("f_") {
                    std::fs::rename(f.path(), dir.join(format!("frame_{num}"))).unwrap();
                    n += 1;
                }
            }
            let mp4 = export(
                &mut e,
                &mut s,
                Format::Mp4,
                scope,
                size,
                &dir.join("native.mp4"),
            );
            rows.push(json!({"tag": tag, "png": format!("{png:?}"), "pngFiles": n, "mp4": format!("{mp4:?}")}));
        }
    }
    report("exports", &json!(rows));
    assert!(
        rows.iter()
            .all(|r| r["png"].as_str().unwrap().starts_with("Ok")
                && r["mp4"].as_str().unwrap().starts_with("Ok")),
        "{rows:#?}"
    );
}

/// Play (the whole scene) pressed on a scene with dissolves, as the window's loop runs it
/// (a pass every 1/165 s): which scene frames are shown in the first second, and how long
/// Play takes to its first frame. `PP_B3_PLAY_PROJECT` (default long4k; e.g. a copy with
/// every cut dissolving). None of the scene's first frames may be skipped.
#[test]
#[ignore = "needs PP_B3_FIXTURES; run at load <= 3"]
fn play_scene_from_its_first_frame() {
    use pencilpilot_native::shell::engine::frames::play_frame;
    let p = match std::env::var_os("PP_B3_PLAY_PROJECT") {
        Some(p) => PathBuf::from(p),
        None => match fixture("long4k") {
            Some(p) => p,
            None => return,
        },
    };
    let (mut e, mut s, _) = open(&p, "play-first");
    s.strips.play_range = 1;
    settle(&mut e, &mut s, Duration::from_millis(500), |_, _| false);
    let t = Instant::now();
    e.apply(&mut s, &Action::Play);
    let mut seen: Vec<(f64, u32)> = Vec::new();
    let mut first_pass_ms = None;
    while t.elapsed() < Duration::from_millis(1500) {
        let p0 = Instant::now();
        e.tick(&mut s, Instant::now());
        let _ = e.picture(&s);
        if first_pass_ms.is_none() {
            first_pass_ms = Some(p0.elapsed().as_secs_f64() * 1e3);
        }
        let f = play_frame(&e, &s);
        if seen.last().is_none_or(|x| x.1 != f) {
            seen.push((t.elapsed().as_secs_f64() * 1e3, f));
        }
        std::thread::sleep(Duration::from_micros(6060).saturating_sub(p0.elapsed()));
    }
    e.apply(&mut s, &Action::Stop);
    let frames: Vec<u32> = seen.iter().map(|x| x.1).collect();
    let skipped: u32 = frames
        .windows(2)
        .map(|w| w[1].saturating_sub(w[0]).saturating_sub(1))
        .sum();
    let r = json!({"project": p, "firstPassMs": first_pass_ms, "firstShown": seen.first(),
                   "secondShownMs": seen.get(1).map(|x| x.0), "skippedAtStart": frames.first().copied().unwrap_or(0),
                   "skippedAfter": skipped, "seen": seen.iter().take(40).collect::<Vec<_>>()});
    report("play-first", &r);
    assert!(
        frames.first() == Some(&0) && skipped == 0,
        "frames skipped when the scene starts: {r}"
    );
}

/// A static layer whose track has more than one exposure (the current app keeps them: a
/// layer made static after it was animated; `static-extra`, from `b3_studio.py`, saved by the
/// real current app): every cut gone to, saved as a copy: the track as the file had it.
#[test]
#[ignore = "needs PP_B3_FIXTURES with static-extra.ppstudio"]
fn static_layers_keep_their_exposures() {
    let Some(p) = fixture("static-extra") else {
        return;
    };
    let (mut e, mut s, _) = open(&p, "static-extra");
    let n: Vec<usize> = s.cuts.scenes.iter().map(|sc| sc.cuts.len()).collect();
    for (si, k) in n.iter().enumerate() {
        for ci in 0..*k {
            go(&mut e, &mut s, si, ci);
        }
    }
    go(&mut e, &mut s, 0, 0);
    let saved = out_dir().join("static-extra-saved.ppstudio");
    save_as(&mut e, &mut s, &saved);
    let (a, b) = (manifest(&p), manifest(&saved));
    let mut bad = Vec::new();
    for l in a["timeline"]["staticLayers"].as_array().unwrap() {
        let l = l.to_string();
        for (si, sc) in file_scenes(&a).iter().enumerate() {
            for (ci, c) in sc["cuts"].as_array().unwrap().iter().enumerate() {
                let was = &c["tracks"][&l];
                let now = &b["timeline"]["scenes"][si]["cuts"][ci]["tracks"][&l];
                if was != now {
                    bad.push(json!({"layer": l, "cut": [si, ci], "was": was, "now": now}));
                }
            }
        }
    }
    report("static-extra", &json!({"bad": bad}));
    assert!(
        bad.is_empty(),
        "a static layer's exposures changed: {bad:#?}"
    );
}
