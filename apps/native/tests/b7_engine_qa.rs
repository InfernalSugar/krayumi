//! QA for Phase 7 batch 7 through the engine as the window drives it (`Engine::pointer`,
//! `Engine::apply`): a first fill on a shading layer stops at the tone lines (as the current
//! app's `fillAlso`); line-layer edits leave exactly the pixels the strokes draw from nothing
//! (moved, a point dragged, scaled, turned, an erase mark carried), each one undo and one redo
//! step; palette edits one undo step; a text kept, moved and reopened; a line layer and a
//! text layer saved and opened again; and the timings (`--ignored`): carrying a fill at
//! 1080p and 4K, typing a 200-character text at 4K, a ColorDrop's spread, the 2,000-stroke
//! drag at 1080p; and the projects for the window (`b7_window.py`).
//!
//! ```sh
//! PP_QA_OUT=target/b7qa/out PP_B6_4K=…/layers20-4k.ppstudio \
//!   env -u DISPLAY -u WAYLAND_DISPLAY dbus-run-session -- \
//!   cargo test --release -p krayumi-native --test b7_engine_qa -- --include-ignored --test-threads 1
//! ```
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use krayumi_native::shell::engine::tools::{colour, lines_tool};
use krayumi_native::shell::engine::{Engine, Phase, Sample, files, lines};
use krayumi_native::state::{Action, State, Tool, Workspace};
use krayumi_together::lines::LineStroke;
use serde_json::{Value, json};

fn out_dir() -> PathBuf {
    let d = std::env::var_os("PP_QA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("pp-b7-qa-{}", std::process::id())));
    let _ = std::fs::create_dir_all(&d);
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
        }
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
    json!({"n": v.len(), "p50": pct(v, 0.5), "p99": pct(v, 0.99), "max": pct(v, 1.0)})
}

fn settle(e: &mut Engine, s: &mut State, ms: u64) {
    let t = Instant::now();
    loop {
        let acts = std::mem::take(&mut s.actions);
        for a in acts {
            e.apply(s, &a);
        }
        e.tick(s, Instant::now());
        let _ = e.picture(s);
        if t.elapsed() > Duration::from_millis(ms) {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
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

fn drag(e: &mut Engine, s: &mut State, from: (f32, f32), to: (f32, f32), n: u32) -> Vec<f64> {
    e.pointer(s, Phase::Down, at(from.0, from.1));
    let mut ms = Vec::new();
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let p = Sample {
            ms: i * 8,
            ..at(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t)
        };
        let t0 = Instant::now();
        e.pointer(s, Phase::Move, p);
        ms.push(t0.elapsed().as_secs_f64() * 1e3);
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
    ms
}

fn click(e: &mut Engine, s: &mut State, p: (f32, f32)) {
    e.pointer(s, Phase::Down, at(p.0, p.1));
    e.pointer(s, Phase::Up, at(p.0, p.1));
}

fn other(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let ok = e.apply(s, &Action::Other(name.into()));
    e.painter.flush();
    ok
}

fn alpha(e: &Engine, id: u32, x: u32, y: u32) -> u8 {
    let w = e.painter.width();
    e.painter.layer_rgba(id)[((y * w + x) * 4 + 3) as usize]
}

/// A brush stroke through `pts` (document px) with the Liner.
fn stroke(e: &mut Engine, s: &mut State, pts: &[(f32, f32)], px: f32) {
    let (tool, b) = (s.tool, s.brush_id.clone());
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(px);
    e.down(s, pts[0].0, pts[0].1, 1.0, (0.0, 0.0), 0);
    for (i, p) in pts.iter().enumerate().skip(1) {
        e.moved(p.0, p.1, 1.0, (0.0, 0.0), i as u32 * 8);
    }
    e.up();
    e.painter.flush();
    s.tool = tool;
    s.brush_id = b;
}

fn line(a: (f32, f32), b: (f32, f32), n: usize) -> Vec<(f32, f32)> {
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        })
        .collect()
}

fn ring(e: &mut Engine, s: &mut State, r: [f32; 4]) {
    let c = [
        (r[0], r[1]),
        (r[2], r[1]),
        (r[2], r[3]),
        (r[0], r[3]),
        (r[0], r[1]),
    ];
    let mut pts = Vec::new();
    for w in c.windows(2) {
        pts.extend(line(w[0], w[1], 25));
    }
    stroke(e, s, &pts, 6.0);
}

fn sheet_engine(w: u32, h: u32) -> (Engine, State) {
    init();
    let mut s = State::demo();
    s.sheet.demo = false;
    s.frame = 0;
    s.onion = false;
    s.workspace = Workspace::Colour;
    let mut e = Engine::new(w, h);
    settle(&mut e, &mut s, 20);
    (e, s)
}

fn layer_named(e: &Engine, name: &str) -> u32 {
    e.painter
        .layers()
        .iter()
        .find(|l| l.props.name == name)
        .map(|l| l.id)
        .unwrap_or(0)
}

/// Ink (a ring) with Set up colour layers, a tone line down the ring's middle on Tone lines.
fn colour_setup() -> (Engine, State, [u32; 4]) {
    let (mut e, mut s) = sheet_engine(400, 300);
    let ink = s.sheet.tracks[0].layer;
    colour::activate(&mut e, &mut s, ink);
    let mut p = e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == ink)
        .unwrap()
        .props
        .clone();
    p.name = "Ink".into();
    e.painter.set_layer_props(ink, p, false);
    ring(&mut e, &mut s, [100.0, 100.0, 200.0, 200.0]);
    settle(&mut e, &mut s, 10);
    other(&mut e, &mut s, "Set up colour layers");
    settle(&mut e, &mut s, 10);
    let (tone, shadow, col) = (
        layer_named(&e, "Tone lines (Ink)"),
        layer_named(&e, "Shadow (Ink)"),
        layer_named(&e, "Colour (Ink)"),
    );
    assert!(tone != 0 && shadow != 0 && col != 0);
    colour::activate(&mut e, &mut s, tone);
    stroke(
        &mut e,
        &mut s,
        &line((150.0, 90.0), (150.0, 210.0), 30),
        4.0,
    );
    settle(&mut e, &mut s, 10);
    (e, s, [ink, col, shadow, tone])
}

