//! The timeline, shared: this app's (layers and drawings by their ids here) and the
//! session's (layers by their shared id, drawings by theirs: "<member>:<n>"; "" = an
//! empty cel), and the way between them, as together.ts's `toShared` / `fromShared`.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::edit::is_sound_key;
use crate::js::{self, finite, integer, is_lid, num, or, slice16};
use crate::lines::js_round;

/// One drawing held for some frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Exposure {
    /// the drawing shown (0 = an empty cel)
    pub drawing: u32,
    /// frames it is held for (1–999)
    pub length: u32,
}

/// A rectangle of the canvas, in canvas pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Camera {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Cut {
    pub id: u32,
    pub name: String,
    /// layer id → its exposures; a layer missing here is empty all cut long
    pub tracks: BTreeMap<u32, Vec<Exposure>>,
    pub camera: Option<Camera>,
    /// exposure-sheet notes, frame → text
    pub action: BTreeMap<u32, String>,
    pub dialogue: BTreeMap<u32, String>,
    /// "flash", "dissolve", "fade-black", "fade-white", "wipe" or "iris" (none: a hard cut);
    /// shared as the file keeps them: a newer kind as "dissolve" with `transitionStyle`, so
    /// an older app shows a dissolve
    pub transition: Option<String>,
    /// the transition's length in frames (none: its default)
    pub transition_frames: Option<u32>,
    /// camera shake keys: (frame, x, y, zoom) (sent only when there are some)
    pub shake: Vec<[f64; 4]>,
    /// the shot board's status, note and who's on it (sent only when set)
    pub status: Option<String>,
    pub shot_note: String,
    pub assignee: String,
    /// production tracking (S15-T13): the due date ("YYYY-MM-DD") and the status changes,
    /// each (when, seconds since 1970; the status; who) (sent only when set)
    pub due: String,
    pub shot_log: Vec<(i64, String, String)>,
}

/// A sound file placed in a scene.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AudioClip {
    pub id: u32,
    pub name: String,
    /// the sound file's key (the studio keeps the bytes)
    pub file: String,
    /// the scene frame it starts on (negative: before the scene)
    pub start: f64,
    /// loudness (1 = as recorded; 0–16)
    pub gain: f64,
    pub muted: bool,
}

/// A marker on a scene frame.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Marker {
    pub frame: u32,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    pub id: u32,
    pub name: String,
    pub cuts: Vec<Cut>,
    pub audio: Vec<AudioClip>,
    pub markers: Vec<Marker>,
}

/// A lip-sync mouth chart: the drawing of a layer for each mouth shape.
/// A drawing library set: its name, its layer, its drawings (label, drawing).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LibrarySet {
    pub name: String,
    pub layer: u32,
    pub items: Vec<(String, u32)>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MouthChart {
    pub layer: u32,
    /// "A"…"H", "X" → drawing
    pub shapes: BTreeMap<String, u32>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PaletteColour {
    pub name: String,
    /// `#rrggbb`, lower case
    pub hex: String,
}

/// A character palette.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Palette {
    pub name: String,
    pub colours: Vec<PaletteColour>,
}

/// This app's timeline (the studio's `Timeline`; empty lists and maps are "none").
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Timeline {
    pub scenes: Vec<Scene>,
    /// static layers: one drawing all cut long
    pub statics: Vec<u32>,
    pub mouths: Vec<MouthChart>,
    /// the drawing library's sets (sent only when there are some: older apps don't know it)
    pub library: Vec<LibrarySet>,
    /// drawing → "key", "breakdown" or "inbetween"
    pub kinds: BTreeMap<u32, String>,
    /// layer → its production stage
    pub stages: BTreeMap<u32, String>,
    pub palettes: Vec<Palette>,
    /// colorize masks: hints layer → (line layer, flats layer, gap px)
    pub colorize: BTreeMap<u32, (u32, u32, f32)>,
    /// keyframed properties: layer → its keys (as `motion.ts` reads them)
    pub motion: BTreeMap<u32, Vec<Value>>,
    /// shading layers' tones: layer → `#rrggbb` (the colour the brush takes on it)
    pub tones: BTreeMap<u32, String>,
    /// a greyscale project (everyone paints in greys); None: not said (an app that doesn't
    /// know it leaves this one's as it is)
    pub greyscale: Option<bool>,
    /// colour labels (S23-T31): layer → 1–8 (None: not said, as when a project has never
    /// had labels: the timeline goes out as it always did)
    pub labels: Option<BTreeMap<u32, u8>>,
    /// groups' colour labels by this app's group id (the session's group ids are put in and
    /// read by [`crate::Together`]: `groupLabels`)
    pub group_labels: BTreeMap<u32, u8>,
    /// the labels' names (None: not said: an app that doesn't know them leaves this one's)
    pub label_names: Option<Vec<String>>,
    /// titles that animate (S23-T18): each as the project keeps it, its `layer` this app's
    /// (None: not said)
    pub titles: Option<Vec<Value>>,
}

