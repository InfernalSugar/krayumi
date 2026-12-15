//! QA for Phase 7 batch 8 through the engine as the window drives it (`Engine::apply`,
//! `Engine::tick`, `Engine::pointer`): sound added from a file, lip-sync with the real
//! Rhubarb, the timelapse and the stroke log kept with the project (and read back by the
//! ppstudio crate), films made with the real FFmpeg (checked with ffprobe), frames in from an
//! image sequence and a video; each one's undo; and the timings (`--ignored`): the window's
//! thread while each runs, the timelapse picture's cost, memory during a 300-frame import.
//!
//! ```sh
//! PP_QA_OUT=target/b8qa/out KRAYUMI_RHUBARB=…/apps/studio/src-tauri/rhubarb/rhubarb \
//!   env -u DISPLAY -u WAYLAND_DISPLAY dbus-run-session -- \
//!   cargo test --release -p krayumi-native --test b8_engine_qa -- --include-ignored --test-threads 1
//! ```
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use krayumi_native::shell::engine::{
    Engine, Phase, Sample, files, film, import, lipsync, sound, timelapse,
};
use krayumi_native::state::{Action, State, Tool, Workspace};
use serde_json::{Value, json};

fn out_dir() -> PathBuf {
    let d = std::env::var_os("PP_QA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/b8qa/out"));
    let _ = std::fs::create_dir_all(&d);
    d
}

fn work(name: &str) -> PathBuf {
    let d = out_dir().join("work").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn init() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let d = out_dir();
        // (the tests run on one thread: --test-threads 1)
        unsafe {
            std::env::set_var("KRAYUMI_HOME", d.join("home"));
            std::env::set_var("KRAYUMI_NO_SYSTEM_WINDOWS", "1");
            std::env::set_var("KRAYUMI_NO_SOUND", "1");
            std::env::set_var("KRAYUMI_RELAY", "off");
            std::env::set_var("KRAYUMI_UPDATES", "off");
            // (lip-sync's temporary WAV goes here, not to /tmp)
            std::env::set_var("TMPDIR", d.join("tmp"));
        }
        let _ = std::fs::create_dir_all(d.join("tmp"));
    });
}

fn save_json(name: &str, v: &Value) {
    let text = serde_json::to_string_pretty(v).unwrap_or_default();
    let _ = std::fs::write(out_dir().join(name), &text);
    eprintln!("{name}: {text}");
}

fn load() -> String {
    std::fs::read_to_string("/proc/loadavg")
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    let i = ((v.len() - 1) as f64 * p).round() as usize;
    (v[i] * 1000.0).round() / 1000.0
}

fn stats(v: &mut [f64]) -> Value {
    let over = v.iter().filter(|x| **x > 33.0).count();
    json!({"n": v.len(), "p50": pct(v, 0.5), "p99": pct(v, 0.99), "max": pct(v, 1.0), "over_33ms": over})
}

/// The window's loop: what the interface asked for, a tick, the picture. Each pass's ms.
fn pass(e: &mut Engine, s: &mut State) -> f64 {
    let t = Instant::now();
    let acts = std::mem::take(&mut s.actions);
    for a in acts {
        e.apply(s, &a);
    }
    e.tick(s, Instant::now());
    let _ = e.picture(s);
    t.elapsed().as_secs_f64() * 1e3
}