fn fill_on(e: &mut Engine, s: &mut State, layer: u32, reference: u32, p: (f32, f32)) {
    colour::activate(e, s, layer);
    s.tool = Tool::Fill;
    s.tooling.fill_ref = reference;
    click(e, s, p);
    settle(e, s, 10);
}

/// The first fill after Set up colour layers (its new layers' cels empty), its lines from
/// the line layer, as the current app's flow: does the colour stay on the frame?
#[test]
fn a_first_fill_on_a_new_colour_layer_stays() {
    let (mut e, mut s, [ink, col, _, _]) = colour_setup();
    let before = s
        .sheet
        .tracks
        .iter()
        .find(|t| t.layer == col)
        .map(|t| t.cels.len());
    fill_on(&mut e, &mut s, col, ink, (125.0, 150.0));
    let shown = alpha(&e, col, 125, 150);
    let track = s
        .sheet
        .tracks
        .iter()
        .find(|t| t.layer == col)
        .map(|t| format!("{:?}", t.cels));
    // and without a reference (fills what's seen): the control
    let (mut e2, mut s2, [_, col2, _, _]) = colour_setup();
    fill_on(&mut e2, &mut s2, col2, 0, (125.0, 150.0));
    let shown2 = alpha(&e2, col2, 125, 150);
    let v = json!({"colour_cels_before": before, "alpha_after_fill_with_lines_from": shown, "colour_track_after": track,
        "control_no_reference_alpha": shown2, "pass": shown > 200});
    save_json("b7-first-fill-empty-cel.json", &v);
    assert!(v["pass"] == true, "{v}");
}

/// The current app passes the tone lines above a shading layer's lines to its fill
/// (`fillAlso`: `toneLayersFor`), so the first fill on Shadow stops at them, as each carried
/// fill does. (The layers get a drawing first, a dot in a corner: see the test above.)
#[test]
fn a_first_fill_on_shadow_stops_at_the_tone_lines() {
    let (mut e, mut s, [ink, col, shadow, tone]) = colour_setup();
    for l in [col, shadow] {
        colour::activate(&mut e, &mut s, l);
        stroke(&mut e, &mut s, &line((5.0, 5.0), (8.0, 5.0), 3), 3.0);
    }
    settle(&mut e, &mut s, 10);
    fill_on(&mut e, &mut s, col, ink, (125.0, 150.0));
    let flats = (alpha(&e, col, 125, 150), alpha(&e, col, 175, 150));
    fill_on(&mut e, &mut s, shadow, ink, (125.0, 150.0));
    let shade = (alpha(&e, shadow, 125, 150), alpha(&e, shadow, 175, 150));
    let v = json!({"stages": {"shadow": s.stages.get(&shadow), "tone": s.stages.get(&tone)},
        "flats_left_right_alpha": [flats.0, flats.1], "shadow_left_right_alpha": [shade.0, shade.1],
        "pass": flats.0 > 200 && flats.1 > 200 && shade.0 > 200 && shade.1 == 0});
    save_json("b7-tone-first-fill.json", &v);
    assert!(v["pass"] == true, "{v}");
}

/// A line layer with `n` wavy strokes painted with the Brush.
fn line_layer(n: usize) -> (Engine, State, u32) {
    let (mut e, mut s) = sheet_engine(400, 300);
    s.workspace = Workspace::Draw;
    e.apply(&mut s, &Action::NewLayer);
    let l = e.painter.active_layer();
    assert!(e.painter.set_lines_silent(l, true));
    settle(&mut e, &mut s, 10);
    s.colour = [0.1, 0.1, 0.1, 1.0];
    for k in 0..n {
        let y0 = 30.0 + k as f32 * (240.0 / n as f32);
        let pts: Vec<(f32, f32)> = (0..40)
            .map(|i| {
                (
                    40.0 + i as f32 * 8.0,
                    y0 + ((i as f32 + k as f32) * 0.5).sin() * 9.0,
                )
            })
            .collect();
        stroke(&mut e, &mut s, &pts, 3.0 + (k % 4) as f32 * 3.0);
    }
    settle(&mut e, &mut s, 10);
    (e, s, l)
}