/// The most colour labels.
pub const LABELS: u8 = 8;

/// A colour as `#rrggbb` in lower case, if it is one.
fn hex_colour(v: Option<&Value>) -> Option<String> {
    let hex = v.and_then(Value::as_str)?.to_lowercase();
    (hex.len() == 7
        && hex.starts_with('#')
        && hex[1..]
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
    .then_some(hex)
}

/// `readKeys`: a layer's keys from anywhere, checked, sorted, one a frame.
pub fn read_keys(v: Option<&Value>) -> Vec<Value> {
    let Some(list) = v.and_then(Value::as_array) else {
        return Vec::new();
    };
    let num = |o: &serde_json::Map<String, Value>, k: &str, lo: f64, hi: f64, d: f64| {
        o.get(k)
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .map_or(d, |v| v.clamp(lo, hi))
    };
    let mut out: Vec<(u64, Value)> = Vec::new();
    for o in list.iter().filter_map(Value::as_object) {
        let Some(frame) = o
            .get("frame")
            .and_then(Value::as_f64)
            .filter(|f| f.is_finite() && *f >= 0.0)
        else {
            continue;
        };
        let frame = frame.min(1e6).round() as u64;
        let ease = o
            .get("ease")
            .and_then(Value::as_str)
            .filter(|e| ["linear", "in", "out", "inout", "hold", "curve"].contains(e))
            .unwrap_or("linear");
        // (a timing curve and the path's handles, when it has them: S23-T01)
        let nums = |k: &str, n: usize, lo: f64, hi: f64| -> Option<Value> {
            let a = o.get(k)?.as_array()?;
            let v: Vec<f64> = a.iter().filter_map(Value::as_f64).collect();
            (a.len() == n && v.len() == n && v.iter().all(|x| x.is_finite()))
                .then(|| Value::Array(v.iter().map(|x| js::num(x.clamp(lo, hi))).collect()))
        };
        let mut fields = vec![
            ("frame", frame.into()),
            ("opacity", js::num(num(o, "opacity", 0.0, 1.0, 1.0))),
            ("x", js::num(num(o, "x", -1e5, 1e5, 0.0))),
            ("y", js::num(num(o, "y", -1e5, 1e5, 0.0))),
            ("scale", js::num(num(o, "scale", 0.01, 100.0, 1.0))),
            ("angle", js::num(num(o, "angle", -1e5, 1e5, 0.0))),
            ("ease", ease.into()),
        ];
        if let Some(c) = nums("curve", 4, -2.0, 3.0).filter(|c| {
            let x = |i: usize| c[i].as_f64().unwrap_or(-1.0);
            (0.0..=1.0).contains(&x(0)) && (0.0..=1.0).contains(&x(2))
        }) {
            fields.push(("curve", c));
        }
        for k in ["pathIn", "pathOut"] {
            if let Some(h) = nums(k, 2, -1e5, 1e5) {
                fields.push((k, h));
            }
        }
        out.push((frame, js::object(fields)));
    }
    // (sorted, the first key on a frame kept)
    out.sort_by_key(|(f, _)| *f);
    out.dedup_by_key(|(f, _)| *f);
    out.truncate(500);
    out.into_iter().map(|(_, v)| v).collect()
}

/// Colorize masks' gaps are kept to this (px).
pub const COLORIZE_GAP_MAX: f64 = 64.0;

pub const DRAWING_KINDS: [&str; 3] = ["key", "breakdown", "inbetween"];
pub const STAGES: [&str; 8] = [
    "board", "rough", "tiedown", "clean", "tone", "flats", "shade", "comp",
];
pub const MOUTH_SHAPES: [&str; 9] = ["A", "B", "C", "D", "E", "F", "G", "H", "X"];
pub const MAX_PALETTES: usize = 32;
pub const MAX_COLOURS: usize = 64;

fn clean_name(v: Option<&Value>, fallback: &str) -> String {
    let s = match v.and_then(Value::as_str) {
        Some(s) => slice16(js::trim(s), 40),
        None => String::new(),
    };
    if s.is_empty() { fallback.into() } else { s }
}

/// `readPalettes`: palettes from a file or a peer, anything unusable dropped, sizes capped.
pub fn read_palettes(raw: Option<&Value>) -> Vec<Palette> {
    let Some(raw) = raw.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out: Vec<Palette> = Vec::new();
    for p in raw.iter().take(MAX_PALETTES) {
        if !(p.is_object() || p.is_array()) {
            continue;
        }
        let mut colours = Vec::new();
        for c in p
            .get("colours")
            .and_then(Value::as_array)
            .map_or(&[][..], |a| &a[..a.len().min(MAX_COLOURS)])
        {
            let hex = c
                .get("hex")
                .and_then(Value::as_str)
                .map(str::to_lowercase)
                .unwrap_or_default();
            if hex.len() == 7
                && hex.starts_with('#')
                && hex[1..]
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            {
                colours.push(PaletteColour {
                    name: clean_name(c.get("name"), &hex),
                    hex,
                });
            }
        }
        let fallback = format!("Palette {}", out.len() + 1);
        out.push(Palette {
            name: clean_name(p.get("name"), &fallback),
            colours,
        });
    }
    out
}

fn palettes_json(p: &[Palette]) -> Value {
    p.iter()
        .map(|p| {
            js::object(vec![
                ("name", p.name.clone().into()),
                (
                    "colours",
                    p.colours
                        .iter()
                        .map(|c| {
                            js::object(vec![
                                ("name", c.name.clone().into()),
                                ("hex", c.hex.clone().into()),
                            ])
                        })
                        .collect(),
                ),
            ])
        })
        .collect()
}

fn notes_json(n: &BTreeMap<u32, String>) -> Value {
    Value::Object(
        n.iter()
            .map(|(f, t)| (f.to_string(), Value::from(t.clone())))
            .collect(),
    )
}

/// `toShared`: this app's timeline for the session (only shared layers: `lid_of` gives
/// a layer's shared id, `did_of` a drawing's).
pub fn to_shared(
    tl: &Timeline,
    lid_of: &dyn Fn(u32) -> Option<String>,
    did_of: &mut dyn FnMut(u32) -> String,
) -> Value {
    let mut did = |d: u32| if d != 0 { did_of(d) } else { String::new() };
    let scenes: Vec<Value> = tl
        .scenes
        .iter()
        .map(|s| {
            let mut sc = js::object(vec![("name", s.name.clone().into())]);
            if !s.markers.is_empty() {
                sc["markers"] = s
                    .markers
                    .iter()
                    .map(|m| {
                        js::object(vec![
                            ("frame", m.frame.into()),
                            ("label", m.label.clone().into()),
                        ])
                    })
                    .collect();
            }
            if !s.audio.is_empty() {
                sc["audio"] = s
                    .audio
                    .iter()
                    .map(|a| {
                        js::object(vec![
                            ("name", a.name.clone().into()),
                            ("file", a.file.clone().into()),
                            ("start", num(a.start)),
                            ("gain", num(a.gain)),
                            ("muted", a.muted.into()),
                        ])
                    })
                    .collect();
            }
            let cuts: Vec<Value> = s
                .cuts
                .iter()
                .map(|c| {
                    let mut cut = js::object(vec![("name", c.name.clone().into())]);
                    if let Some(cam) = &c.camera {
                        cut["camera"] = js::object(vec![
                            ("x", num(cam.x)),
                            ("y", num(cam.y)),
                            ("width", num(cam.width)),
                            ("height", num(cam.height)),
                        ]);
                    }
                    // (the studio keeps an empty notes object when its notes are cleared)
                    if !c.action.is_empty() {
                        cut["action"] = notes_json(&c.action);
                    }
                    if !c.dialogue.is_empty() {
                        cut["dialogue"] = notes_json(&c.dialogue);
                    }
                    if let Some(t) = &c.transition {
                        // (as the file keeps them: a kind the studio doesn't know goes as a
                        // dissolve, its own kind beside it)
                        if t == "flash" || t == "dissolve" {
                            cut["transition"] = t.clone().into();
                        } else {
                            cut["transition"] = "dissolve".into();
                            cut["transitionStyle"] = t.clone().into();
                        }
                        if let Some(n) = c.transition_frames {
                            cut["transitionFrames"] = n.into();
                        }
                    }
                    if !c.shake.is_empty() {
                        cut["cameraShake"] = c
                            .shake
                            .iter()
                            .map(|k| {
                                js::object(vec![
                                    ("frame", num(k[0])),
                                    ("x", num(k[1])),
                                    ("y", num(k[2])),
                                    ("zoom", num(k[3])),
                                ])
                            })
                            .collect();
                    }
                    if let Some(st) = &c.status {
                        cut["status"] = st.clone().into();
                    }
                    if !c.shot_note.is_empty() {
                        cut["shotNote"] = c.shot_note.clone().into();
                    }
                    if !c.assignee.is_empty() {
                        cut["assignee"] = c.assignee.clone().into();
                    }
                    if !c.due.is_empty() {
                        cut["due"] = c.due.clone().into();
                    }
                    if !c.shot_log.is_empty() {
                        cut["shotLog"] = Value::Array(
                            c.shot_log
                                .iter()
                                .map(|(at, st, who)| {
                                    let mut o = Map::new();
                                    o.insert("at".into(), num(*at as f64));
                                    o.insert("status".into(), st.clone().into());
                                    if !who.is_empty() {
                                        o.insert("who".into(), who.clone().into());
                                    }
                                    Value::Object(o)
                                })
                                .collect(),
                        );
                    }
                    let mut tracks = Map::new();
                    for (l, t) in &c.tracks {
                        if let Some(lid) = lid_of(*l) {
                            tracks.insert(
                                lid,
                                t.iter()
                                    .map(|e| {
                                        js::object(vec![
                                            ("d", did(e.drawing).into()),
                                            ("n", e.length.into()),
                                        ])
                                    })
                                    .collect(),
                            );
                        }
                    }
                    cut["tracks"] = Value::Object(tracks);
                    cut
                })
                .collect();
            sc["cuts"] = cuts.into();
            sc
        })
        .collect();
    let statics: Vec<Value> = tl
        .statics
        .iter()
        .filter_map(|l| lid_of(*l))
        .map(Value::from)
        .collect();
    let mouths: Vec<Value> = tl
        .mouths
        .iter()
        .filter_map(|m| {
            let lid = lid_of(m.layer)?;
            let mut shapes = Map::new();
            for (k, d) in &m.shapes {
                if *d != 0 {
                    shapes.insert(k.clone(), did(*d).into());
                }
            }
            Some(js::object(vec![
                ("lid", lid.into()),
                ("shapes", Value::Object(shapes)),
            ]))
        })
        .collect();
    let library: Vec<Value> = tl
        .library
        .iter()
        .filter_map(|set| {
            let lid = lid_of(set.layer)?;
            let items: Vec<Value> = set
                .items
                .iter()
                .filter(|(_, d)| *d != 0)
                .map(|(label, d)| {
                    js::object(vec![
                        ("label", label.clone().into()),
                        ("did", did(*d).into()),
                    ])
                })
                .collect();
            Some(js::object(vec![
                ("name", set.name.clone().into()),
                ("lid", lid.into()),
                ("items", items.into()),
            ]))
        })
        .collect();
    let mut kinds = Map::new();
    for (d, k) in &tl.kinds {
        if *d != 0 {
            kinds.insert(did(*d), k.clone().into());
        }
    }
    let mut stages = Map::new();
    for (l, st) in &tl.stages {
        if let Some(lid) = lid_of(*l) {
            stages.insert(lid, st.clone().into());
        }
    }
    let mut colorize = Map::new();
    for (h, (lines, flats, gap)) in &tl.colorize {
        if let (Some(h), Some(l), Some(f)) = (lid_of(*h), lid_of(*lines), lid_of(*flats)) {
            colorize.insert(
                h,
                js::object(vec![
                    ("lines", l.into()),
                    ("flats", f.into()),
                    ("gap", js::num(*gap as f64)),
                ]),
            );
        }
    }
    let mut tones = Map::new();
    for (l, hex) in &tl.tones {
        if let Some(lid) = lid_of(*l) {
            tones.insert(lid, hex.clone().into());
        }
    }
    let mut out = js::object(vec![
        ("scenes", scenes.into()),
        ("statics", statics.into()),
        ("mouths", mouths.into()),
        ("kinds", Value::Object(kinds)),
        ("stages", Value::Object(stages)),
        ("palettes", palettes_json(&tl.palettes)),
        ("colorize", Value::Object(colorize)),
        ("motion", {
            let mut m = Map::new();
            for (l, keys) in &tl.motion {
                if let Some(lid) = lid_of(*l) {
                    m.insert(lid, Value::Array(keys.clone()));
                }
            }
            Value::Object(m)
        }),
    ]);
    if !library.is_empty()
        && let Value::Object(o) = &mut out
    {
        o.insert("library".into(), library.into());
    }
    // (only when there are some: an app without tones sends what it always did)
    if !tones.is_empty() {
        out["tones"] = Value::Object(tones);
    }
    if let Some(g) = tl.greyscale {
        out["greyscale"] = Value::Bool(g);
    }
    // colour labels and titles, once a project has them (then always: none is news too)
    if let Some(l) = &tl.labels {
        let mut labels = Map::new();
        for (l, n) in l {
            if let Some(lid) = lid_of(*l) {
                labels.insert(lid, Value::from(*n));
            }
        }
        out["labels"] = Value::Object(labels);
    }
    if let Some(names) = &tl.label_names {
        out["labelNames"] = Value::from(names.clone());
    }
    if let Some(t) = &tl.titles {
        let titles: Vec<Value> = t
            .iter()
            .filter_map(|t| {
                let l = t.get("layer").and_then(Value::as_u64)?;
                let lid = lid_of(l as u32)?;
                let mut t = t.clone();
                t["layer"] = lid.into();
                Some(t)
            })
            .collect();
        out["titles"] = Value::Array(titles);
    }
    out
}

/// A title from the session, checked: its numbers in range, its kinds known (as
/// `titles::from_json` reads a project's), its layer this app's (`layer`).
fn read_title(t: &Value, layer: u32) -> Option<Value> {
    let o = t.as_object()?;
    let n = |k: &str| {
        o.get(k)
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .map_or(0, |v| v.clamp(0.0, 600.0) as u32)
    };
    let id = |k: &str| {
        o.get(k)
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|v| v as u32)
    };
    let kind = |k: &str, ok: &[&str]| {
        o.get(k)
            .and_then(Value::as_str)
            .filter(|v| ok.contains(v))
            .unwrap_or("none")
            .to_string()
    };
    Some(js::object(vec![
        ("layer", layer.into()),
        ("scene", id("scene")?.into()),
        ("cut", id("cut")?.into()),
        ("start", n("start").into()),
        (
            "in",
            kind(
                "in",
                &["none", "type-on", "letter-fade", "word-fade", "fade"],
            )
            .into(),
        ),
        ("per", n("per").max(1).into()),
        ("fade", n("fade").max(1).into()),
        ("hold", n("hold").into()),
        (
            "out",
            kind(
                "out",
                &[
                    "none",
                    "fade",
                    "slide-left",
                    "slide-right",
                    "slide-up",
                    "slide-down",
                ],
            )
            .into(),
        ),
        ("outLen", n("outLen").into()),
        (
            "text",
            slice16(o.get("text").and_then(Value::as_str).unwrap_or(""), 20_000).into(),
        ),
    ]))
}

