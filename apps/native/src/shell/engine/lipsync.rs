//! Lip-sync, as the current app's (`lipsync.ts`, `src-tauri/src/lipsync.rs`): Rhubarb Lip
//! Sync (MIT, an external program that comes with the installed app) listens to a sound
//! clip and says which mouth shape shows when; that becomes exposures on the mouth layer,
//! from the drawings of its mouth chart. Timing on twos by default, a closed mouth (M B P)
//! never lost to it. The sound is mixed to 16 kHz and Rhubarb run off the window's thread,
//! with its progress; Cancel stops it. One undo step (the timeline's).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use super::Engine;
use super::frames::sheet::{Mark, Track};
use crate::state::State;

/// The mouth shapes (Rhubarb's chart): A–F, and the extended G, H, X.
pub const SHAPES: [&str; 9] = ["A", "B", "C", "D", "E", "F", "G", "H", "X"];

/// What each shape is for.
pub const SHAPE_INFO: [(&str, &str); 9] = [
    ("M B P", "Closed, lips pressed"),
    ("K S T, ee", "Slightly open, teeth together"),
    ("eh, a", "Open"),
    ("aa", "Wide open"),
    ("o, er", "Slightly rounded"),
    ("oo, w", "Puckered"),
    ("F V", "Top teeth on the lower lip"),
    ("L", "Tongue up behind the teeth"),
    ("rest", "Closed and relaxed (pauses)"),
];

/// A layer's mouth chart: shape → drawing (painter ids).
pub type Chart = BTreeMap<String, u32>;

/// A shape from `start` to `end` seconds (Rhubarb's answer).
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub value: String,
}

fn stand_ins(shape: &str) -> &'static [&'static str] {
    match shape {
        "A" => &["X", "B"],
        "B" => &["C", "A"],
        "C" => &["B", "D", "E"],
        "D" => &["C", "H", "E"],
        "E" => &["C", "F", "D"],
        "F" => &["E", "A"],
        "G" => &["B", "A"],
        "H" => &["C", "D"],
        _ => &["A", "B"],
    }
}

/// The drawing for a shape: its own, a near one, or any the chart has (0: none).
pub fn drawing_for(chart: &Chart, shape: &str) -> u32 {
    let get = |k: &str| chart.get(k).copied().filter(|d| *d != 0);
    std::iter::once(shape)
        .chain(stand_ins(shape).iter().copied())
        .find_map(get)
        .or_else(|| SHAPES.iter().find_map(|k| get(k)))
        .unwrap_or(0)
}

/// The extended shapes the chart has drawings for (Rhubarb uses only those).
pub fn extended_of(chart: &Chart) -> String {
    ["G", "H", "X"]
        .iter()
        .filter(|k| chart.get(**k).is_some_and(|d| *d != 0))
        .copied()
        .collect()
}

/// Fill a chart's empty shapes from a layer's drawings, in the order A–F, then G, H, X.
pub fn auto_chart(chart: &mut Chart, drawings: &[u32]) {
    let used: std::collections::HashSet<u32> = chart.values().copied().collect();
    let mut free = drawings
        .iter()
        .copied()
        .filter(|d| *d != 0 && !used.contains(d));
    for k in SHAPES {
        if chart.get(k).is_none_or(|d| *d == 0) {
            match free.next() {
                Some(d) => {
                    chart.insert(k.into(), d);
                }
                None => break,
            }
        }
    }
}

/// The shape on each of `frames` frames, from cues timed from frame 0: frames in blocks of
/// `step`; each block the shape covering most of it, or the closed mouth (A) if it's there
/// for at least a quarter of a frame.
pub fn shape_frames(cues: &[Cue], fps: u32, frames: u32, step: u32, lead: u32) -> Vec<String> {
    let fps = fps.max(1) as f64;
    let shift = lead as f64 / fps;
    let rest = if cues.iter().any(|c| c.value == "X") {
        "X"
    } else {
        "A"
    };
    let n = step.max(1);
    let mut out = Vec::new();
    let mut b = 0;
    while b < frames {
        let t0 = b as f64 / fps;
        let t1 = (b + n).min(frames) as f64 / fps;
        // (in the order first seen, as a JS Map keeps them)
        let mut cover: Vec<(&str, f64)> = Vec::new();
        for c in cues.iter().filter(|c| SHAPES.contains(&c.value.as_str())) {
            let o = t1.min(c.end - shift) - t0.max(c.start - shift);
            if o > 0.0 {
                match cover.iter_mut().find(|x| x.0 == c.value) {
                    Some(x) => x.1 += o,
                    None => cover.push((&c.value, o)),
                }
            }
        }
        let a = cover.iter().find(|x| x.0 == "A").map_or(0.0, |x| x.1);
        let mut pick = rest;
        if a >= 0.25 / fps {
            pick = "A";
        } else {
            let mut best = 0.0;
            for (k, v) in &cover {
                if *v > best + 1e-9 {
                    best = *v;
                    pick = k;
                }
            }
        }
        for _ in b..(b + n).min(frames) {
            out.push(pick.to_string());
        }
        b += n;
    }
    out
}