/// Whether the layer's pixels are what its strokes draw from nothing: every stroke's tiles
/// drawn again (the list emptied and put back: a full redraw), compared exactly; the two
/// steps that took undone again.
fn as_from_nothing(e: &mut Engine, s: &mut State, layer: u32) -> Value {
    let now = e.painter.layer_rgba(layer);
    let list = lines_tool::strokes_of(e, layer);
    let refs: Vec<&LineStroke> = list.iter().collect();
    let (w, h) = (e.painter.width(), e.painter.height());
    let replays = lines::replays(&refs, &now, w, h);
    let a = lines_tool::edit(e, layer, Vec::new());
    let b = lines_tool::edit(e, layer, list.clone());
    e.painter.flush();
    let full = e.painter.layer_rgba(layer);
    let differ = now
        .chunks(4)
        .zip(full.chunks(4))
        .filter(|(p, q)| p != q)
        .count();
    e.apply(s, &Action::Undo);
    e.apply(s, &Action::Undo);
    settle(e, s, 5);
    let back = e.painter.layer_rgba(layer) == now;
    json!({"replays_from_nothing": replays, "full_redraw_differs_px": differ, "redraw_steps": [a, b], "undone_back": back,
        "pass": differ == 0 && back && replays != Some(false)})
}

fn one_step(
    e: &mut Engine,
    s: &mut State,
    layer: u32,
    edit: impl FnOnce(&mut Engine, &mut State),
) -> Value {
    let before = e.painter.layer_rgba(layer);
    let sb = lines_tool::strokes_of(e, layer);
    edit(e, s);
    settle(e, s, 10);
    let after = e.painter.layer_rgba(layer);
    let sa = lines_tool::strokes_of(e, layer);
    let exact = as_from_nothing(e, s, layer);
    e.apply(s, &Action::Undo);
    settle(e, s, 10);
    let undone = e.painter.layer_rgba(layer) == before && lines_tool::strokes_of(e, layer) == sb;
    e.apply(s, &Action::Redo);
    settle(e, s, 10);
    let redone = e.painter.layer_rgba(layer) == after && lines_tool::strokes_of(e, layer) == sa;
    let changed = before != after;
    json!({"changed": changed, "strokes_changed": sa != sb, "exact": exact, "undo_restores": undone, "redo_restores": redone,
        "pass": changed && undone && redone && exact["pass"] == true})
}