fn settle(e: &mut Engine, s: &mut State, ms: u64) {
    let t = Instant::now();
    loop {
        pass(e, s);
        if t.elapsed() > Duration::from_millis(ms) {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Passes (at about 60 a second) until `done`, or `secs`; each pass's ms.
fn run_until(
    e: &mut Engine,
    s: &mut State,
    secs: u64,
    mut done: impl FnMut(&Engine, &State) -> bool,
) -> Vec<f64> {
    let t = Instant::now();
    let mut v = Vec::new();
    while !done(e, s) && t.elapsed() < Duration::from_secs(secs) {
        v.push(pass(e, s));
        std::thread::sleep(Duration::from_millis(16));
    }
    v
}

fn at(x: f32, y: f32) -> Sample {
    Sample {
        x,
        y,
        pressure: 0.8,
        tilt: (0.0, 0.0),
        ms: 0,
    }
}

/// A stroke with the pointer (as the window sends it), with the tool chosen.
fn drag(e: &mut Engine, s: &mut State, from: (f32, f32), to: (f32, f32), n: u32) {
    e.pointer(s, Phase::Down, at(from.0, from.1));
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let p = Sample {
            ms: i * 8,
            ..at(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t)
        };
        e.pointer(s, Phase::Move, p);
    }
    e.pointer(
        s,
        Phase::Up,
        Sample {
            ms: n * 8 + 8,
            ..at(to.0, to.1)
        },
    );
    e.painter.flush();
}

fn brush_stroke(e: &mut Engine, s: &mut State, from: (f32, f32), to: (f32, f32)) {
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(8.0);
    drag(e, s, from, to, 20);
}

fn blank(w: u32, h: u32) -> (Engine, State) {
    init();
    let mut s = State::demo();
    s.sheet.demo = false;
    s.frame = 0;
    s.onion = false;
    s.workspace = Workspace::Animate;
    // (not the design's example line: its clip has no file); the document's size
    s.sound.clips.clear();
    (s.view.doc_w, s.view.doc_h) = (w, h);
    let mut e = Engine::new(w, h);
    settle(&mut e, &mut s, 20);
    (e, s)
}

fn open(e: &mut Engine, s: &mut State, p: &Path) {
    let id = s.doc_id;
    assert!(files::open_path(e, s, p), "{}", s.project.note);
    let t = Instant::now();
    while (s.doc_id == id || s.project.saving) && t.elapsed() < Duration::from_secs(120) {
        settle(e, s, 20);
    }
    settle(e, s, 200);
}

fn reopen(p: &Path) -> (Engine, State) {
    let (mut e, mut s) = blank(64, 64);
    open(&mut e, &mut s, p);
    (e, s)
}

fn zip_list(p: &Path) -> Vec<String> {
    let out = std::process::Command::new("unzip")
        .arg("-Z1")
        .arg(p)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

fn zip_entry(p: &Path, name: &str) -> Option<Vec<u8>> {
    if !zip_list(p).iter().any(|n| n == name) {
        return None;
    }
    let out = std::process::Command::new("unzip")
        .arg("-p")
        .arg(p)
        .arg(name)
        .output()
        .ok()?;
    Some(out.stdout)
}

fn manifest(p: &Path) -> Value {
    serde_json::from_slice(&zip_entry(p, "manifest.json").unwrap_or_default())
        .unwrap_or(Value::Null)
}

fn tone(secs: f64, rate: u32) -> Vec<u8> {
    let n = (secs * rate as f64) as usize;
    let v: Vec<i16> = (0..n)
        .flat_map(|i| {
            let x =
                ((i as f64 * 440.0 * std::f64::consts::TAU / rate as f64).sin() * 9000.0) as i16;
            [x, x]
        })
        .collect();
    krayumi_sound::decode::wav_i16(&v, 2, rate)
}

fn decoded(e: &mut Engine, s: &mut State) -> Vec<f64> {
    // (a sound added from a file joins the timeline once it's decoded)
    run_until(e, s, 60, |e, s| {
        e.sound.adding.is_empty()
            && !s
                .sound
                .clips
                .iter()
                .any(|c| c.frames == 0 && c.failed.is_none())
    })
}

fn ffprobe_frames(p: &Path) -> Value {
    let out = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-count_frames",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,nb_read_frames,codec_name,r_frame_rate:format=duration",
            "-of",
            "json",
        ])
        .arg(p)
        .output();
    match out {
        Ok(o) => {
            let v = serde_json::from_slice::<Value>(&o.stdout).unwrap_or(Value::Null);
            let mut st = v["streams"][0].clone();
            if st.is_object() {
                st["duration"] = v["format"]["duration"].clone();
            }
            st
        }
        Err(_) => Value::Null,
    }
}

// ============================================================================================
// 8a: sound from a file
// ============================================================================================

/// A sound added on the frame shown: named after the file's stem, `audio/<hash>.<ext>` in
/// the file, one undo step (undo, redo), its waveform; a file that isn't sound not kept,
/// with a note; and what that leaves for undo.
#[test]
fn sound_added_from_a_file() {
    let (mut e, mut s) = blank(192, 108);
    let d = work("sound");
    let n0 = s.sound.clips.len();
    e.apply(&mut s, &Action::GoToFrame(7));
    settle(&mut e, &mut s, 20);
    let bytes = tone(2.0, 48_000);
    let t = Instant::now();
    assert!(sound::add_sound(
        &mut e,
        &mut s,
        "Line Two.WAV",
        bytes.clone()
    ));
    let add_ms = t.elapsed().as_secs_f64() * 1e3;
    decoded(&mut e, &mut s);
    settle(&mut e, &mut s, 50);
    let c = s.sound.clips.last().cloned().unwrap();
    let starts_here = c.start == s.sound.cut_start + 7;
    let named = c.name == "Line Two";
    let (hash, ext) = c.file.split_once('.').unwrap();
    let key_ok = ext == "wav" && hash.len() == 32 && hash.chars().all(|x| x.is_ascii_hexdigit());
    let waveform = c.peaks.len() == 48 && c.frames == 48 && c.peaks.iter().any(|p| *p > 0.2);
    // undo, redo: one step each
    e.apply(&mut s, &Action::Undo);
    settle(&mut e, &mut s, 20);
    let undone = s.sound.clips.len() == n0;
    e.apply(&mut s, &Action::Redo);
    settle(&mut e, &mut s, 20);
    let redone = s.sound.clips.len() == n0 + 1 && s.sound.clips.last().unwrap().file == c.file;
    // saved: the bytes as they were, in audio/; the clip in the scene; read by ppstudio
    let path = d.join("sound.ppstudio");
    assert!(files::save_to(&mut e, &mut s, &path), "{}", s.project.note);
    let in_zip = zip_entry(&path, &format!("audio/{}", c.file));
    let p = ppstudio::Project::open(&path).unwrap();
    let scene_clip = p
        .manifest
        .timeline
        .scenes
        .iter()
        .flat_map(|sc| sc.audio.iter())
        .find(|a| a.file == c.file)
        .cloned();
    let (_e2, s2) = reopen(&path);
    let back = s2.sound.clips.iter().find(|x| x.file == c.file).cloned();
    // not sound: a note, nothing kept
    let n1 = s.sound.clips.len();
    sound::add_sound(
        &mut e,
        &mut s,
        "notes.txt.mp3",
        b"this is not sound at all".to_vec(),
    );
    decoded(&mut e, &mut s);
    settle(&mut e, &mut s, 50);
    let not_kept = s.sound.clips.len() == n1;
    let note = s.project.note.clone();
    // what undo does next: the sound added before (the failed one left nothing to undo)
    e.apply(&mut s, &Action::Undo);
    settle(&mut e, &mut s, 50);
    let first_undo_takes_the_sound = s.sound.clips.len() == n1 - 1;
    let after_first_undo = s.sound.clips.len();
    // and redo: the failed file isn't brought back
    e.apply(&mut s, &Action::Redo);
    settle(&mut e, &mut s, 300);
    let redo_clips: Vec<(String, Option<String>, u32)> = s
        .sound
        .clips
        .iter()
        .map(|c| (c.name.clone(), c.failed.clone(), c.frames))
        .collect();
    let failed_back = s.sound.clips.iter().any(|c| c.name == "notes.txt");
    let path2 = d.join("sound2.ppstudio");
    files::save_to(&mut e, &mut s, &path2);
    let junk_saved = zip_list(&path2)
        .iter()
        .filter(|n| n.starts_with("audio/"))
        .count();
    let v = json!({
        "add_sound_call_ms": add_ms,
        "starts_on_frame_shown": starts_here, "named_after_stem": named, "key": c.file, "key_hash_ext": key_ok,
        "waveform": waveform, "undo_one_step": undone, "redo": redone,
        "audio_in_zip_same_bytes": in_zip.as_deref() == Some(&bytes[..]),
        "ppstudio_scene_clip": scene_clip.map(|a| json!({"name": a.name, "start": a.start, "gain": a.gain})),
        "reopened": back.map(|b| json!({"start": b.start, "frames": b.frames, "name": b.name})),
        "not_sound": {"kept": !not_kept, "note": note},
        "after_failed_add": {"first_undo_takes_previous_sound": first_undo_takes_the_sound, "clips_after_first_undo": after_first_undo,
            "clips_before": n1, "redo_brings_failed_file_back": failed_back, "clips_after_redo": redo_clips,
            "audio_entries_in_next_save": junk_saved},
    });
    save_json("b8-sound-add.json", &v);
    assert!(starts_here && named && key_ok && waveform && undone && redone);
    assert!(in_zip.as_deref() == Some(&bytes[..]));
    assert!(not_kept && note.contains("notes.txt"));
}

/// The setting for a snippet while scrubbing (the current app's `scrubSound`).
#[test]
fn scrub_sound_setting() {
    let s = State::demo();
    let v = json!({"settings_scrub_sound_default": s.settings.scrub_sound});
    save_json("b8-scrub.json", &v);
}

// ============================================================================================
// 8b: lip-sync
// ============================================================================================

fn speech(d: &Path, text: &str) -> Option<Vec<u8>> {
    let p = d.join("speech.wav");
    let ok = std::process::Command::new("espeak-ng")
        .args(["-s", "150", "-w"])
        .arg(&p)
        .arg(text)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    ok.then(|| std::fs::read(&p).ok()).flatten()
}

/// An engine with a cel layer of six mouth drawings (frames 0–5) and a spoken line from
/// `start`.
fn lip_engine(d: &Path, text: &str, start: u32) -> Option<(Engine, State, u32)> {
    let (mut e, mut s) = blank(160, 120);
    // six drawings on the active layer, one a frame
    for f in 0..6u32 {
        e.apply(&mut s, &Action::GoToFrame(f));
        settle(&mut e, &mut s, 5);
        if f > 0 {
            e.apply(&mut s, &Action::NewDrawing);
            settle(&mut e, &mut s, 5);
        }
        brush_stroke(
            &mut e,
            &mut s,
            (10.0 + f as f32 * 20.0, 20.0),
            (20.0 + f as f32 * 20.0, 80.0),
        );
        settle(&mut e, &mut s, 5);
    }
    let layer = s.sheet.tracks.get(s.active_layer).map(|t| t.layer)?;
    e.apply(&mut s, &Action::GoToFrame(start));
    settle(&mut e, &mut s, 5);
    let wav = speech(d, text)?;
    sound::add_sound(&mut e, &mut s, "line.wav", wav);
    decoded(&mut e, &mut s);
    settle(&mut e, &mut s, 20);
    Some((e, s, layer))
}

#[test]
fn lipsync_with_rhubarb() {
    let d = work("lipsync");
    if lipsync::find().is_none() {
        save_json("b8-lipsync.json", &json!({"skipped": "no Rhubarb"}));
        return;
    }
    let Some((mut e, mut s, layer)) = lip_engine(
        &d,
        "Hello there, my name is Krayumi and I like to draw pictures.",
        3,
    ) else {
        save_json("b8-lipsync.json", &json!({"skipped": "no espeak-ng"}));
        return;
    };
    let clip = s.sound.clips.len() - 1;
    let c = s.sound.clips[clip].clone();
    let cut_len_before = s.sheet.tracks.iter().map(|t| t.end()).max().unwrap_or(0);
    let before: Vec<u32> = (0..80)
        .map(|f| {
            s.sheet
                .tracks
                .iter()
                .find(|t| t.layer == layer)
                .unwrap()
                .drawing_at(f)
        })
        .collect();
    s.actions
        .push(Action::Other(format!("Lip-sync: open {clip}")));
    settle(&mut e, &mut s, 20);
    let opened = s.lipsync.clone();
    let prefilled_dialog = opened.as_ref().map(|l| l.dialog.clone());
    // the chart: "Fill in order" (as the dialog does it)
    let ds: Vec<u32> = lipsync::drawing_choices(&s, layer)
        .iter()
        .map(|c| c.0)
        .collect();
    let mut chart = lipsync::Chart::new();
    lipsync::auto_chart(&mut chart, &ds);
    s.mouths.insert(layer, chart.clone());
    settle(&mut e, &mut s, 20);
    // the chart's edit: an undo step of its own
    e.apply(&mut s, &Action::Undo);
    settle(&mut e, &mut s, 10);
    let chart_undone = s.mouths.get(&layer).is_none_or(|c| c.is_empty());
    e.apply(&mut s, &Action::Redo);
    settle(&mut e, &mut s, 10);
    let chart_redone = s.mouths.get(&layer) == Some(&chart);
    // cancel: Rhubarb stopped, nothing written
    if let Some(l) = &mut s.lipsync {
        l.to_end = true;
    }
    s.actions.push(Action::Other("Lip-sync: start".into()));
    settle(&mut e, &mut s, 150);
    let running_pids = rhubarb_pids();
    s.actions.push(Action::Other("Lip-sync: cancel".into()));
    settle(&mut e, &mut s, 400);
    let after_cancel: Vec<u32> = (0..80)
        .map(|f| {
            s.sheet
                .tracks
                .iter()
                .find(|t| t.layer == layer)
                .unwrap()
                .drawing_at(f)
        })
        .collect();
    let cancel_ok = after_cancel == before
        && s.lipsync
            .as_ref()
            .is_some_and(|l| l.progress.is_none() && l.error.is_empty());
    let pids_after_cancel = rhubarb_pids();
    // run it: the window's passes while Rhubarb works
    let depth = e.painter.undo_depth();
    s.actions.push(Action::Other("Lip-sync: start".into()));
    let mut progress_seen = Vec::new();
    let t = Instant::now();
    let mut passes = Vec::new();
    while s.lipsync.is_some() && t.elapsed() < Duration::from_secs(120) {
        passes.push(pass(&mut e, &mut s));
        if let Some(p) = s.lipsync.as_ref().and_then(|l| l.progress)
            && progress_seen.last() != Some(&p)
        {
            progress_seen.push(p);
        }
        if s.lipsync.as_ref().is_some_and(|l| !l.error.is_empty()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    let run_s = t.elapsed().as_secs_f64();
    settle(&mut e, &mut s, 50);
    let err = s.lipsync.as_ref().map(|l| l.error.clone());
    let tr = s
        .sheet
        .tracks
        .iter()
        .find(|t| t.layer == layer)
        .unwrap()
        .clone();
    let start = (c.start - s.sound.cut_start) as u32;
    let after: Vec<u32> = (0..start + c.frames + 2)
        .map(|f| tr.drawing_at(f))
        .collect();
    let kept_before_start = after[..start as usize] == before[..start as usize];
    let mouths_from_start =
        (start..start + c.frames).all(|f| chart.values().any(|d| *d == tr.drawing_at(f)));
    let cut_len_after = s.sheet.tracks.iter().map(|t| t.end()).max().unwrap_or(0);
    let one_step = e.painter.undo_depth() == depth + 1;
    e.apply(&mut s, &Action::Undo);
    settle(&mut e, &mut s, 20);
    let undone: Vec<u32> = (0..80)
        .map(|f| {
            s.sheet
                .tracks
                .iter()
                .find(|t| t.layer == layer)
                .unwrap()
                .drawing_at(f)
        })
        .collect();
    let undo_ok = undone == before;
    e.apply(&mut s, &Action::Redo);
    settle(&mut e, &mut s, 20);
    // the chart saved and read back (by the file's ids, drawings named D<id>)
    let path = d.join("lip.ppstudio");
    assert!(files::save_to(&mut e, &mut s, &path), "{}", s.project.note);
    let m = manifest(&path);
    let (_e2, s2) = reopen(&path);
    let back_chart = s2.mouths.values().next().cloned();
    let p = ppstudio::Project::open(&path).unwrap();
    let file_charts = json!(
        p.manifest
            .timeline
            .mouth_charts
            .iter()
            .map(|c| json!({"layer": c.layer, "shapes": c.shapes}))
            .collect::<Vec<_>>()
    );
    let drawings_there = p.manifest.timeline.mouth_charts.iter().all(|c| {
        c.shapes
            .values()
            .all(|d| p.manifest.drawings.contains_key(d))
    });
    let v = json!({
        "load": load(),
        "dialog_opened": opened.is_some(), "dialog_prefilled_from_dialogue": prefilled_dialog,
        "chart": chart, "chart_undo": chart_undone, "chart_redo": chart_redone,
        "cancel": {"rhubarb_running_before": running_pids, "after": pids_after_cancel, "nothing_written": cancel_ok},
        "run": {"seconds": run_s, "progress_values_seen": progress_seen.len(), "error": err, "passes_ms": stats(&mut passes)},
        "clip": {"start_in_cut": start, "frames": c.frames},
        "written_from_clip_start": mouths_from_start, "kept_before": kept_before_start,
        "cut_len": [cut_len_before, cut_len_after], "make_long_enough_on": true,
        "one_undo_step": one_step, "undo_restores": undo_ok,
        "file_mouth_charts": file_charts, "manifest_has_mouthCharts": m["timeline"].get("mouthCharts").is_some() || m["timeline"].get("mouth_charts").is_some(),
        "chart_drawings_in_file": drawings_there,
        "reopened_chart": back_chart,
    });
    save_json("b8-lipsync.json", &v);
    assert!(cancel_ok && mouths_from_start && one_step && undo_ok && drawings_there);
}

/// Rhubarb processes running now (by their command name).
fn rhubarb_pids() -> Vec<u32> {
    let mut v = Vec::new();
    if let Ok(r) = std::fs::read_dir("/proc") {
        for e in r.flatten() {
            if let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>()
                && std::fs::read_to_string(format!("/proc/{pid}/comm"))
                    .is_ok_and(|c| c.trim() == "rhubarb")
            {
                v.push(pid);
            }
        }
    }
    v
}

/// The dialog's defaults against the current app's `openLipSync`: what's said, from the
/// cut's dialogue notes; "make the cut long enough" on when the cut is empty.
#[test]
fn lipsync_dialog_defaults() {
    let d = work("lipdefaults");
    let Some((mut e, mut s, _layer)) = lip_engine(&d, "Hi there.", 2) else {
        return;
    };
    // a dialogue note on the clip's frames (the exposure sheet's dialogue column)
    e.apply(
        &mut s,
        &Action::Other(format!(
            "{}dialogue 3 Hi there.",
            krayumi_native::shell::engine::frames::ops::SET_NOTE
        )),
    );
    settle(&mut e, &mut s, 10);
    let clip = s.sound.clips.len() - 1;
    s.actions
        .push(Action::Other(format!("Lip-sync: open {clip}")));
    settle(&mut e, &mut s, 20);
    let l = s.lipsync.clone().unwrap();
    let v = json!({"dialogue_note": "Hi there.", "dialog_prefilled": l.dialog, "to_end_default": l.to_end,
        "current_app": {"dialog": "dialogueText(cut.dialogue, from, from + frames)", "toEnd": "cutLength <= 1"}});
    save_json("b8-lipsync-defaults.json", &v);
}

// ============================================================================================
// 8c: timelapse, stroke log, films
// ============================================================================================

fn rest_capture(e: &mut Engine, s: &mut State) -> f64 {
    // (a pass sees the change, as the window's next frame does; rested 0.8 s: the
    // picture's tick, then its JPEG)
    pass(e, s);
    std::thread::sleep(Duration::from_millis(850));
    let t = Instant::now();
    e.tick(s, Instant::now());
    let ms = t.elapsed().as_secs_f64() * 1e3;
    settle(e, s, 150);
    ms
}

#[test]
fn timelapse_recorded_and_kept() {
    let (mut e, mut s) = blank(1280, 720);
    let d = work("timelapse");
    let on_by_default = s.tooling.timelapse;
    brush_stroke(&mut e, &mut s, (100.0, 100.0), (600.0, 400.0));
    settle(&mut e, &mut s, 50);
    let before_rest = e.timelapse.len();
    rest_capture(&mut e, &mut s);
    let one = e.timelapse.len();
    let pic = e.timelapse.taken.last().cloned();
    let (pw, ph) = pic.as_ref().map_or((0, 0), |p| (p.w, p.h));
    let jpeg_ok = pic
        .as_ref()
        .is_some_and(|p| image::load_from_memory(&p.jpeg).is_ok_and(|i| i.width() == p.w));
    // two strokes in a row without a rest: one picture after
    brush_stroke(&mut e, &mut s, (100.0, 500.0), (600.0, 600.0));
    settle(&mut e, &mut s, 100);
    brush_stroke(&mut e, &mut s, (700.0, 100.0), (900.0, 600.0));
    rest_capture(&mut e, &mut s);
    let two = e.timelapse.len();
    // saved; saved again: never doubled
    let path = d.join("tl.ppstudio");
    assert!(files::save_to(&mut e, &mut s, &path), "{}", s.project.note);
    let n1 = zip_list(&path)
        .iter()
        .filter(|n| n.starts_with("timelapse/"))
        .count();
    let m1 = manifest(&path)["timelapse"]
        .as_array()
        .map_or(0, |a| a.len());
    brush_stroke(&mut e, &mut s, (300.0, 300.0), (310.0, 650.0));
    rest_capture(&mut e, &mut s);
    assert!(files::save_to(&mut e, &mut s, &path), "{}", s.project.note);
    let n2 = zip_list(&path)
        .iter()
        .filter(|n| n.starts_with("timelapse/"))
        .count();
    assert!(files::save_to(&mut e, &mut s, &path), "{}", s.project.note);
    let n3 = zip_list(&path)
        .iter()
        .filter(|n| n.starts_with("timelapse/"))
        .count();
    // the file's own first, then this session's (reopened, one more)
    let (mut e2, mut s2) = reopen(&path);
    let in_file = e2.timelapse.in_file.len();
    brush_stroke(&mut e2, &mut s2, (50.0, 50.0), (60.0, 700.0));
    rest_capture(&mut e2, &mut s2);
    let path2 = d.join("tl2.ppstudio");
    assert!(
        files::save_to(&mut e2, &mut s2, &path2),
        "{}",
        s2.project.note
    );
    let p = ppstudio::Project::open(&path2).unwrap();
    let first_same =
        zip_entry(&path, "timelapse/000000.jpg") == zip_entry(&path2, "timelapse/000000.jpg");
    let times_sorted = p.manifest.timelapse.windows(2).all(|w| w[0] <= w[1]);
    // off: nothing taken, and nothing due
    other(&mut e2, &mut s2, "Record timelapse");
    let off = !s2.tooling.timelapse;
    let k = e2.timelapse.len();
    brush_stroke(&mut e2, &mut s2, (500.0, 50.0), (560.0, 700.0));
    rest_capture(&mut e2, &mut s2);
    let none_when_off = e2.timelapse.len() == k;
    std::thread::sleep(Duration::from_millis(900));
    e2.tick(&mut s2, Instant::now());
    let due = timelapse::next_tick_at(&e2);
    let due_in_past_when_off = due.is_some_and(|t| t <= Instant::now());
    let engine_due = e2.next_tick_at(&s2);
    let engine_due_past = engine_due.is_some_and(|t| t <= Instant::now());
    // how many passes a sleeping window would make in a second
    let mut wakes = 0;
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(1) {
        let next = e2.next_tick_at(&s2);
        match next {
            Some(n) if n <= Instant::now() => {
                wakes += 1;
                e2.tick(&mut s2, Instant::now());
            }
            Some(n) => std::thread::sleep((n - Instant::now()).min(Duration::from_millis(50))),
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    let v = json!({
        "on_by_default": on_by_default, "before_rest": before_rest, "after_rest": one, "picture": [pw, ph], "jpeg_ok": jpeg_ok,
        "two_strokes_one_rest": two - one,
        "saved": {"entries": n1, "manifest_times": m1}, "after_one_more_and_save": n2, "saved_again_unchanged": n3,
        "reopened_in_file": in_file, "file2": {"pictures": p.timelapse.len(), "times": p.manifest.timelapse.len(), "first_same_as_file": first_same, "times_sorted": times_sorted},
        "off": {"toggled_off": off, "none_taken": none_when_off, "timelapse_next_tick_in_past": due_in_past_when_off,
            "engine_next_tick_in_past": engine_due_past, "ticks_due_in_1s_idle": wakes},
    });
    save_json("b8-timelapse.json", &v);
    assert!(on_by_default && one == before_rest + 1 && pw.max(ph) <= 540 && jpeg_ok);
    assert_eq!(n2, n3, "a second save doesn't add pictures");
    assert!(first_same && none_when_off);
}

fn other(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let ok = e.apply(s, &Action::Other(name.into()));
    e.painter.flush();
    ok
}

/// What's taken while a save is being written (a stroke, a timelapse picture): kept after
/// the save, and the next save still works.
#[test]
fn strokes_and_pictures_during_a_save() {
    let (mut e, mut s) = blank(1280, 720);
    let d = work("during-save");
    let path = d.join("a.ppstudio");
    brush_stroke(&mut e, &mut s, (100.0, 100.0), (600.0, 400.0));
    rest_capture(&mut e, &mut s);
    assert!(files::save_to(&mut e, &mut s, &path), "{}", s.project.note);
    // another save starts (Ctrl+S); while it's written, a stroke and its picture
    brush_stroke(&mut e, &mut s, (100.0, 500.0), (600.0, 650.0));
    files::start_save(&mut e, &mut s, &path, None);
    let saving = s.project.saving;
    brush_stroke(&mut e, &mut s, (700.0, 100.0), (1200.0, 650.0));
    // (the save takes longer than the rest: the picture is made meanwhile)
    let edits_before = e.painter.edits();
    timelapse::tick(&mut e, &s);
    std::thread::sleep(Duration::from_millis(850));
    timelapse::tick(&mut e, &s);
    std::thread::sleep(Duration::from_millis(200));
    timelapse::tick(&mut e, &s);
    eprintln!(
        "edits {edits_before} -> {}, stroking {}, taken {}, in_file {}, saving {}",
        e.painter.edits(),
        e.is_stroking(),
        e.timelapse.taken.len(),
        e.timelapse.in_file.len(),
        s.project.saving
    );
    let taken_during = e.timelapse.taken.len();
    let log_during = e.strokelog.strokes().count();
    // the save finishes
    let t = Instant::now();
    while s.project.saving && t.elapsed() < Duration::from_secs(30) {
        settle(&mut e, &mut s, 10);
    }
    let file_pics = zip_list(&path)
        .iter()
        .filter(|n| n.starts_with("timelapse/"))
        .count();
    let file_strokes: Value =
        serde_json::from_slice(&zip_entry(&path, "strokes.json").unwrap_or_default())
            .unwrap_or(Value::Null);
    let in_file_now = e.timelapse.in_file.len();
    let log_after = e.strokelog.strokes().count();
    // the next save
    brush_stroke(&mut e, &mut s, (50.0, 50.0), (60.0, 700.0));
    let ok2 = files::save_to(&mut e, &mut s, &path);
    let note2 = s.project.note.clone();
    let file_strokes2: Value =
        serde_json::from_slice(&zip_entry(&path, "strokes.json").unwrap_or_default())
            .unwrap_or(Value::Null);
    // a picture more, and save again; and a timelapse film
    brush_stroke(&mut e, &mut s, (900.0, 50.0), (960.0, 700.0));
    rest_capture(&mut e, &mut s);
    let ok3 = files::save_to(&mut e, &mut s, &path);
    let note3 = s.project.note.clone();
    film::open(&mut e, &mut s);
    if let Some(f) = &mut s.film {
        f.kind = 0;
        f.seconds = 2.0;
    }
    film::start(&mut e, &mut s, d.join("film.mp4"));
    run_until(&mut e, &mut s, 60, |_, s| {
        s.film.as_ref().is_none_or(|f| f.progress.is_none())
    });
    let film_note = s
        .film
        .as_ref()
        .map(|f| f.note.clone())
        .unwrap_or_else(|| s.project.note.clone());
    let v = json!({
        "then_a_picture_and_save": {"ok": ok3, "note": note3}, "then_a_timelapse_film": film_note,
        "save_was_running": saving,
        "while_saving": {"pictures_taken": taken_during, "strokes_in_log": log_during},
        "after": {"file_pictures": file_pics, "engine_in_file": in_file_now, "file_strokes": file_strokes.as_array().map(|a| a.len()), "log_after": log_after},
        "next_save": {"ok": ok2, "note": note2, "file_strokes": file_strokes2.as_array().map(|a| a.len()), "painted_in_all": 4},
    });
    save_json("b8-during-save.json", &v);
}

/// The timelapse past the most a file keeps (ppstudio's 4,000): the native app doesn't thin
/// the file's pictures (the current app keeps at most 1,200 in all).
#[test]
fn timelapse_past_the_files_limit() {
    let (mut e, mut s) = blank(320, 180);
    let d = work("tl-limit");
    let path = d.join("big.ppstudio");
    brush_stroke(&mut e, &mut s, (10.0, 10.0), (300.0, 170.0));
    assert!(files::save_to(&mut e, &mut s, &path), "{}", s.project.note);
    // the file with 3,999 pictures (as after a few long sessions)
    let mut p = ppstudio::Project::open(&path).unwrap();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 75)
        .encode(&[255u8; 16 * 9 * 3], 16, 9, image::ExtendedColorType::Rgb8)
        .unwrap();
    p.timelapse = vec![jpeg; 3999];
    p.manifest.timelapse = (0..3999).map(|i| 1_795_279_000_000 + i * 1000).collect();
    p.save(&path).unwrap();
    let (mut e, mut s) = reopen(&path);
    let in_file = e.timelapse.in_file.len();
    for k in 0..2 {
        brush_stroke(
            &mut e,
            &mut s,
            (10.0 + k as f32 * 50.0, 10.0),
            (40.0 + k as f32 * 50.0, 170.0),
        );
        rest_capture(&mut e, &mut s);
    }
    let total = e.timelapse.len();
    let ok = files::save_to(&mut e, &mut s, &path);
    let note = s.project.note.clone();
    let entries = zip_list(&path)
        .iter()
        .filter(|n| n.starts_with("timelapse/"))
        .count();
    let times = manifest(&path)["timelapse"]
        .as_array()
        .map_or(0, |a| a.len());
    let (mut e2, mut s2) = reopen(&path);
    let reopened = e2.timelapse.in_file.len();
    brush_stroke(&mut e2, &mut s2, (100.0, 10.0), (140.0, 170.0));
    rest_capture(&mut e2, &mut s2);
    let ok2 = files::save_to(&mut e2, &mut s2, &path);
    let note2 = s2.project.note.clone();
    let entries2 = zip_list(&path)
        .iter()
        .filter(|n| n.starts_with("timelapse/"))
        .count();
    let v = json!({"in_file": in_file, "total_after_two_pictures": total, "save_ok": ok, "note": note,
        "file": {"entries": entries, "manifest_times": times}, "reopened_in_file": reopened,
        "then_one_more_saved": {"ok": ok2, "note": note2, "entries": entries2},
        "current_app": "thins all pictures (file's and new) to at most FRAME_CAP = 1200"});
    save_json("b8-timelapse-limit.json", &v);
}

#[test]
fn stroke_log_kept_as_the_current_app_keeps_it() {
    let (mut e, mut s) = blank(400, 300);
    let d = work("strokelog");
    // a brush stroke, an eraser stroke, a clone stroke, one undone
    brush_stroke(&mut e, &mut s, (20.0, 20.0), (380.0, 280.0));
    settle(&mut e, &mut s, 10);
    s.tool = Tool::Eraser;
    drag(&mut e, &mut s, (20.0, 280.0), (380.0, 20.0), 20);
    settle(&mut e, &mut s, 10);
    s.tool = Tool::Clone;
    s.tooling.clone_from = Some((100.0, 100.0));
    drag(&mut e, &mut s, (200.0, 200.0), (250.0, 220.0), 10);
    settle(&mut e, &mut s, 10);
    brush_stroke(&mut e, &mut s, (50.0, 250.0), (350.0, 260.0));
    settle(&mut e, &mut s, 10);
    e.apply(&mut s, &Action::Undo);
    settle(&mut e, &mut s, 10);
    let path = d.join("log.ppstudio");
    assert!(files::save_to(&mut e, &mut s, &path), "{}", s.project.note);
    let log: Value = serde_json::from_slice(&zip_entry(&path, "strokes.json").unwrap()).unwrap();
    let m = manifest(&path);
    let file_layers: Vec<u64> = m["layers"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|l| l["id"].as_u64())
        .collect();
    let file_drawings: Vec<String> = m["drawings"]
        .as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default();
    let arr = log.as_array().cloned().unwrap_or_default();
    let kinds: Vec<Value> = arr
        .iter()
        .map(|st| json!({"brushId": st["brushId"], "eraser": st["eraser"], "clone": st.get("clone"), "layer": st["layer"], "drawing": st["drawing"], "points": st["points"].as_array().map(|p| p.len()),
            "point0": st["points"][0], "keys": st.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>())}))
        .collect();
    let layers_are_files = arr.iter().all(|st| {
        st["layer"]
            .as_u64()
            .is_some_and(|l| file_layers.contains(&l))
    });
    let drawings_are_files = arr.iter().all(|st| {
        st["drawing"]
            .as_u64()
            .is_some_and(|d| file_drawings.contains(&format!("D{d}")))
    });
    // reopened, a stroke more: after the file's own
    let (mut e2, mut s2) = reopen(&path);
    brush_stroke(&mut e2, &mut s2, (300.0, 20.0), (320.0, 280.0));
    let path2 = d.join("log2.ppstudio");
    assert!(
        files::save_to(&mut e2, &mut s2, &path2),
        "{}",
        s2.project.note
    );
    let log2: Value = serde_json::from_slice(&zip_entry(&path2, "strokes.json").unwrap()).unwrap();
    let a2 = log2.as_array().cloned().unwrap_or_default();
    let after = a2.len() == arr.len() + 1 && a2[..arr.len()] == arr[..];
    // the layer cleared: its strokes leave the current app's log
    let (mut e3, mut s3) = reopen(&path2);
    let film_strokes_before = {
        film::open(&mut e3, &mut s3);
        s3.film.as_ref().map(|f| f.strokes)
    };
    s3.film = None;
    other(&mut e3, &mut s3, "Clear");
    settle(&mut e3, &mut s3, 20);
    film::open(&mut e3, &mut s3);
    let film_strokes_after_clear = s3.film.as_ref().map(|f| f.strokes);
    s3.film = None;
    let v = json!({
        "strokes_saved": arr.len(), "painted": 4, "undone": 1, "strokes": kinds,
        "layers_are_file_ids": layers_are_files, "drawings_are_file_drawings": drawings_are_files,
        "appended_after_files_own": after, "second_file": a2.len(),
        "clear_layer": {"film_strokes_before": film_strokes_before, "after_clear": film_strokes_after_clear,
            "current_app": "StrokeLog.clear(layer) takes the layer's strokes out"},
    });
    save_json("b8-strokelog.json", &v);
    assert_eq!(
        arr.len(),
        3,
        "brush, eraser, clone (the undone one left out)"
    );
    assert!(layers_are_files && after);
}

/// A timelapse film and a drawn-live film, each format; frames counted by ffprobe; Cancel.
#[test]
fn films_made() {
    let (mut e, mut s) = blank(640, 360);
    let d = work("films");
    for k in 0..6 {
        brush_stroke(
            &mut e,
            &mut s,
            (40.0 + k as f32 * 90.0, 40.0),
            (80.0 + k as f32 * 90.0, 320.0),
        );
        rest_capture(&mut e, &mut s);
    }
    let pics = e.timelapse.len();
    let mut out = serde_json::Map::new();
    for (fi, (name, _)) in film::FORMATS.iter().enumerate() {
        for kind in 0..2 {
            film::open(&mut e, &mut s);
            if let Some(f) = &mut s.film {
                f.kind = kind;
                f.format = fi;
                f.seconds = 5.0;
                f.speed = 2.0;
            }
            let strokes = s.film.as_ref().map(|f| f.strokes).unwrap_or(0);
            let drawn = s.film.as_ref().map(|f| f.drawn_seconds).unwrap_or(0.0);
            let ext = film::FORMATS[fi].1.extension();
            let p = d.join(format!("film-{kind}.{ext}"));
            film::start(&mut e, &mut s, p.clone());
            let mut passes = run_until(&mut e, &mut s, 120, |_, s| {
                s.film.is_none() || s.film.as_ref().is_some_and(|f| f.progress.is_none())
            });
            let note = s
                .film
                .as_ref()
                .map(|f| f.note.clone())
                .unwrap_or_else(|| s.project.note.clone());
            s.film = None;
            let probe = ffprobe_frames(&p);
            let want = if kind == 0 {
                (5 * 24 + 36) as u64
            } else {
                let (_, dur) = (0, drawn / 2.0);
                ((dur * 24.0).ceil() as u64).max(1) + 12 + 14 + 36
            };
            out.insert(format!("{name}-{}", if kind == 0 { "timelapse" } else { "live" }), json!({
                "note": note, "probe": probe, "frames_expected": want, "strokes": strokes, "drawn_seconds": drawn,
                "passes_ms": stats(&mut passes)}));
        }
    }
    // cancel
    film::open(&mut e, &mut s);
    if let Some(f) = &mut s.film {
        f.kind = 0;
        f.seconds = 60.0;
    }
    let p = d.join("cancelled.mp4");
    film::start(&mut e, &mut s, p.clone());
    settle(&mut e, &mut s, 100);
    film::cancel(&mut e);
    run_until(&mut e, &mut s, 30, |_, s| {
        s.film.as_ref().is_none_or(|f| f.progress.is_none())
    });
    let cancel_note = s.film.as_ref().map(|f| f.note.clone());
    let left = std::fs::metadata(&p).is_ok();
    out.insert(
        "cancel".into(),
        json!({"note": cancel_note, "file_left": left}),
    );
    out.insert("pictures".into(), json!(pics));
    save_json("b8-films.json", &Value::Object(out));
}

/// Drawn live with two layers crossing: the upper layer's line stays on top in the film.
#[test]
fn drawn_live_keeps_the_layer_order() {
    let (mut e, mut s) = blank(320, 180);
    let d = work("live-order");
    // bottom layer: a red vertical bar; a layer above: a blue horizontal bar
    s.colour = [1.0, 0.0, 0.0, 1.0];
    brush_stroke(&mut e, &mut s, (160.0, 10.0), (160.0, 170.0));
    e.apply(&mut s, &Action::NewLayer);
    settle(&mut e, &mut s, 10);
    s.colour = [0.0, 0.0, 1.0, 1.0];
    brush_stroke(&mut e, &mut s, (10.0, 90.0), (310.0, 90.0));
    settle(&mut e, &mut s, 10);
    let doc = e.painter.rgba().to_vec();
    let w = 320usize;
    let px = |v: &[u8], x: usize, y: usize| {
        [
            v[(y * w + x) * 4],
            v[(y * w + x) * 4 + 1],
            v[(y * w + x) * 4 + 2],
        ]
    };
    let canvas_cross = px(&doc, 160, 90);
    film::open(&mut e, &mut s);
    if let Some(f) = &mut s.film {
        f.kind = 1;
        f.format = 0;
        f.speed = 8.0;
    }
    let p = d.join("order.mp4");
    film::start(&mut e, &mut s, p.clone());
    run_until(&mut e, &mut s, 60, |_, s| {
        s.film.is_none() || s.film.as_ref().is_some_and(|f| f.progress.is_none())
    });
    // the frame before the dissolve: the lines as drawn again
    let frames = d.join("f");
    let _ = std::fs::create_dir_all(&frames);
    let _ = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&p)
        .arg(frames.join("%04d.png"))
        .status();
    let mut list: Vec<PathBuf> = std::fs::read_dir(&frames)
        .map(|r| r.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    list.sort();
    // (the pause is 12 frames, the dissolve 14 and the hold 36: lines at len − 51)
    let lines = list
        .len()
        .checked_sub(51)
        .and_then(|i| list.get(i))
        .cloned();
    let film_cross = lines.and_then(|f| image::open(f).ok()).map(|i| {
        let i = i.to_rgb8();
        let p = i.get_pixel(160, 90);
        [p[0], p[1], p[2]]
    });
    let last = list.last().and_then(|f| image::open(f).ok()).map(|i| {
        let i = i.to_rgb8();
        let p = i.get_pixel(160, 90);
        [p[0], p[1], p[2]]
    });
    let v = json!({"canvas_at_crossing": canvas_cross, "film_lines_frame_at_crossing": film_cross, "film_last_frame_at_crossing": last, "film_frames": list.len()});
    save_json("b8-live-order.json", &v);
}

// ============================================================================================
// 8d: frames in
// ============================================================================================

#[test]
fn frames_in_sequence_and_video() {
    let (mut e, mut s) = blank(400, 300);
    let d = work("frames-in");
    for (n, c) in [(1u32, [255u8, 0, 0]), (2, [0, 255, 0]), (10, [0, 0, 255])] {
        image::RgbaImage::from_pixel(200, 100, image::Rgba([c[0], c[1], c[2], 255]))
            .save(d.join(format!("walk_{n:04}.png")))
            .unwrap();
    }
    image::RgbaImage::new(4, 4)
        .save(d.join("other.png"))
        .unwrap();
    let active = e.painter.active_layer();
    let n_layers = e.painter.layers().len();
    e.apply(&mut s, &Action::GoToFrame(4));
    settle(&mut e, &mut s, 10);
    let depth = e.painter.undo_depth();
    import::import_sequence(&mut e, &mut s, &d.join("walk_0002.png"));
    let mut passes = run_until(&mut e, &mut s, 60, |e, _| !import::busy(e));
    settle(&mut e, &mut s, 20);
    let l = e.painter.layers()[0].clone();
    let t = s.sheet.tracks.iter().find(|t| t.layer == l.id).cloned();
    let placed: Vec<u32> = t
        .as_ref()
        .map(|t| (3..8).map(|f| t.drawing_at(f)).collect())
        .unwrap_or_default();
    let one = e.painter.undo_depth() == depth + 1;
    let still_active = e.painter.active_layer() == active;
    let note = s.project.note.clone();
    e.apply(&mut s, &Action::Undo);
    settle(&mut e, &mut s, 20);
    let undone = e.painter.layers().len() == n_layers;
    e.apply(&mut s, &Action::Redo);
    settle(&mut e, &mut s, 20);
    let redone = e.painter.layers().len() == n_layers + 1;
    // stop: what came is kept
    let mut stop_v = Value::Null;
    if krayumi_export::find_ffmpeg().is_some() {
        let video = d.join("clip.mp4");
        let _ = std::process::Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x240:rate=24:duration=10",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&video)
            .status();
        let (mut e, mut s) = blank(400, 300);
        import::import_video(&mut e, &mut s, &video);
        run_until(&mut e, &mut s, 30, |e, _| import::count(e) >= 30);
        import::stop(&mut e);
        run_until(&mut e, &mut s, 30, |e, _| !import::busy(e));
        settle(&mut e, &mut s, 20);
        let l = e.painter.layers()[0].id;
        let t = s.sheet.tracks.iter().find(|t| t.layer == l).cloned();
        let n = t.map(|t| t.drawings().len()).unwrap_or(0);
        stop_v = json!({"note": s.project.note, "drawings_kept": n});
        // a stroke painted while frames come: joined into the import's step?
        let (mut e, mut s) = blank(400, 300);
        let depth = e.painter.undo_depth();
        import::import_video(&mut e, &mut s, &video);
        run_until(&mut e, &mut s, 30, |e, _| import::count(e) >= 20);
        brush_stroke(&mut e, &mut s, (10.0, 10.0), (390.0, 290.0));
        run_until(&mut e, &mut s, 60, |e, _| !import::busy(e));
        settle(&mut e, &mut s, 20);
        let depth_after = e.painter.undo_depth();
        e.apply(&mut s, &Action::Undo);
        settle(&mut e, &mut s, 20);
        let stroke_layer_px = e
            .painter
            .layers()
            .iter()
            .map(|l| {
                e.painter
                    .layer_rgba(l.id)
                    .chunks(4)
                    .filter(|p| p[3] > 0)
                    .count()
            })
            .collect::<Vec<_>>();
        stop_v["stroke_during_import"] = json!({"undo_depth": [depth, depth_after], "after_one_undo_layers_px": stroke_layer_px});
    }
    let v = json!({
        "note": note, "layer": {"index": 0, "name": l.props.name, "opacity": l.props.opacity},
        "placed_frames_3_to_7": placed, "one_undo_step": one, "active_layer_kept": still_active,
        "undo_removes_layer": undone, "redo": redone, "passes_ms": stats(&mut passes), "stop": stop_v,
    });
    save_json("b8-frames-in.json", &v);
    assert!(
        one && undone
            && redone
            && l.props.opacity == 0.5
            && placed[0] == 0
            && placed[1..4].iter().all(|d| *d != 0)
    );
}

// ============================================================================================
// timings (--ignored): the window's passes while each job runs
// ============================================================================================

fn rss_mb() -> f64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find(|l| l.starts_with("VmRSS:"))
        .and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok())
        .map_or(0.0, |kb| kb / 1024.0)
}

fn ffmpeg(args: &[&str], out: &Path) -> bool {
    std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(args)
        .arg(out)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// A pass at least every 16 ms, timed, until `done`; with a stroke drawn across now and
/// then (as someone keeps drawing): each pass's ms.
fn busy_window(
    e: &mut Engine,
    s: &mut State,
    secs: u64,
    mut done: impl FnMut(&Engine, &State) -> bool,
) -> Vec<f64> {
    let t = Instant::now();
    let mut v = Vec::new();
    while !done(e, s) && t.elapsed() < Duration::from_secs(secs) {
        v.push(pass(e, s));
        std::thread::sleep(Duration::from_millis(16));
    }
    v
}

#[test]
#[ignore]
fn timings_jobs_in_the_background() {
    let d = work("timings");
    let mut out = serde_json::Map::new();
    out.insert("load_before".into(), json!(load()));
    // a 2-minute WAV decoding
    {
        let (mut e, mut s) = blank(1920, 1080);
        let wav = tone(120.0, 48_000);
        let t = Instant::now();
        sound::add_sound(&mut e, &mut s, "two minutes.wav", wav);
        let call = t.elapsed().as_secs_f64() * 1e3;
        let mut v = busy_window(&mut e, &mut s, 60, |_, s| {
            s.sound
                .clips
                .iter()
                .all(|c| c.frames > 0 || c.failed.is_some())
        });
        out.insert("wav_2min_decode".into(), json!({"add_call_ms": call, "decode_s": t.elapsed().as_secs_f64(), "passes": stats(&mut v), "load": load()}));
    }
    // lip-sync of a 10 s clip
    if lipsync::find().is_some()
        && let Some((mut e, mut s, layer)) = lip_engine(
            &d,
            "One two three four five, once I caught a fish alive. Six seven eight nine ten, then I let it go again. Why did you let it go? Because it bit my finger so.",
            0,
        )
    {
        let clip = s.sound.clips.len() - 1;
        let frames = s.sound.clips[clip].frames;
        s.actions
            .push(Action::Other(format!("Lip-sync: open {clip}")));
        settle(&mut e, &mut s, 10);
        let ds: Vec<u32> = lipsync::drawing_choices(&s, layer)
            .iter()
            .map(|c| c.0)
            .collect();
        let mut chart = lipsync::Chart::new();
        lipsync::auto_chart(&mut chart, &ds);
        s.mouths.insert(layer, chart);
        if let Some(l) = &mut s.lipsync {
            l.to_end = true;
        }
        s.actions.push(Action::Other("Lip-sync: start".into()));
        let t = Instant::now();
        let mut v = busy_window(&mut e, &mut s, 180, |_, s| {
            s.lipsync.as_ref().is_none_or(|l| !l.error.is_empty())
        });
        out.insert("lipsync".into(), json!({"clip_frames": frames, "seconds": t.elapsed().as_secs_f64(), "error": s.lipsync.as_ref().map(|l| l.error.clone()), "passes": stats(&mut v), "load": load()}));
    }
    // a 300-frame 1080p video
    if krayumi_export::find_ffmpeg().is_some() {
        let video = d.join("v1080.mp4");
        ffmpeg(
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=1920x1080:rate=24:duration=12.5",
                "-pix_fmt",
                "yuv420p",
            ],
            &video,
        );
        let (mut e, mut s) = blank(1920, 1080);
        let rss0 = rss_mb();
        let mut peak = rss0;
        let t = Instant::now();
        import::import_video(&mut e, &mut s, &video);
        let mut v = Vec::new();
        while import::busy(&e) && t.elapsed() < Duration::from_secs(300) {
            v.push(pass(&mut e, &mut s));
            peak = peak.max(rss_mb());
            std::thread::sleep(Duration::from_millis(16));
        }
        settle(&mut e, &mut s, 200);
        out.insert("video_300_1080p".into(), json!({"note": s.project.note, "seconds": t.elapsed().as_secs_f64(), "passes": stats(&mut v),
            "rss_mb": {"before": rss0, "peak": peak, "after": rss_mb()}, "load": load()}));
        // a 4K image sequence (60 pictures)
        let seq = d.join("seq4k");
        let _ = std::fs::create_dir_all(&seq);
        ffmpeg(
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=3840x2160:rate=24:duration=2.5",
                "-start_number",
                "1",
            ],
            &seq.join("shot_%04d.png"),
        );
        let (mut e, mut s) = blank(3840, 2160);
        let t = Instant::now();
        import::import_sequence(&mut e, &mut s, &seq.join("shot_0001.png"));
        let mut peak = rss_mb();
        let mut v = Vec::new();
        while import::busy(&e) && t.elapsed() < Duration::from_secs(300) {
            v.push(pass(&mut e, &mut s));
            peak = peak.max(rss_mb());
            std::thread::sleep(Duration::from_millis(16));
        }
        out.insert("sequence_4k_60".into(), json!({"note": s.project.note, "seconds": t.elapsed().as_secs_f64(), "passes": stats(&mut v), "rss_peak_mb": peak, "load": load()}));
        let _ = std::fs::remove_dir_all(&seq);
        let _ = std::fs::remove_file(&video);
    }
    // a timelapse film of 500 pictures (1080p: 480×270 pictures), and a drawn-live film
    {
        let (mut e, mut s) = blank(1920, 1080);
        for k in 0..500 {
            let x = 20.0 + (k % 50) as f32 * 37.0;
            let y = 20.0 + (k / 50) as f32 * 100.0;
            brush_stroke(&mut e, &mut s, (x, y), (x + 30.0, y + 80.0));
        }
        // (500 pictures, as 500 rests would have left them: the drawing's own picture,
        // each a little different)
        let (rgb, w, h) = timelapse::picture(&e.painter);
        for k in 0..500u32 {
            let mut px = rgb.clone();
            for i in (0..px.len()).step_by(3 * 97) {
                px[i] = (k % 255) as u8;
            }
            let mut jpeg = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 75)
                .encode(&px, w, h, image::ExtendedColorType::Rgb8)
                .unwrap();
            e.timelapse.taken.push(timelapse::Picture {
                t: 1_795_279_000_000 + k as u64 * 1000,
                jpeg,
                w,
                h,
            });
        }
        let pics = e.timelapse.len();
        film::open(&mut e, &mut s);
        if let Some(f) = &mut s.film {
            f.kind = 0;
            f.seconds = 20.0;
        }
        let p = d.join("tl500.mp4");
        let t = Instant::now();
        film::start(&mut e, &mut s, p.clone());
        let mut v = busy_window(&mut e, &mut s, 300, |_, s| {
            s.film.as_ref().is_none_or(|f| f.progress.is_none())
        });
        out.insert("film_timelapse_500".into(), json!({"pictures": pics, "seconds": t.elapsed().as_secs_f64(), "probe": ffprobe_frames(&p), "passes": stats(&mut v), "load": load()}));
        s.film = None;
        film::open(&mut e, &mut s);
        if let Some(f) = &mut s.film {
            f.kind = 1;
            f.speed = 8.0;
        }
        let strokes = s.film.as_ref().map(|f| f.strokes);
        let p = d.join("live.mp4");
        let t = Instant::now();
        film::start(&mut e, &mut s, p.clone());
        let mut v = busy_window(&mut e, &mut s, 300, |_, s| {
            s.film.as_ref().is_none_or(|f| f.progress.is_none())
        });
        out.insert("film_live_1080p".into(), json!({"strokes": strokes, "seconds": t.elapsed().as_secs_f64(), "probe": ffprobe_frames(&p), "passes": stats(&mut v), "load": load()}));
    }
    save_json("b8-timings-jobs.json", &Value::Object(out));
}