/// Mouth shapes written onto a track from frame `from` (what was on those frames goes;
/// frames before and after stay).
pub fn write_mouths(t: &mut Track, from: u32, shapes: &[String], chart: &Chart) {
    let mut f = t.spell(from + shapes.len() as u32);
    for (i, s) in shapes.iter().enumerate() {
        f[from as usize + i] = (drawing_for(chart, s), Mark::None);
    }
    t.unspell(&f);
}

// ---- Rhubarb ----

const EXE: &str = if cfg!(windows) {
    "rhubarb.exe"
} else {
    "rhubarb"
};

/// Where Rhubarb is: given by `KRAYUMI_RHUBARB`, beside the app (`rhubarb/rhubarb`, as the
/// installed app has it), fetched into the source tree, or on the PATH.
pub fn find() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("KRAYUMI_RHUBARB").map(PathBuf::from)
        && p.is_file()
    {
        return Some(p);
    }
    let mut places: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        places.push(dir.join("rhubarb").join(EXE));
        // (an AppImage or a .deb: in the app's lib folder)
        places.push(dir.join("../lib/krayumi/rhubarb").join(EXE));
    }
    if cfg!(debug_assertions) {
        places.push(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../studio/src-tauri/rhubarb")
                .join(EXE),
        );
    }
    if let Some(path) = std::env::var_os("PATH") {
        places.extend(std::env::split_paths(&path).map(|d| d.join(EXE)));
    }
    places.into_iter().find(|p| p.is_file())
}

/// Rhubarb's command line: JSON out, words (English) or sounds, the extended shapes the
/// chart has, what's said (a file), the sound.
pub fn args(english: bool, extended: &str, wav: &Path, dialog: Option<&Path>) -> Vec<String> {
    let ext: String = extended.chars().filter(|c| "GHX".contains(*c)).collect();
    let mut a: Vec<String> = vec![
        "--machineReadable".into(),
        "-f".into(),
        "json".into(),
        "-r".into(),
        if english { "pocketSphinx" } else { "phonetic" }.into(),
        "--extendedShapes".into(),
        ext,
    ];
    if let Some(d) = dialog {
        a.push("-d".into());
        a.push(d.to_string_lossy().into_owned());
    }
    a.push(wav.to_string_lossy().into_owned());
    a
}

/// Rhubarb's answer: its mouth cues.
pub fn parse(json: &str) -> Result<Vec<Cue>, String> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Out {
        mouth_cues: Vec<Cue>,
    }
    serde_json::from_str::<Out>(json)
        .map(|o| o.mouth_cues)
        .map_err(|e| format!("Rhubarb's answer: {e}"))
}

/// What Rhubarb is doing, from a line it writes as it works.
enum Status {
    Progress(f64),
    Failure(String),
    Other,
}

fn status(line: &str) -> Status {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
        return Status::Other;
    };
    match v["type"].as_str() {
        Some("progress") => Status::Progress(v["value"].as_f64().unwrap_or(0.0)),
        Some("failure") => Status::Failure(v["reason"].as_str().unwrap_or("").to_string()),
        _ => Status::Other,
    }
}