#[test]
fn line_edits_exact_and_one_step_each() {
    let mut rows = serde_json::Map::new();
    // move (a tap picks, a drag moves)
    let (mut e, mut s, l) = line_layer(8);
    s.tool = Tool::Lines;
    rows.insert(
        "move".into(),
        one_step(&mut e, &mut s, l, |e, s| {
            drag(
                e,
                s,
                (200.0, 30.0 + ((20.0f32) * 0.5).sin() * 9.0),
                (230.0, 70.0),
                20,
            );
        }),
    );
    // a point dragged
    let (mut e, mut s, l) = line_layer(8);
    s.tool = Tool::Lines;
    click(&mut e, &mut s, (40.0, 30.0));
    settle(&mut e, &mut s, 5);
    let ph = lines_tool::point_handles(&mut e, &s);
    let p0 = ph.as_ref().and_then(|p| p.2.get(p.2.len() / 2).copied());
    rows.insert(
        "point_handles".into(),
        json!(ph.as_ref().map(|p| p.2.len())),
    );
    if let Some(p) = p0 {
        rows.insert(
            "drag_point".into(),
            one_step(&mut e, &mut s, l, |e, s| {
                drag(e, s, p, (p.0 + 10.0, p.1 + 25.0), 15);
            }),
        );
    }
    // scaled from a corner, turned (box select all first)
    for (name, k) in [("scale_corner", 2usize), ("turn", 4usize)] {
        let (mut e, mut s, l) = line_layer(8);
        s.tool = Tool::Lines;
        drag(&mut e, &mut s, (10.0, 5.0), (395.0, 295.0), 10);
        settle(&mut e, &mut s, 5);
        let n = s.tooling.line_sel.as_ref().map_or(0, |x| x.ids.len());
        let b = lines_tool::sel_box(&mut e, &s).unwrap();
        let hs = lines_tool::transform_handles(b, s.view.zoom);
        let h = hs[k.min(hs.len() - 1)];
        let mut r = one_step(&mut e, &mut s, l, |e, s| {
            drag(e, s, h, (h.0 - 30.0, h.1 - 20.0), 15);
        });
        r["picked"] = json!(n);
        rows.insert(name.into(), r);
    }
    // restyled (the colour), deleted, pasted
    for (name, act) in [
        ("recolour", "colour"),
        ("delete", "Lines: delete"),
        ("paste", "paste"),
    ] {
        let (mut e, mut s, l) = line_layer(8);
        s.tool = Tool::Lines;
        drag(&mut e, &mut s, (10.0, 5.0), (395.0, 150.0), 10);
        settle(&mut e, &mut s, 5);
        let r = one_step(&mut e, &mut s, l, |e, s| match act {
            "colour" => {
                s.colour = [0.9, 0.1, 0.2, 1.0];
                settle(e, s, 20);
            }
            "paste" => {
                other(e, s, "Lines: copy");
                other(e, s, "Lines: paste");
            }
            a => {
                other(e, s, a);
            }
        });
        rows.insert(name.into(), r);
    }
    // an erase mark kept, then a stroke under it moved (the mark goes with it as its clip)
    let (mut e, mut s, l) = line_layer(8);
    s.tool = Tool::Eraser;
    s.eraser_id = "deevad-liner".into();
    s.set_brush_px(12.0);
    s.tooling.line_erase = krayumi_native::shell::engine::tools::lines_tool::LineErase::Mark;
    rows.insert(
        "erase_mark".into(),
        one_step(&mut e, &mut s, l, |e, s| {
            e.down(s, 120.0, 10.0, 1.0, (0.0, 0.0), 0);
            for i in 1..=40 {
                e.moved(
                    120.0 + i as f32,
                    10.0 + i as f32 * 7.0,
                    1.0,
                    (0.0, 0.0),
                    i * 8,
                );
            }
            e.up();
        }),
    );
    s.tool = Tool::Lines;
    rows.insert(
        "move_under_mark".into(),
        one_step(&mut e, &mut s, l, |e, s| {
            drag(
                e,
                s,
                (300.0, 30.0 + ((32.0f32) * 0.5).sin() * 9.0),
                (300.0, 60.0),
                20,
            );
        }),
    );
    let marks = lines_tool::strokes_of(&mut e, l)
        .iter()
        .filter(|x| x.erase || !x.clip.is_empty())
        .count();
    rows.insert("marks_or_clips".into(), json!(marks));
    // the whole-line eraser
    s.tool = Tool::Eraser;
    s.tooling.line_erase = krayumi_native::shell::engine::tools::lines_tool::LineErase::Whole;
    rows.insert(
        "erase_whole".into(),
        one_step(&mut e, &mut s, l, |e, s| {
            e.down(s, 250.0, 10.0, 1.0, (0.0, 0.0), 0);
            for i in 1..=30 {
                e.moved(250.0, 10.0 + i as f32 * 9.0, 1.0, (0.0, 0.0), i * 8);
            }
            e.up();
        }),
    );
    let v = Value::Object(rows);
    save_json("b7-line-edits.json", &v);
    let bad: Vec<&String> = v
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, r)| r.get("pass") == Some(&json!(false)))
        .map(|(k, _)| k)
        .collect();
    assert!(bad.is_empty(), "{bad:?}");
}

/// Palette edits are steps of the undo (the timeline's), one each.
#[test]
fn palette_edits_undo_one_step_each() {
    let (mut e, mut s) = sheet_engine(400, 300);
    krayumi_native::shell::palettes::show(&mut s);
    let snap = |s: &State| format!("{:?}", s.palettes);
    let mut rows = serde_json::Map::new();
    for (k, name) in [
        "Palette: add",
        "Palette: add",
        "Palette: rename 0 Skin",
        "Palette: set 0",
        "Palette: remove 0",
        "Palette: new Hero",
        "Palette: rename-palette Villain",
        "Palette: delete",
    ]
    .into_iter()
    .enumerate()
    {
        settle(&mut e, &mut s, 5);
        // (a colour of its own each time: a colour the palette has already isn't added
        // twice, #1118)
        s.colour = [0.3 + 0.05 * k as f32, 0.5, 0.7, 1.0];
        let before = snap(&s);
        e.apply(&mut s, &Action::Other(name.into()));
        settle(&mut e, &mut s, 5);
        let after = snap(&s);
        e.apply(&mut s, &Action::Undo);
        settle(&mut e, &mut s, 5);
        let undone = snap(&s) == before;
        if !undone {
            eprintln!(
                "UNDO MISMATCH {name}: before {before}\n after {after}\n undone {}",
                snap(&s)
            );
        }
        e.apply(&mut s, &Action::Redo);
        settle(&mut e, &mut s, 5);
        let redone = snap(&s) == after;
        let key = if rows.contains_key(name) {
            format!("{name} (again)")
        } else {
            name.to_string()
        };
        rows.insert(
            key,
            json!({"changed": before != after, "undo": undone, "redo": redone}),
        );
    }
    let v = Value::Object(rows);
    save_json("b7-palette-undo.json", &v);
    assert!(
        v.as_object()
            .unwrap()
            .values()
            .all(|r| r["changed"] == true && r["undo"] == true && r["redo"] == true),
        "{v}"
    );
}

