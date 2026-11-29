//! QA for Phase 7 batch 5 through the engine as the window drives it: every new timeline and
//! stage action wired up as the current app does it (paste before the playhead with the same
//! drawings, across layers a copy of each drawing once, duplicate making new drawings with the
//! same pixels, the exposure sheet's keys and notes, markers on scene frames in a scene of
//! several cuts, New layer from this in every cut, a new layer in a one-stage view), each one
//! undo step interleaved with painting (undo, undo, redo, redo), flipping at 8 a second, pins
//! and the stage light table on the canvas, export by stage pixel by pixel, a save opened
//! again, and the timings at 4K with 20 layers.
//!
//! ```sh
//! PP_QA_OUT=target/b5qa/out PP_B5_4K=…/layers20-4k.ppstudio \
//!   env -u DISPLAY -u WAYLAND_DISPLAY dbus-run-session -- \
//!   cargo test --release -p pencilpilot-native --test b5_engine_qa -- --include-ignored --test-threads 1
//! ```
//!
//! `PP_QA_OUT` keeps the measurements (`b5-*.json`) and the saved projects (`b5-saved*.ppstudio`,
//! for `tools/native-qa/b5_studio.py`).

#![cfg(target_os = "linux")]

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use pencilpilot_native::shell::engine::frames::cuts::ops as cut_ops;
use pencilpilot_native::shell::engine::frames::{self, FrameRange, Mark, ops};
use pencilpilot_native::shell::engine::{Engine, Phase, Sample, files};
use pencilpilot_native::state::{Action, State, Tool};
use serde_json::{Value, json};

const W: u32 = 1920;
const H: u32 = 1080;