/// Rhubarb run on `wav`: its cues (or why not). `running` holds it, to be stopped.
fn run(
    exe: &Path,
    wav: &Path,
    english: bool,
    dialog: &str,
    extended: &str,
    running: &Mutex<Option<Child>>,
    mut progress: impl FnMut(f64),
) -> Result<Vec<Cue>, String> {
    let said = if dialog.trim().is_empty() || !english {
        None
    } else {
        let p = wav.with_extension("txt");
        std::fs::write(&p, dialog.trim()).map_err(|e| e.to_string())?;
        Some(p)
    };
    let mut child = Command::new(exe)
        .args(args(english, extended, wav, said.as_deref()))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Couldn’t start Rhubarb: {e}"))?;
    let mut stdout = child.stdout.take().ok_or("no output")?;
    let stderr = child.stderr.take().ok_or("no output")?;
    *running.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s);
        s
    });
    let mut failure = None;
    for line in BufReader::new(stderr).lines().map_while(Result::ok) {
        match status(&line) {
            Status::Progress(v) => progress(v),
            Status::Failure(r) => failure = Some(r),
            Status::Other => {}
        }
    }
    let out = reader.join().unwrap_or_default();
    let child = running.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(d) = said {
        let _ = std::fs::remove_file(d);
    }
    let Some(mut child) = child else {
        return Err("cancelled".into());
    };
    let ok = child.wait().map(|s| s.success()).unwrap_or(false);
    if !ok {
        return Err(failure.unwrap_or_else(|| "Rhubarb stopped".into()));
    }
    parse(&out)
}

// ---- the dialog and the job ----

/// The Lip-sync dialog's settings (in [`State::lipsync`]).
#[derive(Debug, Clone, PartialEq)]
pub struct LipSyncUi {
    /// the clip (index in the open scene's clips) and the mouth layer (painter id)
    pub clip: usize,
    pub layer: u32,
    /// what's said (helps English recognition)
    pub dialog: String,
    pub english: bool,
    /// frames each mouth holds at least (2: on twos); frames the mouth leads the sound
    pub step: u32,
    pub lead: u32,
    /// make the cut long enough for the whole line
    pub to_end: bool,
    /// working: how far (0–1); what went wrong
    pub progress: Option<f32>,
    pub error: String,
    /// Rhubarb was found
    pub rhubarb: bool,
}

/// A lip-sync being worked out.
#[derive(Default)]
pub struct LipSyncJob {
    rx: Option<mpsc::Receiver<Msg>>,
    running: Arc<Mutex<Option<Child>>>,
    /// where the mouths go: the layer, from which cut frame, how many frames
    at: Option<(u32, u32, u32)>,
}

enum Msg {
    Progress(f64),
    Done(Result<Vec<Cue>, String>),
}

/// The clip's frames in this cut: from which cut frame, how many (all of it with `to_end`),
/// and whether it runs past the cut's end.
pub fn range(s: &State, clip: usize, to_end: bool) -> Option<(u32, u32, bool)> {
    let c = s.sound.clips.get(clip)?;
    let cs = s.sound.cut_start;
    let from = (c.start - cs).max(0);
    let end = c.start + c.frames as i64 - cs;
    let cut_len = s
        .sheet
        .tracks
        .iter()
        .filter(|t| t.kind == 'C')
        .map(|t| t.end())
        .max()
        .unwrap_or(0) as i64;
    let to = if to_end { end } else { end.min(cut_len) };
    Some((from as u32, (to - from).max(0) as u32, end > cut_len))
}

/// The dialogue notes on frames `from..to` as one line (the current app's `dialogueText`:
/// in frame order, a word split with a hyphen joined again).
pub fn dialogue_text(
    notes: &std::collections::BTreeMap<u32, String>,
    from: u32,
    to: u32,
) -> String {
    let joined = notes
        .range(from..to)
        .map(|(_, t)| t.trim())
        .collect::<Vec<_>>()
        .join(" ");
    // (`/-\s+/g` → "")
    let mut out = String::new();
    let mut it = joined.chars().peekable();
    while let Some(c) = it.next() {
        if c == '-' && it.peek().is_some_and(|n| n.is_whitespace()) {
            while it.peek().is_some_and(|n| n.is_whitespace()) {
                it.next();
            }
            continue;
        }
        out.push(c);
    }
    out.trim().to_string()
}

/// The layers mouths can go on: cel layers (not static, not adjustment layers).
pub fn mouth_layers(s: &State) -> Vec<(u32, String)> {
    s.layers
        .iter()
        .zip(&s.sheet.tracks)
        .filter(|(l, t)| t.kind == 'C' && !l.adjust && !l.text)
        .map(|(l, t)| (t.layer, l.name.clone()))
        .collect()
}