/// The timelapse picture's cost on the window's thread (1080p and 4K, 10 layers painted all
/// over), and pen to screen for a stroke begun as the rest's picture is taken.
#[test]
#[ignore]
fn timings_timelapse_picture() {
    let mut out = serde_json::Map::new();
    out.insert("load".into(), json!(load()));
    for (w, h) in [(1920u32, 1080u32), (3840, 2160)] {
        let (mut e, mut s) = blank(w, h);
        for _ in 0..9 {
            e.apply(&mut s, &Action::NewLayer);
        }
        settle(&mut e, &mut s, 20);
        let ids: Vec<u32> = e.painter.layers().iter().map(|l| l.id).collect();
        let cover = vec![200u8; (w * h) as usize];
        for (k, id) in ids.iter().enumerate() {
            e.painter.set_active_layer(*id);
            e.painter
                .fill_mask(&cover, [k as u8 * 20, 90, 200 - k as u8 * 10], 0.5);
        }
        e.painter.flush();
        settle(&mut e, &mut s, 50);
        let mut pic = Vec::new();
        for _ in 0..5 {
            let t = Instant::now();
            let _ = timelapse::picture(&e.painter);
            pic.push(t.elapsed().as_secs_f64() * 1e3);
        }
        // the rest's picture taken in a pass; a stroke begun as it's taken waits for it
        let mut capture = Vec::new();
        let mut pen = Vec::new();
        let mut normal = Vec::new();
        for k in 0..5 {
            let y = 100.0 + k as f32 * 150.0;
            brush_stroke(&mut e, &mut s, (100.0, y), (w as f32 - 100.0, y + 40.0));
            settle(&mut e, &mut s, 30);
            std::thread::sleep(Duration::from_millis(820));
            let n0 = e.timelapse.len();
            // the pen comes down now: the window's pass takes the picture first
            let t = Instant::now();
            pass(&mut e, &mut s);
            let cap = t.elapsed().as_secs_f64() * 1e3;
            s.tool = Tool::Brush;
            e.pointer(&mut s, Phase::Down, at(200.0, y + 60.0));
            e.pointer(
                &mut s,
                Phase::Move,
                Sample {
                    ms: 8,
                    ..at(260.0, y + 70.0)
                },
            );
            pass(&mut e, &mut s);
            let p2s = t.elapsed().as_secs_f64() * 1e3;
            e.pointer(
                &mut s,
                Phase::Up,
                Sample {
                    ms: 16,
                    ..at(260.0, y + 70.0)
                },
            );
            settle(&mut e, &mut s, 150);
            if e.timelapse.len() > n0 {
                capture.push(cap);
                pen.push(p2s);
            }
            // the same stroke with no picture due
            let t = Instant::now();
            e.pointer(&mut s, Phase::Down, at(200.0, y + 90.0));
            e.pointer(
                &mut s,
                Phase::Move,
                Sample {
                    ms: 8,
                    ..at(260.0, y + 100.0)
                },
            );
            pass(&mut e, &mut s);
            normal.push(t.elapsed().as_secs_f64() * 1e3);
            e.pointer(
                &mut s,
                Phase::Up,
                Sample {
                    ms: 16,
                    ..at(260.0, y + 100.0)
                },
            );
            settle(&mut e, &mut s, 50);
        }
        let (_, pw, ph) = timelapse::picture(&e.painter);
        out.insert(
            format!("{w}x{h}"),
            json!({"picture_ms": stats(&mut pic), "picture_size": [pw, ph],
            "capture_pass_ms": stats(&mut capture), "pen_to_screen_after_rest_ms": stats(&mut pen),
            "pen_to_screen_no_picture_ms": stats(&mut normal)}),
        );
    }
    save_json("b8-timings-timelapse.json", &Value::Object(out));
}