fn zip_manifest(p: &std::path::Path) -> Value {
    let out = std::process::Command::new("unzip")
        .arg("-p")
        .arg(p)
        .arg("manifest.json")
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).unwrap_or(Value::Null)
}

fn open(e: &mut Engine, s: &mut State, p: &std::path::Path) {
    let id = s.doc_id;
    assert!(files::open_path(e, s, p));
    let t = Instant::now();
    while (s.doc_id == id || s.project.saving) && t.elapsed() < Duration::from_secs(120) {
        settle(e, s, 20);
    }
    settle(e, s, 200);
}

/// A text typed, kept (one step), moved by a drag (one step), opened again by a click; a
/// line layer edited; saved, opened again: the text's JSON as the current app's TextSpec,
/// the strokes and the pixels as they were. (Writes `b7-text-lines.ppstudio` for
/// `b7_studio.py`.)
#[test]
fn text_and_line_layers_save_and_open_again() {
    let (mut e, mut s, l) = line_layer(5);
    // an edit on the lines (moved): the file keeps the edited list
    s.tool = Tool::Lines;
    drag(&mut e, &mut s, (40.0, 30.0), (60.0, 40.0), 10);
    settle(&mut e, &mut s, 10);
    let strokes = lines_tool::strokes_of(&mut e, l);
    let lpx = e.painter.layer_rgba(l);
    // a text
    s.tool = Tool::Text;
    let n0 = e.painter.layers().len();
    click(&mut e, &mut s, (60.0, 200.0));
    if let Some(t) = s.tooling.text.as_mut() {
        t.text = "Hello there,\nKrayumi".into();
        t.spec.bold = true;
        t.spec.rotate = 10.0;
        t.spec.letter_spacing = 2.0;
    }
    other(&mut e, &mut s, "Text: changed");
    other(&mut e, &mut s, "Text: commit");
    settle(&mut e, &mut s, 10);
    let text_layer = e
        .painter
        .layers()
        .iter()
        .find(|x| !x.props.text.is_empty())
        .map(|x| x.id)
        .unwrap_or(0);
    let made = e.painter.layers().len() == n0 + 1 && text_layer != 0;
    let json_before = e
        .painter
        .layers()
        .iter()
        .find(|x| x.id == text_layer)
        .map(|x| x.props.text.clone())
        .unwrap_or_default();
    let tpx = e.painter.layer_rgba(text_layer);
    // undo: the text layer goes in one step
    e.apply(&mut s, &Action::Undo);
    settle(&mut e, &mut s, 10);
    let undo_one = e.painter.layers().len() == n0;
    e.apply(&mut s, &Action::Redo);
    settle(&mut e, &mut s, 10);
    let redo_back = e.painter.layer_rgba(text_layer) == tpx;
    // a click on it opens it; a drag on it moves it
    click(&mut e, &mut s, (90.0, 215.0));
    let reopened = s.tooling.text.as_ref().map(|t| t.layer) == Some(text_layer);
    let x0 = s.tooling.text.as_ref().map(|t| t.spec.x).unwrap_or(0.0);
    drag(&mut e, &mut s, (90.0, 215.0), (120.0, 225.0), 8);
    let moved_by = s
        .tooling
        .text
        .as_ref()
        .map(|t| t.spec.x - x0)
        .unwrap_or(0.0);
    other(&mut e, &mut s, "Text: commit");
    settle(&mut e, &mut s, 10);
    let json_moved = e
        .painter
        .layers()
        .iter()
        .find(|x| x.id == text_layer)
        .map(|x| x.props.text.clone())
        .unwrap_or_default();
    let tpx = e.painter.layer_rgba(text_layer);
    // saved, opened again
    let p = out_dir().join("b7-text-lines.ppstudio");
    let _ = std::fs::remove_file(&p);
    assert!(files::save_to(&mut e, &mut s, &p));
    files::wait_for_save(&mut e, &mut s);
    settle(&mut e, &mut s, 50);
    let m = zip_manifest(&p);
    let (mut e2, mut s2) = sheet_engine(400, 300);
    open(&mut e2, &mut s2, &p);
    let l2 = e2
        .painter
        .layers()
        .iter()
        .find(|x| x.props.lines)
        .map(|x| x.id)
        .unwrap_or(0);
    let strokes2 = if l2 != 0 {
        lines_tool::strokes_of(&mut e2, l2)
    } else {
        Vec::new()
    };
    let t2 = e2
        .painter
        .layers()
        .iter()
        .find(|x| !x.props.text.is_empty())
        .map(|x| (x.id, x.props.text.clone()));
    let tpx2 = t2.as_ref().map(|t| e2.painter.layer_rgba(t.0));
    let text_json: Value = serde_json::from_str(&json_moved).unwrap_or(Value::Null);
    // (in the order written: serde_json's map sorts its keys)
    let mut keys: Vec<(usize, String)> = text_json
        .as_object()
        .map(|o| {
            o.keys()
                .map(|k| {
                    (
                        json_moved.find(&format!("\"{k}\":")).unwrap_or(0),
                        k.clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    keys.sort();
    let keys: Vec<String> = keys.into_iter().map(|k| k.1).collect();
    let want_keys = [
        "text",
        "font",
        "size",
        "color",
        "bold",
        "italic",
        "align",
        "lineHeight",
        "letterSpacing",
        "x",
        "y",
        "width",
        "rotate",
    ];
    let diffs: Vec<Value> = strokes.iter().zip(&strokes2).filter(|(a, b)| a != b).take(2).map(|(a, b)| json!({
        "id": [a.id.clone(), b.id.clone()], "n": [a.pts.len(), b.pts.len()], "size": [a.size, b.size], "radius": [a.radius, b.radius],
        "opacity": [a.opacity, b.opacity], "seed": [a.seed, b.seed], "color": [a.color.clone(), b.color.clone()],
        "pts_differ": a.pts.iter().zip(&b.pts).filter(|(x, y)| x != y).count()})).collect();
    let lpx2 = if l2 != 0 {
        e2.painter.layer_rgba(l2)
    } else {
        Vec::new()
    };
    let v = json!({
        "stroke_counts": [strokes.len(), strokes2.len()], "stroke_diffs": diffs,
        "line_px_max_channel_diff": lpx.iter().zip(&lpx2).map(|(a, b)| a.abs_diff(*b)).max(),
        "line_px_alpha_diff_max": lpx.chunks(4).zip(lpx2.chunks(4)).map(|(a, b)| a[3].abs_diff(b[3])).max(),
        "line_px_differ": lpx.chunks(4).zip(lpx2.chunks(4)).filter(|(a, b)| a != b).count(),
        "text_layer_made": made, "undo_takes_it": undo_one, "redo_back": redo_back,
        "reopened_by_click": reopened, "moved_x_by": moved_by,
        "json_before": json_before, "json_after_move": json_moved,
        "keys_as_current_app": keys == want_keys,
        "manifest_text_layers": m["layers"].as_array().map(|ls| ls.iter().filter(|x| x.get("text").is_some()).map(|x| x["text"].clone()).collect::<Vec<_>>()),
        "lines_layers": m["layers"].as_array().map(|ls| ls.iter().filter(|x| x["lines"] == true).count()),
        "reopened": {"strokes_same": strokes2 == strokes, "line_px_same": l2 != 0 && e2.painter.layer_rgba(l2) == lpx,
            "text_same": t2.as_ref().map(|t| t.1 == json_moved), "text_px_same": tpx2.as_ref().map(|p| *p == tpx)},
    });
    save_json("b7-text-lines-roundtrip.json", &v);
    assert!(
        made && undo_one && redo_back && reopened && moved_by > 20.0 && keys == want_keys,
        "{v}"
    );
    // (the strokes as kept: their size written as an f32, read back as the f64 nearest; the
    // pixels as saved: straight colour rounded where the paint is faint, alpha exact)
    let same_strokes = strokes.len() == strokes2.len()
        && strokes.iter().zip(&strokes2).all(|(a, b)| {
            a.pts == b.pts && a.id == b.id && a.seed == b.seed && (a.size - b.size).abs() < 1e-6
        });
    assert!(
        same_strokes && v["reopened"]["text_same"] == true && v["line_px_alpha_diff_max"] == 0,
        "{v}"
    );
}

fn open_4k() -> Option<(Engine, State)> {
    let fix = std::env::var_os("PP_B6_4K").map(PathBuf::from)?;
    init();
    let mut s = State::demo();
    s.workspace = Workspace::Draw;
    s.onion = false;
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    settle(&mut e, &mut s, 50);
    open(&mut e, &mut s, &fix);
    assert_eq!((e.painter.width(), e.painter.height()), (3840, 2160));
    s.view.zoom = 0.3;
    Some((e, s))
}

/// Carrying a fill through 12 line drawings at 1080p (and 4K): how long the window's thread
/// is held (the whole carry runs in the fill's press: one call).
#[test]
#[ignore = "timing: release, alone"]
fn carry_fill_timing() {
    let mut rows = serde_json::Map::new();
    for (w, h) in [(1920u32, 1080u32), (3840, 2160)] {
        let (mut e, mut s) = sheet_engine(w, h);
        let ink = s.sheet.tracks[0].layer;
        colour::activate(&mut e, &mut s, ink);
        let k = w as f32 / 1920.0;
        // 12 drawings of 2 frames each: a ring moving right
        let ti = s.sheet.tracks.iter().position(|t| t.layer == ink).unwrap();
        for d in 0..12u32 {
            if d > 0 {
                e.apply(&mut s, &Action::GoToFrame(d * 2));
                settle(&mut e, &mut s, 5);
            }
            let x = (300.0 + d as f32 * 20.0) * k;
            ring(&mut e, &mut s, [x, 300.0 * k, x + 600.0 * k, 800.0 * k]);
            settle(&mut e, &mut s, 5);
        }
        let cels = s.sheet.tracks[ti].cels.len();
        e.apply(&mut s, &Action::GoToFrame(0));
        settle(&mut e, &mut s, 20);
        e.apply(&mut s, &Action::NewLayer);
        settle(&mut e, &mut s, 10);
        s.tool = Tool::Fill;
        s.tooling.fill_ref = ink;
        s.tooling.fill_across = true;
        let t0 = Instant::now();
        e.pointer(&mut s, Phase::Down, at(600.0 * k, 550.0 * k));
        let press = t0.elapsed().as_secs_f64() * 1e3;
        e.pointer(&mut s, Phase::Up, at(600.0 * k, 550.0 * k));
        let t1 = Instant::now();
        settle(&mut e, &mut s, 0);
        let after = t1.elapsed().as_secs_f64() * 1e3;
        let t2 = Instant::now();
        e.apply(&mut s, &Action::Undo);
        let undo = t2.elapsed().as_secs_f64() * 1e3;
        rows.insert(
            format!("{w}x{h}"),
            json!({"line_cels": cels, "note": s.project.note, "press_ms_window_blocked": press,
            "next_tick_ms": after, "per_drawing_ms": press / 12.0, "undo_ms": undo}),
        );
    }
    rows.insert("load".into(), json!(load()));
    save_json("b7-carry-timing.json", &Value::Object(rows));
}

/// Typing a 200-character text at 4K (the 20-layer fixture): each key's engine work and the
/// picture after it.
#[test]
#[ignore = "4K: PP_B6_4K"]
fn text_typing_at_4k() {
    let Some((mut e, mut s)) = open_4k() else {
        return;
    };
    s.tool = Tool::Text;
    s.tooling.text_style.size = 96.0;
    click(&mut e, &mut s, (400.0, 400.0));
    let mut ms = Vec::new();
    let mut pic = Vec::new();
    let words = "The quick brown fox jumps over the lazy dog, again and again. ";
    let typed: String = words.chars().cycle().take(200).collect();
    for (i, c) in typed.chars().enumerate() {
        if let Some(t) = s.tooling.text.as_mut() {
            t.text.push(c);
            // (a wrap width set at 100 chars: the box wraps)
            if i == 100 {
                t.spec.width = 2400.0;
            }
        }
        let t0 = Instant::now();
        e.apply(&mut s, &Action::Other("Text: changed".into()));
        let t1 = Instant::now();
        let _ = e.picture(&s);
        e.tick(&mut s, Instant::now());
        ms.push(t1.duration_since(t0).as_secs_f64() * 1e3);
        pic.push(t1.elapsed().as_secs_f64() * 1e3);
    }
    let last10: Vec<f64> = ms[190..].to_vec();
    let t0 = Instant::now();
    other(&mut e, &mut s, "Text: commit");
    let commit = t0.elapsed().as_secs_f64() * 1e3;
    let v = json!({"key_engine_ms": stats(&mut ms), "last10_ms": last10, "picture_after_ms": stats(&mut pic), "commit_ms": commit, "load": load()});
    save_json("b7-text-4k.json", &v);
}

/// ColorDrop at 1080p: the drop, then the Spread slider moved 20 times (each refills).
#[test]
#[ignore = "timing"]
fn colour_drop_spread_timing() {
    let mut rows = serde_json::Map::new();
    for (w, h) in [(1920u32, 1080u32), (3840, 2160)] {
        let (mut e, mut s) = sheet_engine(w, h);
        let k = w as f32 / 1920.0;
        ring(
            &mut e,
            &mut s,
            [300.0 * k, 300.0 * k, 1500.0 * k, 900.0 * k],
        );
        e.apply(&mut s, &Action::NewLayer);
        settle(&mut e, &mut s, 10);
        let t0 = Instant::now();
        other(
            &mut e,
            &mut s,
            &format!("Colour drop: 1 0 0 1 {} {}", 900.0 * k, 600.0 * k),
        );
        let drop = t0.elapsed().as_secs_f64() * 1e3;
        let mut ms = Vec::new();
        for i in 0..20 {
            let t = Instant::now();
            other(
                &mut e,
                &mut s,
                &format!("Colour drop: spread {}", 0.02 + i as f32 * 0.02),
            );
            ms.push(t.elapsed().as_secs_f64() * 1e3);
        }
        let t = Instant::now();
        e.apply(&mut s, &Action::Undo);
        settle(&mut e, &mut s, 0);
        let undo = t.elapsed().as_secs_f64() * 1e3;
        let col = e.painter.active_layer();
        rows.insert(
            format!("{w}x{h}"),
            json!({"drop_ms": drop, "spread_ms": stats(&mut ms), "undo_ms": undo,
            "one_undo_clears": alpha(&e, col, (900.0 * k) as u32, (600.0 * k) as u32) == 0}),
        );
    }
    rows.insert("load".into(), json!(load()));
    save_json("b7-colour-drop.json", &Value::Object(rows));
}

/// 2,000 strokes at 1080p (spread over the page, 40 points each), all picked, dragged for
/// 120 moves: each move, the release; also written as `b7-window-lines2000.ppstudio`.
#[test]
#[ignore = "timing"]
fn lines_2000_drag_at_1080p() {
    let (mut e, mut s) = sheet_engine(1920, 1080);
    s.workspace = Workspace::Draw;
    e.apply(&mut s, &Action::NewLayer);
    let l = e.painter.active_layer();
    assert!(e.painter.set_lines_silent(l, true));
    settle(&mut e, &mut s, 10);
    let mut list = Vec::new();
    for k in 0..2000u32 {
        let (x, y) = ((k % 50) as f32 * 37.0 + 30.0, (k / 50) as f32 * 25.0 + 30.0);
        let mut st = lines::new_stroke(
            format!("q{k}"),
            "deevad-liner",
            [20, 20, 20],
            1.0,
            1.0,
            4.0,
            k,
        );
        for i in 0..40 {
            st.pts.extend([
                x + i as f32 * 0.8,
                y + ((i as f32) * 0.4).sin() * 6.0,
                0.8,
                0.0,
                0.0,
                0.008,
            ]);
        }
        list.push(st);
    }
    let t = Instant::now();
    assert!(lines_tool::edit(&mut e, l, list.clone()));
    let first_draw = t.elapsed().as_secs_f64() * 1e3;
    settle(&mut e, &mut s, 30);
    let mut runs = Vec::new();
    for run in 0..3 {
        s.tool = Tool::Lines;
        s.tooling.line_sel = Some(lines_tool::LineSel {
            layer: l,
            drawing: e.painter.layer_drawing(l),
            ids: list.iter().map(|x| x.id.clone()).collect(),
        });
        settle(&mut e, &mut s, 5);
        let t0 = Instant::now();
        e.pointer(&mut s, Phase::Down, at(960.0, 540.0));
        let press = t0.elapsed().as_secs_f64() * 1e3;
        let mut ms = Vec::new();
        let mut pic = Vec::new();
        for i in 1..=120 {
            let t1 = Instant::now();
            e.pointer(
                &mut s,
                Phase::Move,
                Sample {
                    ms: i * 6,
                    ..at(960.0 + i as f32, 540.0 + i as f32 * 0.5)
                },
            );
            ms.push(t1.elapsed().as_secs_f64() * 1e3);
            let t2 = Instant::now();
            let _ = e.picture(&s);
            pic.push(t2.elapsed().as_secs_f64() * 1e3);
        }
        let t3 = Instant::now();
        e.pointer(&mut s, Phase::Up, at(1080.0, 600.0));
        let up = t3.elapsed().as_secs_f64() * 1e3;
        let t4 = Instant::now();
        let _ = e.picture(&s);
        let up_pic = t4.elapsed().as_secs_f64() * 1e3;
        runs.push(json!({"run": run, "press_ms": press, "move_ms": stats(&mut ms), "picture_ms": stats(&mut pic), "release_ms": up, "release_picture_ms": up_pic, "done_after_release_ms": up + up_pic}));
        settle(&mut e, &mut s, 30);
    }
    let moved = lines_tool::strokes_of(&mut e, l)[0].pts[0];
    let p = out_dir().join("b7-window-lines2000.ppstudio");
    let _ = std::fs::remove_file(&p);
    s.tooling.line_sel = None;
    assert!(files::save_to(&mut e, &mut s, &p));
    files::wait_for_save(&mut e, &mut s);
    settle(&mut e, &mut s, 50);
    let v = json!({"first_draw_ms": first_draw, "runs": runs, "first_stroke_x_after": moved, "load": load()});
    save_json("b7-lines2000.json", &v);
}

/// A 1080p project with a line layer active, for pen to screen with the Brush on it.
#[test]
#[ignore = "for the window"]
fn project_line_layer_for_the_window() {
    let (mut e, mut s) = sheet_engine(1920, 1080);
    s.workspace = Workspace::Draw;
    e.apply(&mut s, &Action::NewLayer);
    let l = e.painter.active_layer();
    assert!(e.painter.set_lines_silent(l, true));
    s.colour = [0.1, 0.1, 0.1, 1.0];
    for k in 0..30 {
        let y = 100.0 + k as f32 * 30.0;
        stroke(
            &mut e,
            &mut s,
            &line((100.0, y), (1800.0, y + 20.0), 60),
            6.0,
        );
    }
    settle(&mut e, &mut s, 20);
    let p = out_dir().join("b7-window-linelayer.ppstudio");
    let _ = std::fs::remove_file(&p);
    assert!(files::save_to(&mut e, &mut s, &p));
    files::wait_for_save(&mut e, &mut s);
    settle(&mut e, &mut s, 50);
    let m = zip_manifest(&p);
    eprintln!(
        "active {} lines {:?}",
        m["activeLayer"],
        m["layers"].as_array().map(|ls| ls
            .iter()
            .map(|x| (x["name"].clone(), x["lines"].clone()))
            .collect::<Vec<_>>())
    );
}