/// A layer's drawings to choose mouths from, in this cut's order (their numbers).
pub fn drawing_choices(s: &State, layer: u32) -> Vec<(u32, usize)> {
    let Some(t) = s.sheet.tracks.iter().find(|t| t.layer == layer) else {
        return Vec::new();
    };
    let mut v: Vec<(u32, usize)> = t.drawing_numbers().into_iter().collect();
    v.sort_by_key(|x| x.1);
    v
}

/// The chart of a layer (made empty if it has none).
pub fn chart_of(s: &mut State, layer: u32) -> &mut Chart {
    s.mouths.entry(layer).or_default()
}

/// The Lip-sync dialog for sound clip `clip` (the mouth layer: the one with a chart, the
/// active one, or the first).
pub fn open(e: &mut Engine, s: &mut State, clip: usize) {
    if s.playing {
        s.playing = false;
    }
    let layers = mouth_layers(s);
    let active = s.sheet.tracks.get(s.active_layer).map(|t| t.layer);
    let layer = layers
        .iter()
        .find(|(id, _)| s.mouths.get(id).is_some_and(|c| !c.is_empty()))
        .or_else(|| layers.iter().find(|(id, _)| Some(*id) == active))
        .or(layers.first())
        .map(|(id, _)| *id);
    let Some(layer) = layer else {
        s.project.note = "Lip-sync needs a cel layer to put the mouths on.".into();
        return;
    };
    let _ = e;
    // (as the current app opens it: what's said from the cut's dialogue notes over the
    // clip; an empty cut made long enough)
    let cut_len = s
        .sheet
        .tracks
        .iter()
        .filter(|t| t.kind == 'C')
        .map(|t| t.end())
        .max()
        .unwrap_or(0);
    let to_end = cut_len <= 1;
    let dialog = range(s, clip, to_end)
        .map(|(from, n, _)| dialogue_text(&s.cuts.open_cut().dialogue, from, from + n))
        .unwrap_or_default();
    s.lipsync = Some(LipSyncUi {
        clip,
        layer,
        dialog,
        english: true,
        step: 2,
        lead: 0,
        to_end,
        progress: None,
        error: String::new(),
        rhubarb: find().is_some(),
    });
}

/// Start: the clip's sound mixed to 16 kHz, Rhubarb run on it (off the window's thread).
pub fn start(e: &mut Engine, s: &mut State) {
    let Some(ls) = s.lipsync.clone() else { return };
    if ls.progress.is_some() {
        return;
    }
    let Some((from, frames, _)) = range(s, ls.clip, ls.to_end) else {
        return;
    };
    let set_error = |s: &mut State, m: &str| {
        if let Some(l) = &mut s.lipsync {
            l.error = m.to_string();
        }
    };
    if frames == 0 {
        set_error(s, "This sound isn’t heard in this cut.");
        return;
    }
    let Some(exe) = find() else {
        set_error(
            s,
            "Lip-sync needs Rhubarb Lip Sync, which comes with the installed app.",
        );
        return;
    };
    let c = &s.sound.clips[ls.clip];
    let Some(pcm) = e
        .sound
        .slot(&c.file)
        .and_then(|sl| sl.try_get())
        .and_then(Result::ok)
    else {
        set_error(s, "Couldn’t lip-sync: the sound couldn’t be read.");
        return;
    };
    let chart = s.mouths.get(&ls.layer).cloned().unwrap_or_default();
    let extended = extended_of(&chart);
    let fps = s.fps.max(1);
    // the part of the clip heard on these frames (scene frames: the cut's start on)
    let skip = (s.sound.cut_start + from as i64 - c.start).max(0) as u32;
    let gain = 1.0;
    let running = Arc::new(Mutex::new(None));
    let (tx, rx) = mpsc::channel();
    let (english, dialog) = (ls.english, ls.dialog.clone());
    let r2 = running.clone();
    let spawned = std::thread::Builder::new()
        .name("lipsync".into())
        .spawn(move || {
            let rate = krayumi_sound::RATE as usize;
            let a = skip as usize * rate / fps as usize;
            let b = ((skip + frames) as usize * rate / fps as usize).min(pcm.len());
            let left = pcm.left.get(a..b.max(a)).unwrap_or(&[]);
            let right = pcm.right().get(a..b.max(a)).unwrap_or(&[]);
            let mono: Vec<f32> = left
                .iter()
                .zip(right)
                .map(|(l, r)| (l + r) * 0.5 * gain)
                .collect();
            let low = krayumi_sound::decode::resample(&mono, rate as u32, 16_000);
            let samples: Vec<i16> = low.iter().map(|v| krayumi_sound::mix::to_i16(*v)).collect();
            let wav = krayumi_sound::decode::wav_i16(&samples, 1, 16_000);
            let path =
                std::env::temp_dir().join(format!("krayumi-lipsync-{}.wav", std::process::id()));
            let r = std::fs::write(&path, wav)
                .map_err(|e| e.to_string())
                .and_then(|_| {
                    run(&exe, &path, english, &dialog, &extended, &r2, |p| {
                        let _ = tx.send(Msg::Progress(p));
                    })
                });
            let _ = std::fs::remove_file(&path);
            let _ = tx.send(Msg::Done(r));
        });
    if spawned.is_err() {
        set_error(s, "Couldn’t start lip-sync.");
        return;
    }
    e.lipsync = LipSyncJob {
        rx: Some(rx),
        running,
        at: Some((ls.layer, from, frames)),
    };
    if let Some(l) = &mut s.lipsync {
        l.progress = Some(0.0);
        l.error.clear();
    }
}