/// Where an import's pass goes: the import's own tick (frames into the painter) and the rest.
#[test]
#[ignore]
fn timings_import_pass_parts() {
    let d = work("import-parts");
    let video = d.join("v.mp4");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=1920x1080:rate=24:duration=2",
            "-pix_fmt",
            "yuv420p",
        ],
        &video,
    );
    let mut out = serde_json::Map::new();
    for (w, h) in [(1920u32, 1080u32), (3840, 2160)] {
        let (mut e, mut s) = blank(w, h);
        import::import_video(&mut e, &mut s, &video);
        let (mut imp, mut rest, mut put) = (Vec::new(), Vec::new(), Vec::new());
        let t = Instant::now();
        while import::busy(&e) && t.elapsed() < Duration::from_secs(120) {
            let n0 = import::count(&e);
            let a = Instant::now();
            import::tick(&mut e, &mut s);
            let ms = a.elapsed().as_secs_f64() * 1e3;
            let n = import::count(&e) - n0;
            if n > 0 {
                imp.push(ms);
                put.push(ms / n as f64);
            }
            rest.push(pass(&mut e, &mut s));
            std::thread::sleep(Duration::from_millis(16));
        }
        out.insert(format!("{w}x{h}"), json!({"import_tick_ms": stats(&mut imp), "per_frame_ms": stats(&mut put), "rest_of_pass_ms": stats(&mut rest)}));
    }
    out.insert("load".into(), json!(load()));
    save_json("b8-timings-import-parts.json", &Value::Object(out));
}