/// `Object.entries(v)` of a JSON value (an array's indices too, as JavaScript gives them).
fn entries(v: Option<&Value>) -> Vec<(String, &Value)> {
    match v {
        Some(Value::Object(m)) => m.iter().map(|(k, v)| (k.clone(), v)).collect(),
        Some(Value::Array(a)) => a
            .iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), v))
            .collect(),
        _ => Vec::new(),
    }
}

/// A frame number as an object key (`Number.isInteger(+f) && +f >= 0`).
fn frame_key(f: &str) -> Option<u32> {
    let n = js::to_number(f);
    (n.is_finite() && n.fract() == 0.0 && n >= 0.0 && n <= u32::MAX as f64).then_some(n as u32)
}

fn notes(n: Option<&Value>) -> BTreeMap<u32, String> {
    let mut out = BTreeMap::new();
    if n.is_some_and(|n| n.is_object() || n.is_array()) {
        for (f, text) in entries(n) {
            if let (Some(f), Some(t)) = (frame_key(&f), text.as_str())
                && !t.is_empty()
            {
                out.insert(f, slice16(t, 500));
            }
        }
    }
    out
}

/// `fromShared`: a timeline from the session, as this app's. `id_of` gives a shared
/// layer's id here, `local_of` a drawing's (making one when it's new). `local` is this
/// app's timeline now: its unshared layers' tracks and stages stay (`is_shared` says
/// which layers are shared, from whoever sent it).
pub fn from_shared(
    s: &Value,
    id_of: &dyn Fn(&str) -> Option<u32>,
    local_of: &mut dyn FnMut(&str) -> u32,
    local: &Timeline,
    is_shared: &dyn Fn(u32) -> bool,
) -> Timeline {
    let mut drawing = |d: Option<&Value>| match d.and_then(Value::as_str) {
        Some(d) if is_lid(d) => local_of(d),
        _ => 0,
    };
    let empty = Vec::new();
    let scenes_in = s.get("scenes").and_then(Value::as_array).unwrap_or(&empty);
    let mut scenes = Vec::new();
    for (si, sc) in scenes_in.iter().take(200).enumerate() {
        let mine = local.scenes.get(si);
        let name = js::string(Some(
            or(sc.get("name")).unwrap_or(&Value::String(format!("Scene {}", si + 1))),
        ));
        let audio = match sc.get("audio").and_then(Value::as_array) {
            Some(a) if !a.is_empty() => a
                .iter()
                .filter(|a| js::str_if(a.get("file"), is_sound_key).is_some())
                .take(200)
                .enumerate()
                .map(|(i, a)| AudioClip {
                    id: i as u32 + 1,
                    name: slice16(
                        &js::string(Some(or(a.get("name")).unwrap_or(&Value::from("Sound")))),
                        100,
                    ),
                    file: a["file"].as_str().unwrap().into(),
                    start: finite(a.get("start")).map_or(0.0, js_round),
                    gain: finite(a.get("gain")).map_or(1.0, |g| g.clamp(0.0, 16.0)),
                    muted: js::truthy(a.get("muted")),
                })
                .collect(),
            _ => Vec::new(),
        };
        let markers = match sc.get("markers").and_then(Value::as_array) {
            Some(m) if !m.is_empty() => m
                .iter()
                .filter_map(|m| {
                    let f =
                        integer(m.get("frame")).filter(|f| *f >= 0.0 && *f <= u32::MAX as f64)?;
                    Some(Marker {
                        frame: f as u32,
                        label: slice16(
                            &js::string(Some(or(m.get("label")).unwrap_or(&Value::from("")))),
                            100,
                        ),
                    })
                })
                .collect(),
            _ => Vec::new(),
        };
        let cuts_in = sc.get("cuts").and_then(Value::as_array).unwrap_or(&empty);
        let mut cuts = Vec::new();
        for (ci, c) in cuts_in.iter().take(500).enumerate() {
            let mut tracks = BTreeMap::new();
            for (lid, t) in entries(or(c.get("tracks"))) {
                let (Some(id), Some(t)) = (id_of(&lid), t.as_array()) else {
                    continue;
                };
                tracks.insert(
                    id,
                    t.iter()
                        .take(5000)
                        .map(|e| Exposure {
                            drawing: drawing(e.get("d")),
                            length: integer(e.get("n")).map_or(1, |n| n.clamp(1.0, 999.0) as u32),
                        })
                        .collect(),
                );
            }
            // this app's own, unshared layers keep their tracks
            if let Some(mc) = mine.and_then(|m| m.cuts.get(ci)) {
                for (l, t) in &mc.tracks {
                    if !is_shared(*l) {
                        tracks.insert(*l, t.clone());
                    }
                }
            }
            let camera = c.get("camera").and_then(|cam| {
                let (x, y, w, h) = (
                    finite(cam.get("x"))?,
                    finite(cam.get("y"))?,
                    finite(cam.get("width"))?,
                    finite(cam.get("height"))?,
                );
                (w > 0.0 && h > 0.0).then_some(Camera {
                    x,
                    y,
                    width: w,
                    height: h,
                })
            });
            // (as the studio reads them; a newer kind beside a dissolve, as the file has it)
            let transition = match c.get("transition").and_then(Value::as_str) {
                Some(t @ ("flash" | "dissolve")) => {
                    match c.get("transitionStyle").and_then(Value::as_str) {
                        Some(k @ ("fade-black" | "fade-white" | "wipe" | "iris"))
                            if t == "dissolve" =>
                        {
                            Some(k.to_string())
                        }
                        _ => Some(t.to_string()),
                    }
                }
                _ => None,
            };
            let transition_frames = c
                .get("transitionFrames")
                .and_then(Value::as_u64)
                .filter(|n| (2..=240).contains(n) && transition.is_some())
                .map(|n| n as u32);
            cuts.push(Cut {
                id: ci as u32 + 1,
                name: slice16(
                    &js::string(Some(
                        or(c.get("name")).unwrap_or(&Value::String(format!("Cut {}", ci + 1))),
                    )),
                    100,
                ),
                tracks,
                camera,
                action: notes(c.get("action")),
                dialogue: notes(c.get("dialogue")),
                transition,
                transition_frames,
                shake: shake_of(c.get("cameraShake")),
                status: c
                    .get("status")
                    .and_then(Value::as_str)
                    .filter(|t| SHOT_STATUSES.contains(t))
                    .map(str::to_string),
                shot_note: c
                    .get("shotNote")
                    .and_then(Value::as_str)
                    .map_or(String::new(), |t| slice16(t, 2000)),
                assignee: c
                    .get("assignee")
                    .and_then(Value::as_str)
                    .map_or(String::new(), |t| slice16(t, 100)),
                due: c
                    .get("due")
                    .and_then(Value::as_str)
                    .filter(|t| is_day(t))
                    .map_or(String::new(), str::to_string),
                shot_log: shot_log_of(c.get("shotLog")),
            });
        }
        scenes.push(Scene {
            id: si as u32 + 1,
            name: slice16(&name, 100),
            cuts,
            audio,
            markers,
        });
    }
    let mut statics: Vec<u32> = s
        .get("statics")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|l| l.as_str().and_then(id_of))
                .collect()
        })
        .unwrap_or_default();
    for l in &local.statics {
        if !is_shared(*l) && !statics.contains(l) {
            statics.push(*l);
        }
    }
    let mut mouths = Vec::new();
    for m in s.get("mouths").and_then(Value::as_array).unwrap_or(&empty) {
        let Some(layer) = m.get("lid").and_then(Value::as_str).and_then(id_of) else {
            continue;
        };
        let mut shapes = BTreeMap::new();
        for (k, d) in entries(or(m.get("shapes"))) {
            if MOUTH_SHAPES.contains(&k.as_str()) {
                let d = drawing(Some(d));
                if d != 0 {
                    shapes.insert(k, d);
                }
            }
        }
        mouths.push(MouthChart { layer, shapes });
    }
    let mut library = Vec::new();
    for set in s
        .get("library")
        .and_then(Value::as_array)
        .unwrap_or(&empty)
        .iter()
        .take(256)
    {
        let Some(layer) = set.get("lid").and_then(Value::as_str).and_then(id_of) else {
            continue;
        };
        let name: String = set
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .take(200)
            .collect();
        let items: Vec<(String, u32)> = set
            .get("items")
            .and_then(Value::as_array)
            .unwrap_or(&empty)
            .iter()
            .take(512)
            .filter_map(|it| {
                let d = drawing(it.get("did"));
                (d != 0).then(|| {
                    (
                        it.get("label")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .chars()
                            .take(200)
                            .collect(),
                        d,
                    )
                })
            })
            .collect();
        library.push(LibrarySet { name, layer, items });
    }
    let mut kinds = BTreeMap::new();
    for (d, k) in entries(or(s.get("kinds"))) {
        if let Some(k) = k.as_str().filter(|k| DRAWING_KINDS.contains(k)) {
            let d = drawing(Some(&Value::String(d)));
            if d != 0 {
                kinds.insert(d, k.to_string());
            }
        }
    }
    let mut stages = BTreeMap::new();
    let sent = s.get("stages").filter(|v| js::truthy(Some(v)));
    if sent.is_some_and(|v| v.is_object() || v.is_array()) {
        for (lid, st) in entries(sent) {
            if let (Some(id), Some(st)) = (id_of(&lid), st.as_str())
                && STAGES.contains(&st)
            {
                stages.insert(id, st.to_string());
            }
        }
    }
    // this app's own, unshared layers keep their stages (all of them, from an app that
    // doesn't send any)
    for (l, st) in &local.stages {
        if !is_shared(*l) || sent.is_none() {
            stages.insert(*l, st.clone());
        }
    }
    // (an app that sends no palettes leaves this one's as they are)
    let palettes = match s.get("palettes") {
        None => local.palettes.clone(),
        p => read_palettes(p),
    };
    // colorize masks: the session's, and this app's own unshared ones (an app that sends
    // none leaves them all)
    let mut colorize = BTreeMap::new();
    let sent = s.get("colorize").filter(|v| v.is_object());
    for (lid, c) in entries(sent) {
        let layer = |k: &str| c.get(k).and_then(Value::as_str).and_then(id_of);
        let gap = c
            .get("gap")
            .and_then(Value::as_f64)
            .filter(|g| g.is_finite());
        if let (Some(h), Some(l), Some(f), Some(g)) =
            (id_of(&lid), layer("lines"), layer("flats"), gap)
        {
            colorize.insert(h, (l, f, g.clamp(0.0, COLORIZE_GAP_MAX) as f32));
        }
    }
    for (h, c) in &local.colorize {
        if !is_shared(*h) || sent.is_none() {
            colorize.insert(*h, *c);
        }
    }
    // keyframes: the session's, and this app's own unshared layers' (all of them, from an
    // app that sends none)
    let mut motion = BTreeMap::new();
    let sent = s.get("motion").filter(|v| v.is_object());
    for (lid, keys) in entries(sent) {
        if let Some(l) = id_of(&lid) {
            let keys = read_keys(Some(keys));
            if !keys.is_empty() {
                motion.insert(l, keys);
            }
        }
    }
    for (l, keys) in &local.motion {
        if !is_shared(*l) || sent.is_none() {
            motion.insert(*l, keys.clone());
        }
    }
    // shading layers' tones: the session's, and this app's own unshared ones (an app that
    // sends none leaves them all)
    let mut tones = BTreeMap::new();
    let sent = s.get("tones").filter(|v| v.is_object());
    for (lid, hex) in entries(sent) {
        if let (Some(l), Some(hex)) = (id_of(&lid), hex_colour(Some(hex))) {
            tones.insert(l, hex);
        }
    }
    for (l, hex) in &local.tones {
        if !is_shared(*l) || sent.is_none() {
            tones.insert(*l, hex.clone());
        }
    }
    // colour labels: the session's, and this app's own unshared layers' (all of them, from
    // an app that sends none)
    let sent = s.get("labels").filter(|v| v.is_object());
    let labels = match (sent, &local.labels) {
        (None, l) => l.clone(),
        (Some(sent), l) => {
            let mut labels = BTreeMap::new();
            for (lid, n) in entries(Some(sent)) {
                if let (Some(l), Some(n)) = (
                    id_of(&lid),
                    n.as_u64().filter(|n| (1..=LABELS as u64).contains(n)),
                ) {
                    labels.insert(l, n as u8);
                }
            }
            for (l, n) in l.iter().flatten() {
                if !is_shared(*l) {
                    labels.insert(*l, *n);
                }
            }
            Some(labels)
        }
    };
    let label_names = match s.get("labelNames").and_then(Value::as_array) {
        Some(a) => Some(
            a.iter()
                .take(LABELS as usize)
                .map(|n| slice16(n.as_str().unwrap_or(""), 24))
                .collect(),
        ),
        None => local.label_names.clone(),
    };
    // titles: the session's (on layers here), and this app's on its own unshared layers
    let titles = match s.get("titles").and_then(Value::as_array) {
        None => local.titles.clone(),
        Some(a) => {
            let mut titles: Vec<Value> = a
                .iter()
                .take(256)
                .filter_map(|t| {
                    let l = id_of(t.get("layer")?.as_str()?)?;
                    read_title(t, l)
                })
                .collect();
            for t in local.titles.iter().flatten() {
                let l = t.get("layer").and_then(Value::as_u64).unwrap_or(0) as u32;
                if !is_shared(l) {
                    titles.push(t.clone());
                }
            }
            Some(titles)
        }
    };
    Timeline {
        labels,
        group_labels: local.group_labels.clone(),
        label_names,
        titles,
        scenes: if scenes.is_empty() {
            local.scenes.clone()
        } else {
            scenes
        },
        statics,
        mouths,
        library,
        kinds,
        stages,
        palettes,
        colorize,
        motion,
        tones,
        // (an app that doesn't say leaves this one's)
        greyscale: s
            .get("greyscale")
            .and_then(Value::as_bool)
            .or(local.greyscale),
    }
}