/// Cancel: Rhubarb stopped (the dialog stays).
pub fn cancel(e: &mut Engine, s: &mut State) {
    if let Some(mut c) = e
        .lipsync
        .running
        .lock()
        .unwrap_or_else(|x| x.into_inner())
        .take()
    {
        let _ = c.kill();
        let _ = c.wait();
    }
    if let Some(l) = &mut s.lipsync {
        l.progress = None;
    }
}

/// Each frame: Rhubarb's progress; once it's done, the mouths written into the cut (one
/// undo step) and the dialog closed. Whether anything changed.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(rx) = &e.lipsync.rx else {
        return false;
    };
    let mut changed = false;
    let mut done = None;
    while let Ok(m) = rx.try_recv() {
        match m {
            Msg::Progress(p) => {
                if let Some(l) = &mut s.lipsync
                    && l.progress.is_some()
                {
                    l.progress = Some(p as f32);
                    changed = true;
                }
            }
            Msg::Done(r) => done = Some(r),
        }
    }
    let Some(r) = done else {
        return changed;
    };
    e.lipsync.rx = None;
    let at = e.lipsync.at.take();
    match (r, at, s.lipsync.clone()) {
        (Ok(cues), Some((layer, from, frames)), Some(ls)) => {
            let shapes = shape_frames(&cues, s.fps, frames, ls.step, ls.lead);
            let chart = s.mouths.get(&layer).cloned().unwrap_or_default();
            if let Some(t) = s.sheet.tracks.iter_mut().find(|t| t.layer == layer) {
                write_mouths(t, from, &shapes, &chart);
            }
            let name = s
                .sound
                .clips
                .get(ls.clip)
                .map_or(String::new(), |c| c.name.clone());
            s.lipsync = None;
            s.project.note = format!("Lip-synced {frames} frames of “{name}”.");
            super::frames::sync(e, s);
        }
        (Err(m), _, _) => {
            if let Some(l) = &mut s.lipsync {
                l.progress = None;
                l.error = if m.contains("cancelled") {
                    String::new()
                } else {
                    format!("Couldn’t lip-sync: {m}")
                };
            }
        }
        _ => {}
    }
    true
}