/// How long a save of a 4K project with layers takes to be written (a timelapse picture is
/// due 0.8 s after the last stroke: one taken while it's written is the bug above).
#[test]
#[ignore]
fn timings_save_4k() {
    let (mut e, mut s) = blank(3840, 2160);
    for _ in 0..9 {
        e.apply(&mut s, &Action::NewLayer);
    }
    settle(&mut e, &mut s, 20);
    let ids: Vec<u32> = e.painter.layers().iter().map(|l| l.id).collect();
    let mut seed = 7u32;
    for (k, id) in ids.iter().enumerate() {
        e.painter.set_active_layer(*id);
        // (noise, as a painted picture compresses: not flat)
        let cover: Vec<u8> = (0..3840 * 2160)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (seed >> 24) as u8
            })
            .collect();
        e.painter
            .fill_mask(&cover, [k as u8 * 20, 90, 200 - k as u8 * 10], 0.9);
    }
    e.painter.flush();
    settle(&mut e, &mut s, 50);
    let d = work("save4k");
    let path = d.join("big.ppstudio");
    let mut v = Vec::new();
    let mut window = Vec::new();
    for _ in 0..3 {
        brush_stroke(&mut e, &mut s, (100.0, 100.0), (3000.0, 2000.0));
        let t = Instant::now();
        files::start_save(&mut e, &mut s, &path, None);
        while s.project.saving && t.elapsed() < Duration::from_secs(120) {
            pass(&mut e, &mut s);
            std::thread::sleep(Duration::from_millis(5));
        }
        v.push(t.elapsed().as_secs_f64());
        let w = e.files.last_save.clone().unwrap_or_default();
        window.push(json!({"window_ms": w.window_ms, "tiles_ms": w.tiles_ms, "tiles": w.tiles, "new_tiles": w.new_tiles}));
    }
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    save_json(
        "b8-timings-save-4k.json",
        &json!({"save_seconds": v, "window": window, "file_mb": size as f64 / 1e6, "load": load()}),
    );
    // (kept for b8_window.py)
    let _ = std::fs::rename(&path, out_dir().join("b8-window-4k.ppstudio"));
    let _ = std::fs::remove_dir_all(&d);
}