fn out_dir() -> PathBuf {
    let d = std::env::var_os("PP_QA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("pp-b5-qa-{}", std::process::id())));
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

fn save_json(name: &str, v: &Value) {
    let text = serde_json::to_string_pretty(v).unwrap_or_default();
    let _ = std::fs::write(out_dir().join(name), &text);
    eprintln!("{name}: {text}");
}

fn load() -> String {
    std::fs::read_to_string("/proc/loadavg").unwrap_or_default()
}

fn settle(e: &mut Engine, s: &mut State, ms: u64) {
    let t = Instant::now();
    loop {
        let acts = std::mem::take(&mut s.actions);
        for a in acts {
            e.apply(s, &a);
        }
        e.tick(s, Instant::now());
        if let Some((p, _)) = e.picture(s) {
            LAST.with(|l| {
                let mut l = l.borrow_mut();
                l.clear();
                l.extend_from_slice(p);
            });
        }
        if t.elapsed() > Duration::from_millis(ms) {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

thread_local! {
    /// the canvas's picture as last shown (a picture is only given when it changes)
    static LAST: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The picture the canvas shows now (onion skin and light tables included).
fn canvas(e: &mut Engine, s: &mut State) -> Vec<u8> {
    settle(e, s, 30);
    let p = LAST.with(|l| l.borrow().clone());
    if p.len() == (W * H * 4) as usize {
        p
    } else {
        e.painter.rgba().to_vec()
    }
}

/// The demo's cut with its drawings empty (Clean, Tie-down, Rough, a static Background).
fn plain() -> (Engine, State) {
    init();
    let mut s = State::demo();
    s.sheet.demo = false;
    s.frame = 0;
    s.onion = false;
    let mut e = Engine::new(W, H);
    settle(&mut e, &mut s, 20);
    (e, s)
}

fn act(e: &mut Engine, s: &mut State, a: Action) -> bool {
    let ok = e.apply(s, &a);
    settle(e, s, 5);
    ok
}

fn other(e: &mut Engine, s: &mut State, name: &str) -> bool {
    // (New layer from this: the first stage it offers, as the menu's first item)
    if name == ops::TRACE {
        let st = frames::trace_stages_of(s, s.active_layer)
            .first()
            .copied()
            .unwrap_or("");
        return act(e, s, Action::Other(format!("{}{st}", ops::TRACE)));
    }
    act(e, s, Action::Other(name.to_string()))
}

fn go(e: &mut Engine, s: &mut State, f: u32) {
    act(e, s, Action::GoToFrame(f));
}

fn stroke(e: &mut Engine, s: &mut State, y: f32) {
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(12.0);
    for i in 0..=40 {
        let ph = match i {
            0 => Phase::Down,
            40 => Phase::Up,
            _ => Phase::Move,
        };
        let p = Sample {
            x: 200.0 + i as f32 * 30.0,
            y,
            pressure: 0.9,
            tilt: (0.0, 0.0),
            ms: i * 4,
        };
        e.pointer(s, ph, p);
    }
    settle(e, s, 10);
}

/// Everything an undo step should put back: the open cut's tracks, the other cuts' tracks
/// and notes, the markers, the stages, the layers.
fn doc(s: &State) -> String {
    let others: Vec<String> = s
        .cuts
        .scenes
        .iter()
        .enumerate()
        .flat_map(|(si, sc)| {
            sc.cuts.iter().enumerate().map(move |(ci, c)| {
                let open = (si, ci) == (s.cuts.scene, s.cuts.cut);
                format!(
                    "{si}/{ci} {:?} {:?} {:?}",
                    if open { None } else { Some(&c.tracks) },
                    c.action,
                    c.dialogue
                )
            })
        })
        .collect();
    let markers: Vec<Vec<u32>> = s
        .cuts
        .scenes
        .iter()
        .map(|sc| sc.markers.iter().map(|m| m.frame).collect())
        .collect();
    let layers: Vec<&str> = s.layers.iter().map(|l| l.name.as_str()).collect();
    format!(
        "{:?}\n{others:?}\n{markers:?}\n{:?}\n{layers:?}",
        s.sheet.tracks, s.stages
    )
}

fn pixels(e: &mut Engine) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    e.painter.rgba().hash(&mut h);
    h.finish()
}

/// One action, between strokes, as one undo step: paint, act; undo twice (the action, then
/// the stroke), redo twice. Returns (one step, what it did).
fn one_step(
    e: &mut Engine,
    s: &mut State,
    y: f32,
    what: &str,
    run: &mut dyn FnMut(&mut Engine, &mut State),
) -> Value {
    let d0 = doc(s);
    let p0 = pixels(e);
    stroke(e, s, y);
    let (d1, p1) = (doc(s), pixels(e));
    let f1 = s.frame;
    run(e, s);
    let (d2, p2) = (doc(s), pixels(e));
    let changed = d2 != d1;
    act(e, s, Action::Undo);
    let undo1 = doc(s) == d1;
    // (the stroke's pixels are on the frame it was painted on)
    go(e, s, f1);
    let undo1_px = pixels(e) == p1;
    act(e, s, Action::Undo);
    let undo2 = doc(s) == d0 && pixels(e) == p0;
    act(e, s, Action::Redo);
    act(e, s, Action::Redo);
    let redo = doc(s) == d2;
    let _ = p2;
    let ok = changed && undo1 && undo1_px && undo2 && redo;
    if !ok {
        eprintln!(
            "{what}: changed {changed} undo→stroke {undo1}/{undo1_px} undo→start {undo2} redo {redo}"
        );
    }
    json!({"action": what, "changed": changed, "undo_to_stroke": undo1, "undo_px": undo1_px,
        "undo_to_start": undo2, "redo": redo, "pass": ok})
}

fn cels(s: &State, li: usize) -> Vec<(u32, u32)> {
    s.sheet.tracks[li]
        .cels
        .iter()
        .map(|c| (c.drawing, c.hold))
        .collect()
}

fn spelled(s: &State, li: usize) -> Vec<u32> {
    s.sheet.tracks[li]
        .spell(0)
        .into_iter()
        .map(|x| x.0)
        .collect()
}

/// An action run on the engine.
type Step = dyn FnMut(&mut Engine, &mut State);
/// An export's Layers row: (tag, row, [(file suffix, which layers the current app shows)]).
type Want = (&'static str, usize, Vec<(&'static str, Vec<bool>)>);
/// A timing: (tag, onion on, every layer, before/after, stage view, light table stage).
type Config = (
    &'static str,
    bool,
    bool,
    u32,
    &'static str,
    Option<&'static str>,
);

#[test]
fn every_action_is_one_undo_step_between_strokes() {
    let (mut e, mut s) = plain();
    let mut rows = Vec::new();
    let mut y = 120.0;
    let mut next_y = || {
        y += 37.0;
        if y > 1000.0 {
            y = 140.0;
        }
        y
    };
    s.active_layer = 0;
    // a picked range of frames on layer 0 (Shift+click)
    let range = |s: &mut State, a: u32, b: u32| {
        s.strips.range = Some((s.active_layer, FrameRange { from: a, to: b }));
    };
    let mut list: Vec<(&str, Box<Step>)> = vec![
        (
            "paste",
            Box::new(move |e, s| {
                range(s, 0, 7);
                other(e, s, ops::COPY_FRAMES);
                go(e, s, 3);
                other(e, s, ops::PASTE_FRAMES);
            }),
        ),
        (
            "duplicate",
            Box::new(move |e, s| {
                range(s, 0, 5);
                other(e, s, ops::DUPLICATE_FRAMES);
            }),
        ),
        (
            "reverse",
            Box::new(move |e, s| {
                range(s, 2, 9);
                other(e, s, ops::REVERSE);
            }),
        ),
        (
            "cycle ×2",
            Box::new(move |e, s| {
                range(s, 0, 3);
                other(e, s, ops::CYCLE[1]);
            }),
        ),
        (
            "back and forth",
            Box::new(move |e, s| {
                range(s, 0, 11);
                other(e, s, ops::CYCLE_BACK);
            }),
        ),
        (
            "hold (edge drag)",
            Box::new(|e, s| {
                other(e, s, &format!("{}1 7", ops::SET_HOLD));
            }),
        ),
        (
            "move cel (body drag)",
            Box::new(|e, s| {
                other(e, s, &format!("{}0 2", ops::MOVE_CEL));
            }),
        ),
        (
            "mark (Shift+K)",
            Box::new(|e, s| {
                go(e, s, 0);
                other(e, s, ops::BREAKDOWN);
            }),
        ),
        (
            "marker (Shift+M)",
            Box::new(|e, s| {
                go(e, s, 4);
                other(e, s, ops::MARKER);
            }),
        ),
        (
            "sheet key",
            Box::new(|e, s| {
                other(e, s, &format!("{}5 1", ops::SET_KEY));
            }),
        ),
        (
            "sheet empty (X)",
            Box::new(|e, s| {
                other(e, s, &format!("{}2 x", ops::SET_KEY));
            }),
        ),
        (
            "sheet new number",
            Box::new(|e, s| {
                let n = s.sheet.tracks[s.active_layer].drawing_numbers().len() + 1;
                other(e, s, &format!("{}1 {n}", ops::SET_KEY));
            }),
        ),
        (
            "sheet note",
            Box::new(|e, s| {
                other(e, s, &format!("{}action 3 Bob jumps", ops::SET_NOTE));
            }),
        ),
        (
            "stage",
            Box::new(|e, s| {
                other(e, s, &format!("{}tiedown", ops::SET_STAGE));
            }),
        ),
        (
            "sort into stages",
            Box::new(|e, s| {
                other(e, s, ops::SORT_STAGES);
            }),
        ),
        (
            "new layer from this",
            Box::new(|e, s| {
                s.active_layer = 0;
                s.stages.retain(|_, _| false);
                other(e, s, ops::TRACE);
            }),
        ),
        (
            "new layer in a one-stage view",
            Box::new(|e, s| {
                s.stage_view = "rough".into();
                act(e, s, Action::NewLayer);
                s.stage_view = "all".into();
            }),
        ),
    ];
    for (what, run) in &mut list {
        // the active layer: the top one (Clean), its drawings one after another
        if !what.starts_with("new layer from") {
            s.active_layer = 0;
        }
        s.strips.range = None;
        go(&mut e, &mut s, 0);
        rows.push(one_step(&mut e, &mut s, next_y(), what, run.as_mut()));
    }
    let pass = rows.iter().all(|r| r["pass"] == true);
    save_json(
        "b5-undo.json",
        &json!({"rows": rows, "pass": pass, "load": load()}),
    );
    assert!(pass, "an action wasn't one undo step");
}

#[test]
fn paste_duplicate_and_their_drawings() {
    let (mut e, mut s) = plain();
    s.active_layer = 0;
    // paint the first drawings so copies can be told apart
    for (k, f) in [0u32, 6, 12].iter().enumerate() {
        go(&mut e, &mut s, *f);
        stroke(&mut e, &mut s, 200.0 + k as f32 * 100.0);
    }
    let before = spelled(&s, 0);
    s.strips.range = Some((0, FrameRange { from: 0, to: 7 }));
    other(&mut e, &mut s, ops::COPY_FRAMES);
    go(&mut e, &mut s, 3);
    other(&mut e, &mut s, ops::PASTE_FRAMES);
    let after = spelled(&s, 0);
    // as frametools' pasteFrames: frames 0–7 in before frame 3, the same drawings
    let mut want = before.clone();
    let clip: Vec<u32> = before[0..8].to_vec();
    want.splice(3..3, clip.iter().copied());
    let paste_same = after == want;
    // pasted on another layer: each drawing copied once, the same pixels
    s.active_layer = 1;
    go(&mut e, &mut s, 0);
    let other_before = spelled(&s, 1);
    other(&mut e, &mut s, ops::PASTE_FRAMES);
    let other_after = spelled(&s, 1);
    let pasted: Vec<u32> = other_after[0..8].to_vec();
    let distinct_src: HashSet<u32> = clip.iter().copied().filter(|d| *d != 0).collect();
    let distinct_new: HashSet<u32> = pasted.iter().copied().filter(|d| *d != 0).collect();
    let mut map = BTreeMap::new();
    let mut consistent = true;
    for (a, b) in clip.iter().zip(&pasted) {
        if *a == 0 {
            consistent &= *b == 0;
            continue;
        }
        let prev = map.insert(*a, *b);
        consistent &= prev.is_none_or(|p| p == *b);
    }
    let fresh = distinct_new.is_disjoint(&distinct_src);
    let mut same_px = true;
    for (a, b) in &map {
        same_px &= e.drawing_rgba(*a) == e.drawing_rgba(*b);
    }
    let rest_kept = other_after[8..] == other_before[..];
    // duplicate on layer 0: new drawings right after the range, same pixels
    s.active_layer = 0;
    let before_dup = spelled(&s, 0);
    s.strips.range = Some((0, FrameRange { from: 0, to: 5 }));
    other(&mut e, &mut s, ops::DUPLICATE_FRAMES);
    let dup = spelled(&s, 0);
    let copy: Vec<u32> = dup[6..12].to_vec();
    let src: Vec<u32> = before_dup[0..6].to_vec();
    let dup_new = copy
        .iter()
        .zip(&src)
        .all(|(c, o)| (*o == 0) == (*c == 0) && (*o == 0 || c != o));
    let mut dup_px = true;
    for (c, o) in copy.iter().zip(&src) {
        if *o != 0 {
            dup_px &= e.drawing_rgba(*c) == e.drawing_rgba(*o);
        }
    }
    let dup_playhead = s.frame;
    let r = json!({
        "paste_before_playhead_same_drawings": paste_same,
        "paste_other_layer": {"one_copy_each": consistent && distinct_new.len() == distinct_src.len(),
            "new_ids": fresh, "same_pixels": same_px, "rest_moved_along": rest_kept},
        "duplicate": {"new_drawings": dup_new, "same_pixels": dup_px, "playhead": dup_playhead,
            "range_after": format!("{:?}", s.strips.range)},
    });
    let pass = paste_same && consistent && fresh && same_px && rest_kept && dup_new && dup_px;
    save_json("b5-paste.json", &json!({"result": r, "pass": pass}));
    assert!(pass);
}

#[test]
fn holds_clamp_and_shift_k_cycles() {
    let (mut e, mut s) = plain();
    s.active_layer = 0;
    other(&mut e, &mut s, &format!("{}0 1500", ops::SET_HOLD));
    let top = s.sheet.tracks[0].cels[0].hold;
    other(&mut e, &mut s, &format!("{}0 0", ops::SET_HOLD));
    let bottom = s.sheet.tracks[0].cels[0].hold;
    // Shift+K: none → key → breakdown → in-between → none (strips' keys send these)
    go(&mut e, &mut s, 0);
    s.sheet.tracks[0].cels[0].mark = Mark::None;
    let mut seen = Vec::new();
    for _ in 0..4 {
        let m = s.sheet.tracks[0].cels[0].mark;
        let next = match m {
            Mark::None => ops::KEY,
            Mark::Key => ops::BREAKDOWN,
            Mark::Breakdown => ops::IN_BETWEEN,
            Mark::InBetween => ops::CLEAR_MARK,
        };
        other(&mut e, &mut s, next);
        seen.push(format!("{:?}", s.sheet.tracks[0].cels[0].mark));
    }
    // a drawing exposed twice (a cycle) marked on its second exposure: the current app
    // marks the drawing (`setKind`), so both show it
    s.strips.range = Some((0, FrameRange { from: 0, to: 5 }));
    other(&mut e, &mut s, ops::CYCLE[0]);
    let d0 = s.sheet.tracks[0].cels[0].drawing;
    let second = s.sheet.tracks[0]
        .spans()
        .into_iter()
        .filter(|(_, c)| c.drawing == d0)
        .map(|(a, _)| a)
        .nth(1);
    let mut both = Value::Null;
    if let Some(f) = second {
        go(&mut e, &mut s, f);
        other(&mut e, &mut s, ops::KEY);
        let marks: Vec<String> = s.sheet.tracks[0]
            .cels
            .iter()
            .filter(|c| c.drawing == d0)
            .map(|c| format!("{:?}", c.mark))
            .collect();
        both = json!(marks);
    }
    let pass = top == 999 && bottom == 1 && seen == ["Key", "Breakdown", "InBetween", "None"];
    save_json(
        "b5-holds-marks.json",
        &json!({"hold_1500": top, "hold_0": bottom, "shift_k": seen,
            "cycled_drawing_marks_after_key_on_second": both, "pass": pass}),
    );
    assert!(pass);
}

#[test]
fn flipping_at_eight_a_second_and_back() {
    let (mut e, mut s) = plain();
    s.active_layer = 0;
    go(&mut e, &mut s, 13);
    let t = s.sheet.tracks[0].clone();
    // the current app's rollFrames(drawingStarts(active)): two changes either side
    let starts: Vec<u32> = t
        .spans()
        .into_iter()
        .filter(|(_, c)| c.drawing != 0)
        .map(|(a, _)| a)
        .collect();
    let h = starts.iter().rposition(|&a| a <= 13).unwrap();
    let want: Vec<u32> = starts[h.saturating_sub(2)..(h + 3).min(starts.len())].to_vec();
    let fi = |i: usize, n: usize| {
        let p = 2 * (n - 1);
        let k = i % p;
        if k < n { k } else { p - k }
    };
    let want_seq: Vec<u32> = (0..10).map(|i| want[fi(i, want.len())]).collect();
    let t0 = Instant::now();
    e.apply(&mut s, &Action::Other(ops::FLIP.into()));
    let mut seq = vec![(0u128, s.frame)];
    while t0.elapsed() < Duration::from_millis(1180) {
        e.tick(&mut s, Instant::now());
        let _ = e.picture(&s);
        if seq.last().map(|x| x.1) != Some(s.frame) {
            seq.push((t0.elapsed().as_millis(), s.frame));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    e.apply(&mut s, &Action::Other(ops::FLIP_END.into()));
    settle(&mut e, &mut s, 10);
    let back = s.frame;
    let frames_seen: Vec<u32> = seq.iter().map(|x| x.1).collect();
    let gaps: Vec<u128> = seq.windows(2).map(|w| w[1].0 - w[0].0).collect();
    // keys only (Shift+R): the demo's marked drawings
    go(&mut e, &mut s, 0);
    e.apply(&mut s, &Action::Other(ops::FLIP_KEYS.into()));
    let first_key = s.frame;
    e.apply(&mut s, &Action::Other(ops::FLIP_END.into()));
    settle(&mut e, &mut s, 10);
    let n = frames_seen.len().min(want_seq.len());
    let pass = frames_seen[..n] == want_seq[..n]
        && n >= 8
        && back == 13
        && gaps.iter().all(|g| (100..=160).contains(g));
    save_json(
        "b5-flip.json",
        &json!({"want": want_seq, "seen": seq, "gaps_ms": gaps, "back_to": back,
            "keys_first": first_key, "load": load(), "pass": pass}),
    );
    assert!(pass);
}

#[test]
fn markers_on_scene_frames_across_cuts() {
    let (mut e, mut s) = plain();
    // the demo's scene (a cut of 1 frame, then the 48-frame cut) and a new cut after them
    let n = s.cuts.scenes[0].cuts.len();
    // (the demo opens on its long cut)
    let big = s.cuts.cut;
    other(
        &mut e,
        &mut s,
        &cut_ops::name(cut_ops::NEW_CUT, 0, n - 1, ""),
    );
    let n_cuts = s.cuts.scenes[0].cuts.len();
    let starts: Vec<i64> = (0..n_cuts)
        .map(|c| frames::cuts::cut_start(&s, 0, c))
        .collect();
    // the current app's toggleMarker on cutStart + frame, step by step
    let mut want: Vec<u32> = s.cuts.scenes[0].markers.iter().map(|m| m.frame).collect();
    let mut rows = Vec::new();
    let mut ok = n_cuts >= 3;
    let steps = [
        (big, 3u32),
        (n_cuts - 1, 0),
        (0, 0),
        (big, 7),
        (big, 3),
        (n_cuts - 1, 0),
    ];
    for (ci, f) in steps {
        other(&mut e, &mut s, &cut_ops::name(cut_ops::GO, 0, ci, ""));
        go(&mut e, &mut s, f);
        let at = (starts[ci] + s.frame as i64) as u32;
        match want.iter().position(|x| *x == at) {
            Some(i) => {
                want.remove(i);
            }
            None => {
                want.push(at);
                want.sort_unstable();
            }
        }
        other(&mut e, &mut s, ops::MARKER);
        let m: Vec<u32> = s.cuts.scenes[0].markers.iter().map(|m| m.frame).collect();
        let here = frames::cut_markers(&s);
        let here_ok = here
            .iter()
            .all(|(f, _)| want.contains(&((starts[ci] + *f as i64) as u32)))
            && want
                .iter()
                .filter(|x| {
                    (**x as i64) >= starts[ci] && (**x as i64) < starts[ci] + s.frames as i64
                })
                .count()
                == here.len();
        ok &= m == want && here_ok;
        rows.push(
            json!({"cut": ci, "frame": s.frame, "scene_frame": at, "markers": m,
            "current_app": want, "this_cut": format!("{here:?}"), "ruler_ok": here_ok}),
        );
    }
    // undo puts the last one back
    act(&mut e, &mut s, Action::Undo);
    let undone: Vec<u32> = s.cuts.scenes[0].markers.iter().map(|m| m.frame).collect();
    act(&mut e, &mut s, Action::Redo);
    // while playing, Shift+M only adds (never takes one off)
    other(&mut e, &mut s, &cut_ops::name(cut_ops::GO, 0, big, ""));
    go(&mut e, &mut s, 7);
    let had = s.cuts.scenes[0].markers.len();
    other(&mut e, &mut s, ops::MARKER_ADD);
    let only_add = s.cuts.scenes[0].markers.len() == had;
    // the ruler's menu goes to one (by scene frame)
    go(&mut e, &mut s, 0);
    other(
        &mut e,
        &mut s,
        &format!("{}{}", ops::MARKER_GO, starts[big] + 7),
    );
    let went = s.frame;
    ok &= only_add && went == 7;
    save_json(
        "b5-markers.json",
        &json!({"rows": rows, "starts": starts, "undone": undone, "add_only_while_playing": only_add,
            "go_to": went, "pass": ok}),
    );
    assert!(ok);
}

#[test]
fn new_layer_from_this_in_every_cut() {
    let (mut e, mut s) = plain();
    // a second cut where Rough (layer 2) has its own timing
    let c0 = s.cuts.cut;
    other(
        &mut e,
        &mut s,
        &cut_ops::name(cut_ops::DUPLICATE, 0, c0, ""),
    );
    other(&mut e, &mut s, &cut_ops::name(cut_ops::GO, 0, c0 + 1, ""));
    s.active_layer = 2;
    other(&mut e, &mut s, &format!("{}0 5", ops::SET_HOLD));
    other(&mut e, &mut s, &cut_ops::name(cut_ops::GO, 0, c0, ""));
    s.active_layer = 2;
    let src_id = s.sheet.tracks[2].layer;
    let src_name = s.layers[2].name.clone();
    other(&mut e, &mut s, &format!("{}rough", ops::SET_STAGE));
    let n0 = s.layers.len();
    other(&mut e, &mut s, ops::TRACE);
    let n1 = s.layers.len();
    let new_i = s.active_layer;
    let new_id = s.sheet.tracks[new_i].layer;
    let name = s.layers[new_i].name.clone();
    let src_i = s
        .sheet
        .tracks
        .iter()
        .position(|t| t.layer == src_id)
        .unwrap();
    let above = new_i + 1 == src_i;
    let timing = |a: &[frames::Cel], b: &[frames::Cel]| {
        a.len() == b.len()
            && a.iter().zip(b).all(|(x, y)| {
                x.hold == y.hold && (x.drawing == 0) == (y.drawing == 0) && x.mark == y.mark
            })
    };
    let here_same = timing(&s.sheet.tracks[new_i].cels, &s.sheet.tracks[src_i].cels);
    let new_drawings: Vec<u32> = s.sheet.tracks[new_i].drawings();
    let empty = new_drawings.iter().all(|d| e.drawing_empty(*d));
    let fresh = new_drawings
        .iter()
        .all(|d| !s.sheet.tracks[src_i].drawings().contains(d));
    // the other cut
    other(&mut e, &mut s, &cut_ops::name(cut_ops::GO, 0, c0 + 1, ""));
    let si = s
        .sheet
        .tracks
        .iter()
        .position(|t| t.layer == src_id)
        .unwrap();
    let ni = s
        .sheet
        .tracks
        .iter()
        .position(|t| t.layer == new_id)
        .unwrap();
    let there_same = timing(&s.sheet.tracks[ni].cels, &s.sheet.tracks[si].cels);
    let held5 = s.sheet.tracks[ni].cels.first().map(|c| c.hold);
    let stage = s.stages.get(&new_id).cloned();
    // a layer with no stage whose name says it's a clean-up (the current app's
    // traceStagesOf: its stage, else guessStage of its name)
    other(&mut e, &mut s, &cut_ops::name(cut_ops::GO, 0, c0, ""));
    s.active_layer = s.layers.iter().position(|l| l.name == "Clean").unwrap_or(0);
    let clean_id = s.sheet.tracks[s.active_layer].layer;
    s.stages.remove(&clean_id);
    let before = s.layers.len();
    other(&mut e, &mut s, ops::TRACE);
    let traced_clean = s.layers.len() > before;
    let traced_clean_stage = s.stages.get(&s.sheet.tracks[s.active_layer].layer).cloned();
    let pass = n1 == n0 + 1
        && above
        && here_same
        && there_same
        && empty
        && fresh
        && stage.as_deref() == Some("tiedown")
        && name == frames::trace_name(&src_name, "tiedown");
    save_json(
        "b5-trace.json",
        &json!({"name": name, "stage": stage, "just_above": above, "timed_here": here_same,
            "timed_in_other_cut": there_same, "other_cut_first_hold": held5, "empty": empty,
            "new_drawings": fresh,
            "unstaged_Clean_traced": traced_clean, "its_stage": traced_clean_stage,
            "note": "current app: an unstaged layer's trace stages come from guessStage(name) (Clean → none offered)",
            "pass": pass}),
    );
    assert!(pass);
}

/// The canvas with a pin and with the stage light table: pinned drawings in #3d6bff even
/// with the onion skin off; the stage light table in non-photo blue at its opacity; neither
/// in an export.
#[test]
fn pins_and_stage_light_table_on_the_canvas() {
    let (mut e, mut s) = plain();
    s.active_layer = 0;
    // Clean: frame 0's drawing painted at y=300; frame 6's at y=600
    go(&mut e, &mut s, 0);
    stroke(&mut e, &mut s, 300.0);
    go(&mut e, &mut s, 6);
    stroke(&mut e, &mut s, 600.0);
    let px = |p: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * W + x) * 4) as usize;
        [p[i], p[i + 1], p[i + 2], p[i + 3]]
    };
    go(&mut e, &mut s, 0);
    other(&mut e, &mut s, ops::PIN);
    go(&mut e, &mut s, 6);
    s.onion = false;
    let p = canvas(&mut e, &mut s);
    let pin_px = px(&p, 800, 300);
    let own_px = px(&p, 800, 600);
    // pins let go in another cut
    let c0 = s.cuts.cut;
    other(&mut e, &mut s, &cut_ops::name(cut_ops::NEW_CUT, 0, c0, ""));
    let in_cut = s.cuts.cut;
    let other_cut = frames::light_table(&s).len();
    other(&mut e, &mut s, &cut_ops::name(cut_ops::GO, 0, c0, ""));
    let back = frames::light_table(&s).len();
    other(&mut e, &mut s, ops::UNPIN_ALL);
    // the stage light table: Clean in clean-up, Tie-down in tie-down; view Tie-down, the
    // clean-up stage under it
    let clean = s.sheet.tracks[0].layer;
    s.stages.insert(clean, "clean".into());
    s.active_layer = 1;
    other(&mut e, &mut s, &format!("{}tiedown", ops::SET_STAGE));
    s.stage_view = "tiedown".into();
    s.table_stage = Some("clean".into());
    let mut table = Vec::new();
    for o in [0.25f32, 0.5, 0.75, 1.0] {
        s.table_opacity = o;
        go(&mut e, &mut s, 6);
        let p = canvas(&mut e, &mut s);
        table.push(json!({"opacity": o, "px": px(&p, 800, 600)}));
    }
    // with Clean's eye closed: nothing under the view
    s.layers[0].visible = false;
    settle(&mut e, &mut s, 30);
    let closed = frames::table_layers(&s).len();
    s.layers[0].visible = true;
    s.table_stage = None;
    s.stage_view = "all".into();
    settle(&mut e, &mut s, 30);
    let blue = |c: [u8; 4]| c[2] > c[0] && c[2] > 150;
    let pass = blue(pin_px) && !blue(own_px) && other_cut == 0 && back == 0 && closed == 0;
    save_json(
        "b5-pins-table.json",
        &json!({"pinned_drawing_px": pin_px, "own_drawing_px": own_px,
            "pins_in_another_cut": other_cut, "new_cut_open": in_cut, "pins_back_in_first_cut": back,
            "stage_table": table, "table_layers_eye_closed": closed, "pass": pass}),
    );
    assert!(pass);
}

/// Saved and opened again: stages, markers, notes, holds; and the file's own fields.
#[test]
fn stages_markers_notes_holds_saved_and_opened() {
    let (mut e, mut s) = plain();
    s.active_layer = 0;
    go(&mut e, &mut s, 0);
    stroke(&mut e, &mut s, 300.0);
    other(&mut e, &mut s, ops::SORT_STAGES);
    s.active_layer = 3;
    other(&mut e, &mut s, &format!("{}comp", ops::SET_STAGE));
    s.active_layer = 0;
    other(&mut e, &mut s, &format!("{}0 9", ops::SET_HOLD));
    go(&mut e, &mut s, 4);
    other(&mut e, &mut s, ops::MARKER);
    other(
        &mut e,
        &mut s,
        &format!("{}action 2 Bob looks up", ops::SET_NOTE),
    );
    other(
        &mut e,
        &mut s,
        &format!("{}dialogue 5 Hello", ops::SET_NOTE),
    );
    let (ci, mk) = (
        s.cuts.cut,
        (frames::cuts::cut_start(&s, 0, s.cuts.cut) + 4) as u32,
    );
    let path = out_dir().join("b5-saved.ppstudio");
    let _ = std::fs::remove_file(&path);
    assert!(files::save_to(&mut e, &mut s, &path));
    files::wait_for_save(&mut e, &mut s);
    settle(&mut e, &mut s, 50);
    let names: BTreeMap<u32, String> = s
        .sheet
        .tracks
        .iter()
        .zip(&s.layers)
        .map(|(t, l)| (t.layer, l.name.clone()))
        .collect();
    let stages_by_name: BTreeMap<String, String> = s
        .stages
        .iter()
        .map(|(id, st)| (names[id].clone(), st.clone()))
        .collect();
    let holds: Vec<(u32, u32)> = cels(&s, 0);
    // opened again
    let (mut e2, mut s2) = plain();
    let id = s2.doc_id;
    assert!(files::open_path(&mut e2, &mut s2, &path));
    let t = Instant::now();
    while s2.doc_id == id && t.elapsed() < Duration::from_secs(60) {
        settle(&mut e2, &mut s2, 20);
    }
    settle(&mut e2, &mut s2, 100);
    let names2: BTreeMap<u32, String> = s2
        .sheet
        .tracks
        .iter()
        .zip(&s2.layers)
        .map(|(t, l)| (t.layer, l.name.clone()))
        .collect();
    let stages2: BTreeMap<String, String> = s2
        .stages
        .iter()
        .map(|(id, st)| (names2[id].clone(), st.clone()))
        .collect();
    let li = s2
        .layers
        .iter()
        .position(|l| l.name == "Clean")
        .unwrap_or(0);
    let holds2: Vec<u32> = s2.sheet.tracks[li].cels.iter().map(|c| c.hold).collect();
    let markers2: Vec<u32> = s2.cuts.scenes[0].markers.iter().map(|m| m.frame).collect();
    let c = &s2.cuts.scenes[0].cuts[ci];
    let notes2 = (c.action.clone(), c.dialogue.clone());
    // the file itself, as the current app reads it
    let m = serde_json::to_value(ppstudio::Project::peek(&path).expect("the saved file").0)
        .unwrap_or_default();
    let file = json!({
        "layerStages": m["timeline"]["layerStages"],
        "markers": m["timeline"]["scenes"][0]["markers"],
        "action": m["timeline"]["scenes"][0]["cuts"][ci]["action"],
        "dialogue": m["timeline"]["scenes"][0]["cuts"][ci]["dialogue"],
    });
    let pass = stages2 == stages_by_name
        && holds2 == holds.iter().map(|x| x.1).collect::<Vec<_>>()
        && markers2 == vec![mk]
        && notes2.0.get(&2).map(String::as_str) == Some("Bob looks up")
        && notes2.1.get(&5).map(String::as_str) == Some("Hello");
    save_json(
        "b5-roundtrip.json",
        &json!({"stages_saved": stages_by_name, "stages_opened": stages2, "holds": holds,
            "holds_opened": holds2, "markers_opened": markers2, "notes_opened": format!("{notes2:?}"),
            "file": file, "pass": pass}),
    );
    assert!(pass);
}

fn read_png(path: &Path) -> (Vec<u8>, u32, u32) {
    let d = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
    let mut r = d.read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    (buf, info.width, info.height)
}

fn window_tick(e: &mut Engine, s: &mut State, cap: Duration) {
    let now = Instant::now();
    let due = e.next_tick_at(s).unwrap_or(now + cap).min(now + cap);
    if due > now {
        std::thread::sleep(due - now);
    }
    e.tick(s, Instant::now());
    let _ = e.picture(s);
}

/// One PNG export of the cut with the Layers row at `show` (0 every layer, 1 Final, 2 as
/// the view shows, 3 each stage): the files it wrote.
fn export_png(e: &mut Engine, s: &mut State, show: usize, path: &Path) -> Vec<PathBuf> {
    use pencilpilot_native::shell::engine::export::{Format, Status, ops as x};
    let dir = path.parent().unwrap().to_path_buf();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    e.apply(s, &Action::File("Export…".into()));
    let t = Instant::now();
    while s.export.videos.is_none() && t.elapsed() < Duration::from_secs(10) {
        window_tick(e, s, Duration::from_millis(5));
    }
    s.export.format = Format::Png;
    s.export.size = 0;
    s.export.scope = 0;
    s.export.loop_only = false;
    s.export.transparent = false;
    s.export.show = show;
    unsafe { std::env::set_var("PENCILPILOT_DIALOG_ANSWER", path.as_os_str()) };
    e.apply(s, &Action::Other(x::START.into()));
    let t = Instant::now();
    let mut idle = 0;
    while t.elapsed() < Duration::from_secs(120) {
        window_tick(e, s, Duration::from_millis(16));
        match &s.export.status {
            Status::Done(_) | Status::Failed(_)
                if s.export.passes.is_empty() && s.export.pass_now.is_none() =>
            {
                break;
            }
            Status::Idle => {
                idle += 1;
                if idle > 200 {
                    break;
                }
            }
            _ => {}
        }
    }
    settle(e, s, 200);
    let mut out: Vec<PathBuf> = walk(&dir);
    out.sort();
    out
}

fn walk(d: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    for x in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = x.path();
        if p.is_dir() {
            v.extend(walk(&p));
        } else {
            v.push(p);
        }
    }
    v
}

/// Whether a picture has ink (dark) in a band of rows around `y`.
fn ink_at(p: &(Vec<u8>, u32, u32), y: u32) -> bool {
    let (px, w, h) = (&p.0, p.1, p.2);
    let ch = px.len() / (w * h) as usize;
    let y0 = (y.saturating_sub(8) * h / H).min(h - 1);
    let y1 = ((y + 8) * h / H).min(h - 1);
    (y0..=y1).any(|yy| {
        (w / 4..w * 3 / 4).any(|x| {
            let i = ((yy * w + x) as usize) * ch;
            px[i] < 120 && px[i + 1] < 120 && px[i + 2] < 120
        })
    })
}

/// Export by stage: every layer, Final, as the view shows, each stage (a file each, named as
/// the current app's `stageFile`), checked by which layers' strokes are in each file. The
/// current app's passes (`exportPasses` + `layersInView`) always show the layers with no
/// stage.
#[test]
fn export_by_stage_pixels() {
    let (mut e, mut s) = plain();
    // a stroke on each layer at frame 0: Clean y 200, Tie-down 400, Rough 600, Background 800
    let ys = [200.0, 400.0, 600.0, 800.0];
    for (li, y) in ys.iter().enumerate() {
        s.active_layer = li;
        go(&mut e, &mut s, 0);
        stroke(&mut e, &mut s, *y);
    }
    // what the canvas shows of them (every layer): a layer it doesn't show isn't exported
    let c = canvas(&mut e, &mut s);
    let vis: Vec<bool> = ys
        .iter()
        .map(|y| ink_at(&(c.clone(), W, H), *y as u32))
        .collect();
    // Clean in clean-up, Tie-down in tie-down; Rough and Background in none
    s.active_layer = 0;
    other(&mut e, &mut s, &format!("{}clean", ops::SET_STAGE));
    s.active_layer = 1;
    other(&mut e, &mut s, &format!("{}tiedown", ops::SET_STAGE));
    s.stage_view = "tiedown".into();
    // (a short cut: frame 0 only matters)
    let base = out_dir().join("b5-export");
    let mut rows = Vec::new();
    let names = ["Clean", "Tie-down", "Rough", "Background"];
    // what the current app's passes show (layersInView: no stage → shown)
    let want: [Want; 4] = [
        ("every", 0, vec![("", vec![true, true, true, true])]),
        ("final", 1, vec![("", vec![true, false, true, true])]),
        ("view", 2, vec![("", vec![false, true, true, true])]),
        (
            "each",
            3,
            vec![
                ("_Tie-down", vec![false, true, true, true]),
                ("_Clean-up", vec![true, false, true, true]),
            ],
        ),
    ];
    let mut pass = true;
    for (tag, show, files_want) in want.iter() {
        let path = base.join(tag).join("walk.png");
        // (the stage light table on: never in an export)
        s.table_stage = Some("clean".into());
        let files = export_png(&mut e, &mut s, *show, &path);
        s.table_stage = None;
        for (suffix, layers_want) in files_want {
            let first = files.iter().find(|f| {
                let n = f.file_name().unwrap().to_string_lossy().to_string();
                if suffix.is_empty() {
                    n.starts_with("walk") && !n.contains("_Clean") && !n.contains("_Tie")
                } else {
                    n.starts_with(&format!("walk{suffix}"))
                }
            });
            let pic = first.map(|f| read_png(f));
            let got: Option<Vec<bool>> = pic
                .as_ref()
                .map(|p| ys.iter().map(|y| ink_at(p, *y as u32)).collect());
            // (the light table's non-photo blue, anywhere in the file)
            let blue = pic.as_ref().map_or(0, |(px, w, h)| {
                let ch = px.len() / (*w * *h) as usize;
                px.chunks(ch)
                    .filter(|c| c[2] as i32 > c[0] as i32 + 15 && c[2] > 200)
                    .count()
            });
            pass &= blue == 0;
            let layers_want: Vec<bool> = layers_want
                .iter()
                .zip(&vis)
                .map(|(a, b)| *a && *b)
                .collect();
            let ok = got.as_ref() == Some(&layers_want);
            pass &= ok;
            rows.push(json!({"show": tag, "file": first.map(|f| f.display().to_string()),
                "layers": names, "current_app": layers_want, "native": got, "same": ok, "light_table_pixels": blue}));
        }
        rows.push(json!({"show": tag, "files_written": files.len(),
            "names": files.iter().take(4).map(|f| f.file_name().unwrap().to_string_lossy().to_string()).collect::<Vec<_>>()}));
    }
    let _ = std::fs::remove_dir_all(&base);
    save_json(
        "b5-export-stages.json",
        &json!({"canvas_shows": vis, "rows": rows, "pass": pass}),
    );
    assert!(pass);
}

/// The current app's save of the native one (`tools/native-qa/b5_studio.py`, which opened
/// `b5-saved.ppstudio` in the real current app and saved it again), opened by the native
/// app: the stages, the marker, the notes and the holds as they were.
#[test]
fn opens_the_current_app_save() {
    let Some(p) = std::env::var_os("PP_B5_STUDIO_SAVED").map(PathBuf::from) else {
        eprintln!("skipped: PP_B5_STUDIO_SAVED not set");
        return;
    };
    let (mut e, mut s) = plain();
    let id = s.doc_id;
    let copy = out_dir().join("b5-studio-copy.ppstudio");
    std::fs::copy(&p, &copy).unwrap();
    assert!(files::open_path(&mut e, &mut s, &copy));
    let t = Instant::now();
    while s.doc_id == id && t.elapsed() < Duration::from_secs(60) {
        settle(&mut e, &mut s, 20);
    }
    settle(&mut e, &mut s, 100);
    let stages: BTreeMap<String, String> = s
        .sheet
        .tracks
        .iter()
        .zip(&s.layers)
        .filter_map(|(t, l)| {
            s.stages
                .get(&t.layer)
                .map(|st| (l.name.clone(), st.clone()))
        })
        .collect();
    let want: BTreeMap<String, String> = [
        ("Background", "comp"),
        ("Rough", "rough"),
        ("Tie-down", "tiedown"),
        ("Clean", "clean"),
    ]
    .iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect();
    let ci = s.cuts.scenes[0].cuts.len() - 1;
    other(&mut e, &mut s, &cut_ops::name(cut_ops::GO, 0, ci, ""));
    let li = s.layers.iter().position(|l| l.name == "Clean").unwrap();
    let holds: Vec<u32> = s.sheet.tracks[li].cels.iter().map(|c| c.hold).collect();
    let markers: Vec<u32> = s.cuts.scenes[0].markers.iter().map(|m| m.frame).collect();
    let c = &s.cuts.scenes[0].cuts[ci];
    let notes = (c.action.get(&2).cloned(), c.dialogue.get(&5).cloned());
    let pass = stages == want
        && holds == [9, 6, 6, 6, 8, 16]
        && markers == [5]
        && notes == (Some("Bob looks up".into()), Some("Hello".into()));
    save_json(
        "b5-studio-opened.json",
        &json!({"stages": stages, "holds": holds, "markers": markers,
            "notes": format!("{notes:?}"), "pass": pass}),
    );
    assert!(pass);
}

fn pct(v: &mut [f64], q: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let i = ((v.len() as f64 - 1.0) * q).round() as usize;
    (v[i] * 100.0).round() / 100.0
}

/// Scrubbing, switching stage views and painting at 4K with 20 layers (`PP_B5_4K`: the
/// `layers20-4k.ppstudio` fixture), on the GPU as the window shows it: each frame's work
/// (GoToFrame, tick, the GPU picture) against the 6 ms scrubbing budget, with the onion skin
/// on every layer, a stage view, and the stage light table; a stroke's engine work per frame
/// with a stage view on and off.
#[test]
#[ignore = "4K timings: run alone with PP_B5_4K"]
fn timings_at_4k_with_20_layers() {
    let Some(fix) = std::env::var_os("PP_B5_4K").map(PathBuf::from) else {
        eprintln!("skipped: PP_B5_4K not set");
        return;
    };
    let g = match pencilpilot_gpu::Gpu::new() {
        Ok(g) => g,
        Err(err) => {
            eprintln!("skipped: no GPU ({err})");
            return;
        }
    };
    use pencilpilot_native::shell::engine::frames::gpu::Pic;
    init();
    let mut s = State::demo();
    s.onion = false;
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    settle(&mut e, &mut s, 50);
    let id = s.doc_id;
    assert!(files::open_path(&mut e, &mut s, &fix));
    let t = Instant::now();
    while (s.doc_id == id || s.project.saving) && t.elapsed() < Duration::from_secs(120) {
        settle(&mut e, &mut s, 20);
    }
    settle(&mut e, &mut s, 200);
    let (w, h) = (e.painter.width(), e.painter.height());
    assert_eq!((w, h), (3840, 2160));
    let mut comp =
        pencilpilot_gpu::Compositor::new(&g, w, h, brush::srgb_table(), 1024 << 20).unwrap();
    // stages from the names: the stills compositing, Anim 1–2 rough, Anim 3–4 clean-up
    for (i, l) in s.layers.iter().enumerate() {
        let id = s.sheet.tracks[i].layer;
        let st = match l.name.as_str() {
            "Anim 1" | "Anim 2" => Some("rough"),
            "Anim 3" | "Anim 4" => Some("clean"),
            n if n.starts_with("Still") => Some("comp"),
            _ => None,
        };
        if let Some(st) = st {
            s.stages.insert(id, st.into());
        }
    }
    s.active_layer = s.layers.iter().position(|l| l.name == "Anim 4").unwrap();
    let n = s.frames.min(48);
    let show = |e: &mut Engine, s: &mut State, comp: &mut pencilpilot_gpu::Compositor| {
        e.tick(s, Instant::now());
        matches!(e.picture_gpu(s, &g, comp), Pic::Gpu(_))
    };
    let scrub = |e: &mut Engine, s: &mut State, comp: &mut pencilpilot_gpu::Compositor| {
        // (once over the frames first: the drawings up on the GPU)
        for f in 0..n {
            e.apply(s, &Action::GoToFrame(f));
            show(e, s, comp);
        }
        let mut ms = Vec::new();
        let mut gpu = 0;
        for _ in 0..2 {
            for f in 0..n {
                let t = Instant::now();
                e.apply(s, &Action::GoToFrame(f));
                gpu += show(e, s, comp) as u32;
                ms.push(t.elapsed().as_secs_f64() * 1e3);
            }
        }
        let k = ms.len();
        json!({"frames": k, "on_gpu": gpu, "p50": pct(&mut ms, 0.5), "p99": pct(&mut ms, 0.99),
            "max": pct(&mut ms, 1.0), "load": load()})
    };
    let mut rows = serde_json::Map::new();
    let set_onion = |s: &mut State, on: bool, all: bool, k: u32| {
        s.onion = on;
        s.settings.onion.on = on;
        s.settings.onion.layers = if all { "all" } else { "active" }.into();
        s.settings.onion.before = k;
        s.settings.onion.after = k;
    };
    let configs: [Config; 8] = [
        ("base", false, false, 1, "all", None),
        ("onion_active_1", true, false, 1, "all", None),
        ("onion_all_2", true, true, 2, "all", None),
        ("onion_all_5", true, true, 5, "all", None),
        ("view_clean", false, false, 1, "clean", None),
        ("view_final", false, false, 1, "final", None),
        (
            "view_clean_table_rough",
            false,
            false,
            1,
            "clean",
            Some("rough"),
        ),
        ("view_clean_onion_all_2", true, true, 2, "clean", None),
    ];
    for (tag, on, all, k, view, table) in configs {
        set_onion(&mut s, on, all, k);
        s.stage_view = view.into();
        s.table_stage = table.map(str::to_string);
        rows.insert(tag.into(), scrub(&mut e, &mut s, &mut comp));
    }
    // switching stage views: the first picture after each switch
    set_onion(&mut s, false, false, 1);
    s.table_stage = None;
    e.apply(&mut s, &Action::GoToFrame(5));
    show(&mut e, &mut s, &mut comp);
    let mut sw = Vec::new();
    for _ in 0..5 {
        for v in ["clean", "final", "rough", "colour", "all"] {
            s.stage_view = v.into();
            let t = Instant::now();
            let gpu = show(&mut e, &mut s, &mut comp);
            sw.push(t.elapsed().as_secs_f64() * 1e3);
            let _ = gpu;
        }
    }
    let switches = json!({"n": sw.len(), "p50": pct(&mut sw, 0.5), "p99": pct(&mut sw, 0.99),
        "max": pct(&mut sw, 1.0), "load": load()});
    // a stroke at 165 Hz (6 ms of pointer a frame): its engine work per frame, view all and
    // a clean-up view (the active layer, Anim 4, is in it)
    let mut pen = serde_json::Map::new();
    for view in ["all", "clean", "all", "clean"] {
        s.stage_view = view.into();
        s.tool = Tool::Brush;
        s.brush_id = "deevad-liner".into();
        s.set_brush_px(12.0);
        e.apply(&mut s, &Action::GoToFrame(3));
        show(&mut e, &mut s, &mut comp);
        let mut ms = Vec::new();
        let mut k = 0u32;
        for stroke_i in 0..6 {
            let y = 400.0 + stroke_i as f32 * 200.0;
            for i in 0..=120u32 {
                let ph = match i {
                    0 => Phase::Down,
                    120 => Phase::Up,
                    _ => Phase::Move,
                };
                let t = Instant::now();
                // three pointer samples a frame (every 2 ms)
                for j in 0..3 {
                    let x = 300.0 + (i * 3 + j) as f32 * 8.0;
                    let ph = if j == 0 { ph } else { Phase::Move };
                    if ph == Phase::Up && j > 0 {
                        continue;
                    }
                    k += 1;
                    e.pointer(
                        &mut s,
                        ph,
                        Sample {
                            x,
                            y,
                            pressure: 0.8,
                            tilt: (0.0, 0.0),
                            ms: k * 2,
                        },
                    );
                }
                show(&mut e, &mut s, &mut comp);
                ms.push(t.elapsed().as_secs_f64() * 1e3);
            }
        }
        let key = if pen.contains_key(view) {
            format!("{view}_2")
        } else {
            view.to_string()
        };
        pen.insert(
            key,
            json!({"frames": ms.len(), "p50": pct(&mut ms, 0.5), "p99": pct(&mut ms, 0.99),
                "max": pct(&mut ms, 1.0), "load": load()}),
        );
        // (the strokes undone: the next run paints the same)
        for _ in 0..6 {
            e.apply(&mut s, &Action::Undo);
        }
        settle(&mut e, &mut s, 50);
    }
    // what the GPU shows (read back: the GPU's work done), frame 5: a stage view is the
    // same picture as the left-out layers' eyes closed (and the eyes stay as they were);
    // the onion skin and the light table change it; the time with the read-back
    let look = |e: &mut Engine, s: &mut State, comp: &mut pencilpilot_gpu::Compositor| {
        e.apply(s, &Action::GoToFrame(5));
        for _ in 0..4 {
            show(e, s, comp);
        }
        let t = Instant::now();
        show(e, s, comp);
        let px = comp.read_back(&g).unwrap();
        (px, t.elapsed().as_secs_f64() * 1e3)
    };
    let differ = |a: &[u8], b: &[u8]| {
        a.chunks(4)
            .zip(b.chunks(4))
            .filter(|(x, y)| (0..3).any(|c| x[c].abs_diff(y[c]) > 2))
            .count()
    };
    set_onion(&mut s, false, false, 1);
    s.stage_view = "all".into();
    s.table_stage = None;
    let (base, base_ms) = look(&mut e, &mut s, &mut comp);
    s.stage_view = "clean".into();
    let eyes_before: Vec<bool> = s.layers.iter().map(|l| l.visible).collect();
    let (view, view_ms) = look(&mut e, &mut s, &mut comp);
    let eyes_kept = s.layers.iter().map(|l| l.visible).collect::<Vec<_>>() == eyes_before;
    let hidden = frames::view_hidden_layers(&s);
    s.stage_view = "all".into();
    for (i, t) in s.sheet.tracks.clone().iter().enumerate() {
        if hidden.contains(&t.layer) {
            s.layers[i].visible = false;
        }
    }
    // (an eye is a layer change the painter has to know: as the panel sends it)
    pencilpilot_native::shell::engine::frames::catch_up(&mut e, &s);
    settle(&mut e, &mut s, 50);
    let (eyes, _) = look(&mut e, &mut s, &mut comp);
    for (i, v) in eyes_before.iter().enumerate() {
        s.layers[i].visible = *v;
    }
    pencilpilot_native::shell::engine::frames::catch_up(&mut e, &s);
    settle(&mut e, &mut s, 50);
    s.stage_view = "clean".into();
    s.table_stage = Some("rough".into());
    let (table, table_ms) = look(&mut e, &mut s, &mut comp);
    s.table_stage = None;
    s.stage_view = "all".into();
    set_onion(&mut s, true, true, 5);
    let (onion, onion_ms) = look(&mut e, &mut s, &mut comp);
    set_onion(&mut s, false, false, 1);
    let checks = json!({
        "view_clean_vs_all_pixels_differing": differ(&view, &base),
        "view_clean_vs_eyes_closed_pixels_differing": differ(&view, &eyes),
        "eyes_unchanged_by_view": eyes_kept,
        "light_table_vs_view_pixels_differing": differ(&table, &view),
        "onion_all_5_vs_off_pixels_differing": differ(&onion, &base),
        "with_read_back_ms": {"base": base_ms, "view_clean": view_ms, "table": table_ms, "onion_all_5": onion_ms},
    });
    save_json(
        "b5-timings-4k.json",
        &json!({"gpu_checks": checks, "scrub_ms": rows, "switch_view_ms": switches, "pen_engine_work_per_frame_ms": pen,
            "budget_scrub_ms": 6.0, "cpus": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0)}),
    );
}

/// New layers and stage views: a new layer made in a one-stage view is in that stage; New
/// layer from this made in a view that leaves the new layer out (the current app's
/// `traceLayer` then shows the new layer's stage: `setView(oneStageView(stage))`); a view
/// that leaves the active layer out moves it to one it shows (the current app: its top shown
/// paint layer).
#[test]
fn new_layers_and_the_stage_view() {
    let (mut e, mut s) = plain();
    // Rough (layer 2) in rough; a rough view
    s.active_layer = 2;
    other(&mut e, &mut s, &format!("{}rough", ops::SET_STAGE));
    s.stage_view = "rough".into();
    act(&mut e, &mut s, Action::NewLayer);
    let new_id = s.sheet.tracks[s.active_layer].layer;
    let new_stage = s.stages.get(&new_id).cloned();
    // New layer from this on Rough, in the rough view: a tie-down layer the view leaves out
    s.active_layer = s
        .sheet
        .tracks
        .iter()
        .position(|t| {
            s.stages.get(&t.layer).map(String::as_str) == Some("rough") && t.layer != new_id
        })
        .unwrap();
    other(&mut e, &mut s, ops::TRACE);
    let traced = s.sheet.tracks[s.active_layer].layer;
    let traced_hidden = frames::view_hidden_layers(&s).contains(&traced);
    let view_after_trace = s.stage_view.clone();
    let pass = new_stage.as_deref() == Some("rough") && !traced_hidden;
    save_json(
        "b5-view-new-layers.json",
        &json!({"new_layer_stage_in_rough_view": new_stage,
            "traced_layer_left_out_by_view": traced_hidden, "view_after_trace": view_after_trace,
            "current_app": "view switches to the traced layer's stage (Tie-down)", "pass": pass}),
    );
    assert!(pass);
}