/// When [`tick`] next has something to do: soon while Rhubarb works.
pub fn next_tick_at(e: &Engine) -> Option<std::time::Instant> {
    e.lipsync
        .rx
        .is_some()
        .then(|| std::time::Instant::now() + std::time::Duration::from_millis(50))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_dialogue_notes_as_one_line() {
        // (the current app's own case)
        let notes: std::collections::BTreeMap<u32, String> =
            [(8, "world"), (2, "hel-"), (4, "lo"), (30, "later")]
                .into_iter()
                .map(|(f, t)| (f, t.to_string()))
                .collect();
        assert_eq!(dialogue_text(&notes, 0, 24), "hello world");
    }
    use crate::shell::engine::frames::sheet::Cel;

    fn cues(c: &[(f64, f64, &str)]) -> Vec<Cue> {
        c.iter()
            .map(|&(start, end, v)| Cue {
                start,
                end,
                value: v.into(),
            })
            .collect()
    }

    #[test]
    fn shapes_on_twos_as_the_current_app() {
        // (lipsync.test.ts)
        let f = 1.0 / 24.0;
        let c = cues(&[
            (0.0, 2.0 * f, "X"),
            (2.0 * f, 5.0 * f, "D"),
            (5.0 * f, 8.0 * f, "C"),
        ]);
        assert_eq!(
            shape_frames(&c, 24, 8, 2, 0),
            ["X", "X", "D", "D", "D", "D", "C", "C"]
        );
        assert_eq!(
            shape_frames(&c, 24, 8, 1, 0),
            ["X", "X", "D", "D", "D", "C", "C", "C"]
        );
        // a closed mouth is never lost to the twos
        let c = cues(&[
            (0.0, 3.0 * f, "D"),
            (3.0 * f, 3.5 * f, "A"),
            (3.5 * f, 8.0 * f, "C"),
        ]);
        assert_eq!(
            shape_frames(&c, 24, 8, 2, 0),
            ["D", "D", "A", "A", "C", "C", "C", "C"]
        );
        // leads the sound, rests past the end
        let c = cues(&[(0.0, 4.0 * f, "X"), (4.0 * f, 8.0 * f, "F")]);
        assert_eq!(
            shape_frames(&c, 24, 10, 1, 2),
            ["X", "X", "F", "F", "F", "F", "X", "X", "X", "X"]
        );
    }

    #[test]
    fn charts_stand_ins_and_writing() {
        let chart: Chart = [("A", 10), ("C", 12), ("D", 13), ("F", 15)]
            .map(|(k, v)| (k.to_string(), v))
            .into();
        assert_eq!(drawing_for(&chart, "D"), 13);
        assert_eq!(drawing_for(&chart, "X"), 10);
        assert_eq!(drawing_for(&chart, "B"), 12);
        assert_eq!(drawing_for(&chart, "E"), 12);
        assert_eq!(drawing_for(&Chart::new(), "A"), 0);
        assert_eq!(extended_of(&chart), "");
        let ext: Chart = [("A", 1), ("X", 2), ("G", 3)]
            .map(|(k, v)| (k.to_string(), v))
            .into();
        assert_eq!(extended_of(&ext), "GX");
        let mut c: Chart = [("B".to_string(), 7)].into();
        auto_chart(&mut c, &[5, 7, 8, 9, 0, 11]);
        let want: Chart = [("A", 5), ("B", 7), ("C", 8), ("D", 9), ("E", 11)]
            .map(|(k, v)| (k.to_string(), v))
            .into();
        assert_eq!(c, want);
        // written onto the frames, the rest left
        let mut t = Track::new(1, 'C');
        t.cels = vec![Cel::new(1, 2, Mark::None), Cel::new(2, 6, Mark::None)];
        let ch: Chart = [("A", 10), ("D", 13)]
            .map(|(k, v)| (k.to_string(), v))
            .into();
        let sh = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        write_mouths(&mut t, 2, &sh(&["A", "A", "D", "D"]), &ch);
        let d = |t: &Track, n| t.spell(n).iter().map(|x| x.0).collect::<Vec<_>>();
        assert_eq!(d(&t, 8), [1, 1, 10, 10, 13, 13, 2, 2]);
        write_mouths(&mut t, 9, &sh(&["D"]), &ch);
        assert_eq!(d(&t, 10), [1, 1, 10, 10, 13, 13, 2, 2, 0, 13]);
    }

    #[test]
    fn rhubarbs_command_line_and_answer() {
        let a = args(false, "XQG", Path::new("/t/a.wav"), None);
        assert_eq!(
            a,
            [
                "--machineReadable",
                "-f",
                "json",
                "-r",
                "phonetic",
                "--extendedShapes",
                "XG",
                "/t/a.wav"
            ]
        );
        let a = args(true, "", Path::new("/t/a.wav"), Some(Path::new("/t/a.txt")));
        assert!(a.contains(&"pocketSphinx".to_string()) && a.contains(&"/t/a.txt".to_string()));
        let c =
            parse(r#"{"metadata":{},"mouthCues":[{"start":0.0,"end":0.2,"value":"X"}]}"#).unwrap();
        assert_eq!(c, cues(&[(0.0, 0.2, "X")]));
        assert!(
            matches!(status(r#"{"type":"progress","value":0.5}"#), Status::Progress(v) if v == 0.5)
        );
        assert!(
            matches!(status(r#"{"type":"failure","reason":"no"}"#), Status::Failure(r) if r == "no")
        );
    }
}