/// A date as "YYYY-MM-DD" (digits in place; the calendar isn't checked here).
pub fn is_day(t: &str) -> bool {
    let b = t.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// The most status changes a cut keeps (as `ppstudio::SHOT_LOG_MAX`).
pub const SHOT_LOG_MAX: usize = 40;

/// A cut's status changes as shared: known statuses only, the newest [`SHOT_LOG_MAX`].
fn shot_log_of(v: Option<&Value>) -> Vec<(i64, String, String)> {
    let mut out: Vec<(i64, String, String)> = v
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|e| {
                    let at = integer(e.get("at"))?;
                    let st = e
                        .get("status")
                        .and_then(Value::as_str)
                        .filter(|t| SHOT_STATUSES.contains(t))?;
                    let who = e
                        .get("who")
                        .and_then(Value::as_str)
                        .map_or(String::new(), |t| slice16(t, 100));
                    Some((at as i64, st.to_string(), who))
                })
                .collect()
        })
        .unwrap_or_default();
    if out.len() > SHOT_LOG_MAX {
        out.drain(..out.len() - SHOT_LOG_MAX);
    }
    out
}

/// The shot board's statuses, in order (as `ppstudio::SHOT_STATUSES`).
pub const SHOT_STATUSES: [&str; 6] = ["storyboard", "rough", "clean-up", "colour", "comp", "done"];

/// Camera shake keys as sent: in frame order, at most 5000, each finite (zoom 1–4).
fn shake_of(v: Option<&Value>) -> Vec<[f64; 4]> {
    let Some(a) = v.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out: Vec<[f64; 4]> = a
        .iter()
        .take(5000)
        .filter_map(|k| {
            let f = integer(k.get("frame"))?;
            let (x, y) = (finite(k.get("x"))?, finite(k.get("y"))?);
            let z = finite(k.get("zoom")).unwrap_or(1.0);
            (0.0..100_000.0).contains(&f).then_some([
                f,
                x.clamp(-100_000.0, 100_000.0),
                y.clamp(-100_000.0, 100_000.0),
                z.clamp(1.0, 4.0),
            ])
        })
        .collect();
    out.sort_by(|a, b| a[0].total_cmp(&b[0]));
    out.dedup_by(|a, b| a[0] == b[0]);
    out
}