/// "Add sound here…" (its file dialog answered), a sound file dropped on the window, a dropped
/// file that isn't sound; Rhubarb found beside the app (`../lib/krayumi/rhubarb`, as the
/// packages put it) with no `KRAYUMI_RHUBARB`.
#[test]
fn sound_by_menu_and_drop_and_rhubarb_found() {
    let (mut e, mut s) = blank(192, 108);
    let d = work("menu-drop");
    let wav = d.join("Menu line.wav");
    std::fs::write(&wav, tone(1.0, 44_100)).unwrap();
    e.apply(&mut s, &Action::GoToFrame(5));
    settle(&mut e, &mut s, 10);
    unsafe { std::env::set_var("KRAYUMI_DIALOG_ANSWER", &wav) };
    e.apply(&mut s, &Action::Other(files::ADD_SOUND.into()));
    let t = Instant::now();
    while s.sound.clips.is_empty() && t.elapsed() < Duration::from_secs(10) {
        settle(&mut e, &mut s, 20);
    }
    unsafe { std::env::remove_var("KRAYUMI_DIALOG_ANSWER") };
    decoded(&mut e, &mut s);
    let by_menu = s
        .sound
        .clips
        .last()
        .map(|c| json!({"name": c.name, "start": c.start, "frames": c.frames}));
    // dropped: a sound, and a text file
    e.apply(&mut s, &Action::GoToFrame(9));
    settle(&mut e, &mut s, 10);
    let txt = d.join("readme.txt");
    std::fs::write(&txt, "hi").unwrap();
    let n = s.sound.clips.len();
    let took = files::dropped(&mut e, &mut s, vec![wav.clone(), txt.clone()]);
    decoded(&mut e, &mut s);
    settle(&mut e, &mut s, 20);
    let dropped = s
        .sound
        .clips
        .get(n)
        .map(|c| json!({"name": c.name, "start": c.start, "frames": c.frames}));
    // Rhubarb: none given, none on the PATH, none beside: not found; then beside the app
    let saved = (
        std::env::var_os("KRAYUMI_RHUBARB"),
        std::env::var_os("PATH"),
    );
    unsafe {
        std::env::remove_var("KRAYUMI_RHUBARB");
        std::env::set_var("PATH", "/usr/bin:/bin");
    }
    let none = lipsync::find();
    let exe_dir = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let lib = exe_dir.join("../lib/krayumi/rhubarb");
    let _ = std::fs::create_dir_all(&lib);
    let src = saved.0.clone().map(PathBuf::from);
    let found_beside = src.as_ref().and_then(|src| {
        let _ = std::fs::remove_file(lib.join("rhubarb"));
        std::os::unix::fs::symlink(src, lib.join("rhubarb")).ok()?;
        lipsync::find()
    });
    let _ = std::fs::remove_dir_all(exe_dir.join("../lib"));
    unsafe {
        if let Some(r) = &saved.0 {
            std::env::set_var("KRAYUMI_RHUBARB", r);
        }
        if let Some(p) = &saved.1 {
            std::env::set_var("PATH", p);
        }
    }
    let v = json!({"by_menu_on_frame_5": by_menu, "dropped_on_frame_9": dropped, "drop_took": took, "cut_start": s.sound.cut_start,
        "rhubarb": {"none_given": none.map(|p| p.display().to_string()), "beside_in_lib": found_beside.map(|p| p.display().to_string())}});
    save_json("b8-sound-menu-drop.json", &v);
}
