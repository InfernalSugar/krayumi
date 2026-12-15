//! QA for Phase 7 batch 6 through the engine as the window drives it (`Engine::pointer`,
//! `Engine::apply`): each new tool's edit is one undo step and one redo step, pixel for pixel
//! (smudge, clone, gradient, the pen stroked and filled, liquify, distort, warp, Adjust
//! applied; Adjust cancelled puts the layer back exactly); Escape after a paste puts it down
//! where it was pasted; guides and drawing assist saved and opened again (and a save for the
//! current app, `tools/native-qa/b6_studio.py`); strokes held by the ruler, assist and radial
//! symmetry; and the timings: a stroke's engine work per move with guides, smudge and clone,
//! and at 4K with 20 layers (`PP_B6_4K`) the selection operations, Liquify per move, a
//! Distort / Warp drag per move with the GPU picture, and the Adjust panel's previews (their
//! latency, and the longest the window's thread is held while one is worked out).
//!
//! ```sh
//! PP_QA_OUT=target/b6qa/out PP_B6_4K=…/layers20-4k.ppstudio \
//!   env -u DISPLAY -u WAYLAND_DISPLAY dbus-run-session -- \
//!   cargo test --release -p krayumi-native --test b6_engine_qa -- --include-ignored --test-threads 1
//! ```
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use krayumi_native::shell::engine::adjust::{self, AdjustUi};
use krayumi_native::shell::engine::tools::guides;
use krayumi_native::shell::engine::{Engine, Phase, Sample, files};
use krayumi_native::shell::view::MoveShape;
use krayumi_native::state::{Action, State, Tool, Workspace};
use serde_json::{Value, json};

fn out_dir() -> PathBuf {
    let d = std::env::var_os("PP_QA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("pp-b6-qa-{}", std::process::id())));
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

/// A drag through the engine's pointer, `n` moves, 8 ms apart; each move's time (ms).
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

fn layer(e: &Engine) -> Vec<u8> {
    e.painter.layer_rgba(e.painter.active_layer())
}

/// Every layer's pixels (the picture as kept).
fn all_layers(e: &Engine) -> Vec<(u32, Vec<u8>)> {
    e.painter
        .layers()
        .iter()
        .map(|l| (l.id, e.painter.layer_rgba(l.id)))
        .collect()
}

fn differ(a: &[u8], b: &[u8]) -> usize {
    a.chunks(4).zip(b.chunks(4)).filter(|(p, q)| p != q).count()
}

/// A solid block painted with the Liner.
fn block(e: &mut Engine, s: &mut State, r: [f32; 4], colour: [f32; 4]) {
    let (tool, c) = (s.tool, s.colour);
    s.tool = Tool::Brush;
    s.colour = colour;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(10.0);
    let mut y = r[1] + 4.0;
    while y < r[3] - 3.0 {
        e.down(s, r[0] + 4.0, y, 1.0, (0.0, 0.0), 0);
        let mut x = r[0] + 4.0;
        let mut ms = 0;
        while x < r[2] - 4.0 {
            x += 4.0;
            ms += 8;
            e.moved(x.min(r[2] - 4.0), y, 1.0, (0.0, 0.0), ms);
        }
        e.up();
        y += 4.0;
    }
    e.painter.flush();
    s.tool = tool;
    s.colour = c;
}

fn small() -> (Engine, State) {
    init();
    let mut s = State::demo();
    s.workspace = Workspace::Draw;
    s.onion = false;
    let mut e = Engine::new(400, 300);
    settle(&mut e, &mut s, 20);
    // (the guides already this document's: as the window has them after its first frame)
    s.tooling.guides_for = (400, 300);
    (e, s)
}

/// An edit made by `edit`: one undo puts every layer back, one redo brings it back, pixel
/// for pixel. The pixels changed, the undo and redo results.
fn one_step(e: &mut Engine, s: &mut State, edit: impl FnOnce(&mut Engine, &mut State)) -> Value {
    let before = all_layers(e);
    edit(e, s);
    settle(e, s, 10);
    let after = all_layers(e);
    let changed: usize = before
        .iter()
        .zip(&after)
        .map(|(a, b)| if a.0 == b.0 { differ(&a.1, &b.1) } else { 1 })
        .sum::<usize>()
        + before.len().abs_diff(after.len());
    e.apply(s, &Action::Undo);
    settle(e, s, 10);
    let undone = all_layers(e);
    e.apply(s, &Action::Redo);
    settle(e, s, 10);
    let redone = all_layers(e);
    let undo_ok = undone == before;
    let redo_ok = redone == after;
    json!({"changed_px": changed, "undo_restores": undo_ok, "redo_restores": redo_ok,
        "pass": changed > 0 && undo_ok && redo_ok})
}

#[test]
fn every_new_edit_is_one_undo_and_one_redo_step() {
    let mut rows = serde_json::Map::new();
    let base = |e: &mut Engine, s: &mut State| {
        block(e, s, [100.0, 100.0, 160.0, 160.0], [0.9, 0.1, 0.1, 1.0]);
        block(e, s, [160.0, 100.0, 220.0, 160.0], [0.1, 0.2, 0.9, 1.0]);
    };
    // smudge
    let (mut e, mut s) = small();
    base(&mut e, &mut s);
    rows.insert(
        "smudge".into(),
        one_step(&mut e, &mut s, |e, s| {
            s.tool = Tool::Smudge;
            s.set_brush_px(20.0);
            drag(e, s, (120.0, 130.0), (200.0, 130.0), 40);
        }),
    );
    // clone: Alt+click the source, a stroke elsewhere
    let (mut e, mut s) = small();
    base(&mut e, &mut s);
    s.tool = Tool::Clone;
    s.tooling.alt = true;
    click(&mut e, &mut s, (130.0, 130.0));
    s.tooling.alt = false;
    let src = s.tooling.clone_from;
    rows.insert(
        "clone".into(),
        one_step(&mut e, &mut s, |e, s| {
            s.set_brush_px(20.0);
            drag(e, s, (300.0, 230.0), (340.0, 230.0), 20);
        }),
    );
    rows["clone"]["source_set_by_alt_click"] = json!(src);
    // clone heal / all layers on
    let (mut e, mut s) = small();
    base(&mut e, &mut s);
    s.tool = Tool::Clone;
    s.tooling.clone_heal = true;
    s.tooling.clone_all_layers = true;
    s.tooling.alt = true;
    click(&mut e, &mut s, (130.0, 130.0));
    s.tooling.alt = false;
    rows.insert(
        "clone_heal_all_layers".into(),
        one_step(&mut e, &mut s, |e, s| {
            s.set_brush_px(20.0);
            drag(e, s, (300.0, 230.0), (340.0, 230.0), 20);
        }),
    );
    // gradient (linear, radial to a colour)
    for (tag, radial) in [("gradient_linear", false), ("gradient_radial_colour", true)] {
        let (mut e, mut s) = small();
        rows.insert(
            tag.into(),
            one_step(&mut e, &mut s, |e, s| {
                s.tool = Tool::Gradient;
                s.tooling.gradient_shape = if radial {
                    brush::gradient::Shape::Radial
                } else {
                    brush::gradient::Shape::Linear
                };
                if radial {
                    s.tooling.gradient_end = Some([0.1, 0.8, 0.2]);
                }
                drag(e, s, (50.0, 50.0), (300.0, 200.0), 10);
            }),
        );
    }
    // the pen: a triangle stroked, then filled
    for (tag, act) in [("pen_stroke", "Pen: stroke"), ("pen_fill", "Pen: fill")] {
        let (mut e, mut s) = small();
        s.tool = Tool::Pen;
        click(&mut e, &mut s, (100.0, 100.0));
        click(&mut e, &mut s, (300.0, 100.0));
        click(&mut e, &mut s, (200.0, 250.0));
        click(&mut e, &mut s, (100.0, 100.0));
        let closed = s.tooling.pen.closed;
        let known = e.apply(&mut s, &Action::Other("Pen: noop-check".into()));
        rows.insert(
            tag.into(),
            one_step(&mut e, &mut s, |e, s| {
                other(e, s, act);
            }),
        );
        rows[tag]["closed_by_first_point"] = json!(closed);
        rows[tag]["unknown_action_ignored"] = json!(!known);
    }
    // liquify
    let (mut e, mut s) = small();
    base(&mut e, &mut s);
    rows.insert(
        "liquify".into(),
        one_step(&mut e, &mut s, |e, s| {
            s.tool = Tool::Liquify;
            s.tooling.liquify_size = 30.0;
            drag(e, s, (130.0, 130.0), (190.0, 130.0), 20);
        }),
    );
    // distort (Ctrl+drag a corner) and warp (a grid point dragged)
    let (mut e, mut s) = small();
    base(&mut e, &mut s);
    rows.insert(
        "distort_ctrl_corner".into(),
        one_step(&mut e, &mut s, |e, s| {
            s.tool = Tool::Select;
            drag(e, s, (90.0, 90.0), (230.0, 170.0), 4);
            s.tool = Tool::Transform;
            other(e, s, "Transform");
            let c = s.tooling.transform.expect("a box").corners()[1];
            s.tooling.ctrl = true;
            drag(e, s, c, (c.0 + 30.0, c.1 - 30.0), 10);
            s.tooling.ctrl = false;
            let shape = s.tooling.transform.map(|b| b.shape);
            assert!(
                matches!(shape, Some(MoveShape::Distort(_))),
                "Ctrl+drag a corner distorts: {shape:?}"
            );
            other(e, s, "Transform: commit");
        }),
    );
    let (mut e, mut s) = small();
    base(&mut e, &mut s);
    rows.insert(
        "warp_point".into(),
        one_step(&mut e, &mut s, |e, s| {
            s.tool = Tool::Select;
            drag(e, s, (90.0, 90.0), (240.0, 180.0), 4);
            s.tool = Tool::Transform;
            other(e, s, "Transform");
            other(e, s, "Transform: warp");
            // the grid point a third across and down
            let Some(MoveShape::Warp(g)) = s.tooling.transform.map(|b| b.shape) else {
                panic!("warp")
            };
            let p = g[5];
            drag(e, s, p, (p.0 + 10.0, p.1 + 20.0), 10);
            let shape = s.tooling.transform.map(|b| b.shape);
            assert!(matches!(shape, Some(MoveShape::Warp(_))), "{shape:?}");
            other(e, s, "Transform: commit");
        }),
    );
    // Adjust: applied (one step); cancelled (the layer exactly as it was)
    for kind in 0..adjust::KINDS.len() {
        let (mut e, mut s) = small();
        base(&mut e, &mut s);
        let tag = format!("adjust_apply_{}", adjust::KINDS[kind].replace(' ', "_"));
        rows.insert(
            tag,
            one_step(&mut e, &mut s, |e, s| {
                other(e, s, adjust::OPEN);
                let ui = s.adjust.as_mut().expect("the panel opened");
                set_kind(ui, kind, 0);
                adjust_wait(e, s);
                other(e, s, adjust::APPLY);
            }),
        );
    }
    let (mut e, mut s) = small();
    base(&mut e, &mut s);
    let before = all_layers(&e);
    other(&mut e, &mut s, adjust::OPEN);
    set_kind(s.adjust.as_mut().unwrap(), 0, 0);
    adjust_wait(&mut e, &mut s);
    let previewed = differ(&before[1].1, &all_layers(&e)[1].1)
        + before
            .iter()
            .zip(all_layers(&e))
            .map(|(a, b)| differ(&a.1, &b.1))
            .sum::<usize>();
    other(&mut e, &mut s, adjust::CANCEL);
    settle(&mut e, &mut s, 10);
    let cancel_ok = all_layers(&e) == before;
    // (nothing to undo from the cancelled panel: the undo takes the block before it)
    rows.insert(
        "adjust_cancel".into(),
        json!({"previewed_px": previewed, "restores_exactly": cancel_ok, "pass": previewed > 0 && cancel_ok}),
    );
    let v = Value::Object(rows);
    save_json("b6-undo.json", &v);
    let bad: Vec<&String> = v
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, r)| r["pass"] != true)
        .map(|(k, _)| k)
        .collect();
    assert!(bad.is_empty(), "not one step: {bad:?}");
}

/// The Adjust panel's settings for a kind (variant `k` for kinds with several: which filter).
fn set_kind(ui: &mut AdjustUi, kind: usize, k: usize) {
    ui.kind = kind;
    match kind {
        0 => {
            ui.hue = 40.0;
            ui.saturation = 0.3;
            ui.blur = if k == 1 { 8.0 } else { 0.0 };
        }
        1 => ui.curves[0] = vec![(0.0, 0.0), (0.4, 0.7), (1.0, 1.0)],
        2 => ui.levels = [0.1, 0.9, 1.4, 0.0, 1.0],
        3 => ui.map = Some(1),
        adjust::BALANCE => ui.balance[0] = [0.4, 0.0, -0.3],
        _ => {
            ui.filter = k;
            ui.fa = adjust::filter_info(adjust::FILTERS[k].0).1;
        }
    }
}

/// Ticks until the panel's preview is worked out and shown.
fn adjust_wait(e: &mut Engine, s: &mut State) -> (f64, f64) {
    let t = Instant::now();
    let mut longest = 0.0f64;
    // (a first tick sends the work off)
    loop {
        let t0 = Instant::now();
        e.tick(s, Instant::now());
        longest = longest.max(t0.elapsed().as_secs_f64() * 1e3);
        if !adjust::busy(e) && t.elapsed() > Duration::from_millis(5) {
            e.tick(s, Instant::now());
            if !adjust::busy(e) {
                break;
            }
        }
        if t.elapsed() > Duration::from_secs(60) {
            panic!("the preview never came");
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    e.painter.flush();
    (t.elapsed().as_secs_f64() * 1e3, longest)
}

#[test]
fn escape_after_a_paste_puts_it_down_where_pasted() {
    let (mut e, mut s) = small();
    block(
        &mut e,
        &mut s,
        [40.0, 40.0, 100.0, 80.0],
        [0.9, 0.1, 0.1, 1.0],
    );
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (30.0, 30.0), (110.0, 90.0), 4);
    other(&mut e, &mut s, "Copy");
    let n = e.painter.layers().len();
    other(&mut e, &mut s, "Paste");
    let pasted = e.painter.active_layer();
    // moved meanwhile, then Escape
    drag(&mut e, &mut s, (70.0, 60.0), (250.0, 200.0), 8);
    other(&mut e, &mut s, "Escape");
    settle(&mut e, &mut s, 10);
    let l = e.painter.layer_rgba(pasted);
    let w = e.painter.width() as usize;
    let a = |x: usize, y: usize| l[(y * w + x) * 4 + 3];
    let res = json!({
        "layers_added": e.painter.layers().len() - n,
        "name": e.painter.layers().iter().find(|x| x.id == pasted).map(|x| x.props.name.clone()),
        "ink_where_pasted": a(70, 60),
        "ink_where_dragged": a(250, 200),
        "transform_gone": s.tooling.transform.is_none(),
    });
    save_json("b6-paste-escape.json", &res);
    assert_eq!(res["layers_added"], 1);
    assert_eq!(res["name"], "Pasted");
    assert!(a(70, 60) > 200 && a(250, 200) == 0, "{res}");
}

#[test]
fn guides_and_assist_are_saved_and_open_again() {
    let (mut e, mut s) = small();
    let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
    let mut g = guides::default_guides(w, h);
    g.grid.on = true;
    g.grid.kind = "isometric".into();
    g.grid.size = 37.0;
    g = guides::with_perspective(&g, 3, w, h);
    g.perspective.vps[2] = [123.5, 777.25];
    g.ruler.on = true;
    g.ruler.a = [12.0, 34.0];
    g.ruler.b = [356.0, 250.5];
    g.symmetry.mode = "radial".into();
    g.symmetry.n = 8.0;
    g.symmetry.c = [180.0, 120.0];
    g.composition.preset = "spiral".into();
    g.composition.flip_x = true;
    g.composition.offset = Some([0.1, -0.05]);
    g.composition.scale = Some(0.8);
    s.tooling.guides = g.clone();
    s.tooling.guides_for = (400, 300);
    let active = e.painter.active_layer();
    s.tooling.assist = vec![active];
    let path = out_dir().join("b6-guides.ppstudio");
    let _ = std::fs::remove_file(&path);
    assert!(files::save_to(&mut e, &mut s, &path));
    files::wait_for_save(&mut e, &mut s);
    settle(&mut e, &mut s, 50);
    // what's in the file
    let mut z = zip_manifest(&path);
    let extra = z["extra"].take();
    let saved_g = guides::read_guides(&extra["guides"]);
    // opened again
    let (mut e2, mut s2) = small();
    let id = s2.doc_id;
    assert!(files::open_path(&mut e2, &mut s2, &path));
    let t = Instant::now();
    while s2.doc_id == id && t.elapsed() < Duration::from_secs(60) {
        settle(&mut e2, &mut s2, 20);
    }
    settle(&mut e2, &mut s2, 50);
    let names = |e: &Engine, ids: &[u32]| -> Vec<String> {
        ids.iter()
            .filter_map(|i| e.painter.layers().iter().find(|l| l.id == *i))
            .map(|l| l.props.name.clone())
            .collect()
    };
    let res = json!({
        "file": path,
        "extra_guides": extra["guides"],
        "extra_assistLayers": extra["assistLayers"],
        "file_reads_back_the_same": saved_g.as_ref() == Some(&g),
        "opened_same": s2.tooling.guides == g,
        "assist_names": [names(&e, &s.tooling.assist), names(&e2, &s2.tooling.assist)],
    });
    save_json("b6-guides-roundtrip.json", &res);
    assert_eq!(res["file_reads_back_the_same"], true);
    assert_eq!(res["opened_same"], true, "{res}");
    assert_eq!(res["assist_names"][0], res["assist_names"][1]);
    assert!(!s2.tooling.assist.is_empty());
    // the current app's save (PP_B6_STUDIO_SAVED, from b6_studio.py) opened here
    if let Some(p) = std::env::var_os("PP_B6_STUDIO_SAVED") {
        let (mut e3, mut s3) = small();
        let id = s3.doc_id;
        assert!(files::open_path(&mut e3, &mut s3, Path::new(&p)));
        let t = Instant::now();
        while s3.doc_id == id && t.elapsed() < Duration::from_secs(60) {
            settle(&mut e3, &mut s3, 20);
        }
        settle(&mut e3, &mut s3, 50);
        let r = json!({"studio_saved": p.to_string_lossy(), "guides_same": s3.tooling.guides == g,
            "native_now": s3.tooling.guides, "assist_names": names(&e3, &s3.tooling.assist)});
        save_json("b6-guides-from-studio.json", &r);
        assert_eq!(r["guides_same"], true, "{r}");
        assert_eq!(r["assist_names"], res["assist_names"][0]);
    }
}

fn zip_manifest(path: &Path) -> Value {
    // (a .ppstudio is a zip: its manifest.json read with the system's unzip)
    let out = std::process::Command::new("unzip")
        .arg("-p")
        .arg(path)
        .arg("manifest.json")
        .output()
        .expect("unzip");
    serde_json::from_slice(&out.stdout).unwrap_or(Value::Null)
}

/// Strokes with guides: held to the ruler; with assist along a guide; radial symmetry's
/// copies. And each move's engine work.
#[test]
fn guided_strokes_and_their_cost() {
    let mut res = serde_json::Map::new();
    // (the rows where the stroke changed the layer)
    let painted_rows = |e: &Engine, before: &[u8]| -> Vec<u32> {
        let w = e.painter.width();
        let h = e.painter.height();
        let l = layer(e);
        (0..h)
            .filter(|y| {
                (0..w).any(|x| {
                    let i = ((y * w + x) * 4 + 3) as usize;
                    l[i].abs_diff(before[i]) > 100
                })
            })
            .collect()
    };
    // ruler: a wobbly stroke started on it stays on it
    let (mut e, mut s) = small();
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(4.0);
    let before = layer(&e);
    s.tooling.guides.ruler = guides::Ruler {
        on: true,
        a: [50.0, 150.0],
        b: [350.0, 150.0],
    };
    e.pointer(&mut s, Phase::Down, at(60.0, 152.0));
    for i in 1..=60 {
        let x = 60.0 + i as f32 * 4.0;
        let y = 150.0 + 15.0 * (i as f32 * 0.5).sin();
        e.pointer(
            &mut s,
            Phase::Move,
            Sample {
                ms: i * 8,
                ..at(x, y)
            },
        );
    }
    e.pointer(
        &mut s,
        Phase::Up,
        Sample {
            ms: 500,
            ..at(300.0, 150.0)
        },
    );
    e.painter.flush();
    let rows = painted_rows(&e, &before);
    res.insert("ruler_rows".into(), json!([rows.first(), rows.last()]));
    let ruler_ok =
        rows.first().is_some_and(|&a| a >= 145) && rows.last().is_some_and(|&b| b <= 155);
    // assist on a square grid: a nearly-flat stroke goes flat; its first points (before it
    // knew which way) — the current app holds them back and draws them along the line
    let (mut e, mut s) = small();
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(4.0);
    s.tooling.guides.grid.on = true;
    s.tooling.assist = vec![e.painter.active_layer()];
    let before = layer(&e);
    e.pointer(&mut s, Phase::Down, at(50.0, 100.0));
    for i in 1..=50 {
        e.pointer(
            &mut s,
            Phase::Move,
            Sample {
                ms: i * 8,
                ..at(50.0 + i as f32 * 5.0, 100.0 + i as f32 * 0.6)
            },
        );
    }
    e.pointer(
        &mut s,
        Phase::Up,
        Sample {
            ms: 420,
            ..at(300.0, 130.0)
        },
    );
    e.painter.flush();
    let rows = painted_rows(&e, &before);
    let l = layer(&e);
    let w = e.painter.width();
    let ink_at = |x: u32, y: u32| {
        let i = ((y * w + x) * 4 + 3) as usize;
        l[i].abs_diff(before[i])
    };
    res.insert(
        "assist_rows".into(),
        json!({"rows": [rows.first(), rows.last()], "ink_at_start": ink_at(51, 100), "ink_3px_in": ink_at(54, 100)}),
    );
    let assist_ok =
        rows.first().is_some_and(|&a| a >= 95) && rows.last().is_some_and(|&b| b <= 105);
    // radial symmetry, 8 copies about a moved centre: 8 blobs round it
    let (mut e, mut s) = small();
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(6.0);
    s.tooling.guides.symmetry = guides::Symmetry {
        mode: "radial".into(),
        n: 8.0,
        c: [180.0, 140.0],
        mirror: false,
        rotational: false,
        angle: 0.0,
    };
    assert!(e.apply(&mut s, &Action::Other("Symmetry: Radial".into())));
    let copies = |e: &Engine, before: &[u8], r: f32| -> u32 {
        let l = layer(e);
        let mut hits = 0;
        for k in 0..8 {
            let a = k as f32 / 8.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            let (x, y) = (180.0 + r * a.cos(), 140.0 + r * a.sin());
            let mut any = false;
            for dy in -4i32..=4 {
                for dx in -4i32..=4 {
                    let (px, py) = ((x as i32 + dx) as u32, (y as i32 + dy) as u32);
                    let i = ((py * w + px) * 4 + 3) as usize;
                    if l[i].abs_diff(before[i]) > 100 {
                        any = true;
                    }
                }
            }
            hits += any as u32;
        }
        hits
    };
    // a stroke (20 px, outward) and a tap
    let before = layer(&e);
    drag(&mut e, &mut s, (180.0, 85.0), (180.0, 65.0), 10);
    let hits = copies(&e, &before, 65.0);
    let before = layer(&e);
    click(&mut e, &mut s, (180.0, 100.0));
    settle(&mut e, &mut s, 10);
    e.painter.flush();
    let tap_hits = copies(&e, &before, 40.0);
    res.insert("radial_tap_copies_found".into(), json!(tap_hits));
    res.insert("radial_copies_found".into(), json!(hits));
    res.insert(
        "symmetry_state".into(),
        json!(format!("{:?}", s.tooling.symmetry())),
    );
    // cost: a stroke's engine work per move (1920×1080, the demo's layers), with the ruler,
    // assist and radial symmetry on; smudge; clone
    let cost = |tool: Tool, guided: bool, label: &str| -> Value {
        init();
        let mut s = State::demo();
        s.workspace = Workspace::Draw;
        s.onion = false;
        let mut e = Engine::new(1920, 1080);
        settle(&mut e, &mut s, 20);
        s.tooling.guides_for = (1920, 1080);
        block(
            &mut e,
            &mut s,
            [600.0, 400.0, 1300.0, 700.0],
            [0.7, 0.3, 0.2, 1.0],
        );
        s.tool = tool;
        s.set_brush_px(12.0);
        if guided {
            s.tooling.guides.ruler = guides::Ruler {
                on: true,
                a: [100.0, 540.0],
                b: [1800.0, 540.0],
            };
            s.tooling.guides.grid.on = true;
            s.tooling.guides.perspective = guides::Perspective {
                points: 2,
                vps: guides::vp_layout(2, 1920.0, 1080.0),
            };
            s.tooling.assist = vec![e.painter.active_layer()];
            s.tooling.guides.symmetry = guides::Symmetry {
                mode: "radial".into(),
                n: 8.0,
                c: [960.0, 540.0],
                mirror: false,
                rotational: false,
                angle: 0.0,
            };
            e.apply(&mut s, &Action::Other("Symmetry: Radial".into()));
        }
        if tool == Tool::Clone {
            s.tooling.alt = true;
            click(&mut e, &mut s, (900.0, 550.0));
            s.tooling.alt = false;
        }
        // each display frame (165 Hz, a pen at 500 Hz: 3 moves), the moves, the tick and
        // the picture shown, timed together
        let mut all = Vec::new();
        for k in 0..6 {
            let y = 450.0 + k as f32 * 40.0;
            let (from, to) = ((620.0, y), (1280.0, y + 60.0));
            e.pointer(&mut s, Phase::Down, at(from.0, from.1));
            let n = 330u32;
            let mut i = 1;
            while i <= n {
                let t0 = Instant::now();
                for _ in 0..3 {
                    let t = i.min(n) as f32 / n as f32;
                    e.pointer(
                        &mut s,
                        Phase::Move,
                        Sample {
                            ms: i * 2,
                            ..at(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t)
                        },
                    );
                    i += 1;
                }
                e.tick(&mut s, Instant::now());
                let _ = e.picture(&s);
                all.push(t0.elapsed().as_secs_f64() * 1e3);
            }
            e.pointer(&mut s, Phase::Up, at(to.0, to.1));
            settle(&mut e, &mut s, 5);
        }
        json!({"tool": label, "per_frame_ms": stats(&mut all), "frames_over_10ms": all.iter().filter(|v| **v > 10.06).count(), "load": load()})
    };
    res.insert(
        "cost_brush_guides".into(),
        cost(Tool::Brush, true, "brush+ruler/assist/radial"),
    );
    res.insert("cost_brush_plain".into(), cost(Tool::Brush, false, "brush"));
    res.insert("cost_smudge".into(), cost(Tool::Smudge, false, "smudge"));
    res.insert("cost_clone".into(), cost(Tool::Clone, false, "clone"));
    res.insert("ruler_ok".into(), json!(ruler_ok));
    res.insert("assist_ok".into(), json!(assist_ok));
    let v = Value::Object(res);
    save_json("b6-guided-strokes.json", &v);
    assert!(ruler_ok && assist_ok && hits == 8, "{v}");
}

/// The 4K, 20-layer fixture opened (None: PP_B6_4K not set).
fn open_4k() -> Option<(Engine, State)> {
    let fix = std::env::var_os("PP_B6_4K").map(PathBuf::from)?;
    init();
    let mut s = State::demo();
    s.workspace = Workspace::Draw;
    s.onion = false;
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    settle(&mut e, &mut s, 50);
    let id = s.doc_id;
    assert!(files::open_path(&mut e, &mut s, &fix));
    let t = Instant::now();
    while (s.doc_id == id || s.project.saving) && t.elapsed() < Duration::from_secs(120) {
        settle(&mut e, &mut s, 20);
    }
    settle(&mut e, &mut s, 300);
    assert_eq!((e.painter.width(), e.painter.height()), (3840, 2160));
    s.view.zoom = 0.3;
    Some((e, s))
}

/// The active layer picked as the window picks it (the state's, by name; the engine follows).
fn set_active(e: &mut Engine, s: &mut State, id: u32) {
    let name = e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == id)
        .map(|l| l.props.name.clone())
        .unwrap_or_default();
    if let Some(i) = s.layers.iter().position(|l| l.name == name) {
        s.active_layer = i;
    }
    e.painter.set_active_layer(id);
    settle(e, s, 30);
    assert_eq!(e.painter.active_layer(), id, "the active layer stays");
}

fn timed(f: impl FnOnce()) -> f64 {
    let t = Instant::now();
    f();
    (t.elapsed().as_secs_f64() * 1e3 * 100.0).round() / 100.0
}

#[test]
#[ignore = "4K timings: run alone with PP_B6_4K"]
fn selection_liquify_and_transform_at_4k() {
    let Some((mut e, mut s)) = open_4k() else {
        eprintln!("skipped: PP_B6_4K not set");
        return;
    };
    let gpu = krayumi_gpu::Gpu::new().ok();
    let mut res = serde_json::Map::new();
    res.insert("load_before".into(), json!(load()));
    // the layer with the most paint
    let busiest = e
        .painter
        .layers()
        .iter()
        .map(|l| l.id)
        .max_by_key(|&id| {
            e.painter
                .layer_rgba(id)
                .chunks(4)
                .filter(|p| p[3] > 0)
                .count()
        })
        .unwrap();
    set_active(&mut e, &mut s, busiest);
    let l = layer(&e);
    let w = 3840usize;
    let painted = l.chunks(4).position(|p| p[3] > 200).unwrap_or(0);
    let (px, py) = ((painted % w) as f32, (painted / w) as f32);
    let mut sel = serde_json::Map::new();
    s.tool = Tool::Wand;
    s.tooling.wand_all_layers = false;
    s.tooling.wand_contiguous = true;
    sel.insert(
        "wand_area".into(),
        json!(timed(|| click(&mut e, &mut s, (px, py)))),
    );
    s.tooling.wand_contiguous = false;
    sel.insert(
        "wand_colour_range".into(),
        json!(timed(|| click(&mut e, &mut s, (px, py)))),
    );
    s.tooling.wand_all_layers = true;
    sel.insert(
        "wand_all_layers".into(),
        json!(timed(|| click(&mut e, &mut s, (px, py)))),
    );
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (400.0, 300.0), (3400.0, 1900.0), 4);
    for a in [
        "Feather selection",
        "Grow selection",
        "Shrink selection",
        "Invert selection",
        "Select layer contents",
        "Select colour",
    ] {
        sel.insert(
            a.into(),
            json!(timed(|| {
                other(&mut e, &mut s, a);
            })),
        );
    }
    res.insert("selection_ms".into(), Value::Object(sel));
    other(&mut e, &mut s, "Deselect");
    // liquify per move
    s.tool = Tool::Liquify;
    s.tooling.liquify_size = 150.0;
    let mut lq = drag(
        &mut e,
        &mut s,
        (px, py.max(200.0)),
        (px + 600.0, py.max(200.0) + 200.0),
        120,
    );
    let lq_up = timed(|| e.painter.flush().map_or((), |_| ()));
    res.insert(
        "liquify".into(),
        json!({"per_move_ms": stats(&mut lq), "load": load(), "flush_ms": lq_up}),
    );
    e.apply(&mut s, &Action::Undo);
    // transform: everything lifted, Distort by Ctrl+dragging a corner; then Warp's grid point
    let mut comp = gpu.as_ref().and_then(|g| {
        krayumi_gpu::Compositor::new(g, 3840, 2160, brush::srgb_table(), 1024 << 20).ok()
    });
    let frame = |e: &mut Engine, s: &mut State, comp: &mut Option<krayumi_gpu::Compositor>| {
        e.tick(s, Instant::now());
        if let (Some(g), Some(c)) = (gpu.as_ref(), comp.as_mut()) {
            let _ = e.picture_gpu(s, g, c);
        } else {
            let _ = e.picture(s);
        }
    };
    let drag_frames = |e: &mut Engine,
                       s: &mut State,
                       comp: &mut Option<krayumi_gpu::Compositor>,
                       from: (f32, f32),
                       to: (f32, f32),
                       n: u32| {
        e.pointer(s, Phase::Down, at(from.0, from.1));
        let mut ms = Vec::new();
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let t0 = Instant::now();
            e.pointer(
                s,
                Phase::Move,
                Sample {
                    ms: i * 6,
                    ..at(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t)
                },
            );
            frame(e, s, comp);
            ms.push(t0.elapsed().as_secs_f64() * 1e3);
        }
        e.pointer(s, Phase::Up, at(to.0, to.1));
        ms
    };
    other(&mut e, &mut s, "Select all");
    s.tool = Tool::Transform;
    let lift = timed(|| {
        other(&mut e, &mut s, "Transform");
    });
    frame(&mut e, &mut s, &mut comp);
    let c = s.tooling.transform.expect("a box").corners()[1];
    s.tooling.ctrl = true;
    let mut d = drag_frames(
        &mut e,
        &mut s,
        &mut comp,
        c,
        (c.0 - 340.0, c.1 + 300.0),
        120,
    );
    s.tooling.ctrl = false;
    let distorted = matches!(
        s.tooling.transform.map(|b| b.shape),
        Some(MoveShape::Distort(_))
    );
    let d_commit = timed(|| {
        other(&mut e, &mut s, "Transform: commit");
    });
    let d_undo = timed(|| {
        e.apply(&mut s, &Action::Undo);
        e.painter.flush();
    });
    other(&mut e, &mut s, "Select all");
    other(&mut e, &mut s, "Transform");
    let w_enter = timed(|| {
        other(&mut e, &mut s, "Transform: warp");
    });
    let Some(MoveShape::Warp(g)) = s.tooling.transform.map(|b| b.shape) else {
        panic!("warp")
    };
    let mut wd = drag_frames(
        &mut e,
        &mut s,
        &mut comp,
        g[5],
        (g[5].0 + 220.0, g[5].1 + 180.0),
        120,
    );
    let warped = matches!(
        s.tooling.transform.map(|b| b.shape),
        Some(MoveShape::Warp(_))
    );
    let w_commit = timed(|| {
        other(&mut e, &mut s, "Transform: commit");
    });
    res.insert(
        "transform".into(),
        json!({"gpu": comp.is_some(), "lift_ms": lift,
            "distort": {"is_distort": distorted, "per_move_with_frame_ms": stats(&mut d), "commit_ms": d_commit, "undo_ms": d_undo},
            "warp": {"is_warp": warped, "enter_ms": w_enter, "per_move_with_frame_ms": stats(&mut wd), "commit_ms": w_commit},
            "load": load()}),
    );
    let v = Value::Object(res);
    save_json("b6-timings-4k.json", &v);
}

#[test]
#[ignore = "4K timings: run alone with PP_B6_4K"]
fn adjust_previews_at_4k() {
    let Some((mut e, mut s)) = open_4k() else {
        eprintln!("skipped: PP_B6_4K not set");
        return;
    };
    let busiest = e
        .painter
        .layers()
        .iter()
        .map(|l| l.id)
        .max_by_key(|&id| {
            e.painter
                .layer_rgba(id)
                .chunks(4)
                .filter(|p| p[3] > 0)
                .count()
        })
        .unwrap();
    set_active(&mut e, &mut s, busiest);
    // the window's picture is the GPU's (as it shows it)
    let gpu = krayumi_gpu::Gpu::new().ok();
    let mut comp = gpu.as_ref().and_then(|g| {
        krayumi_gpu::Compositor::new(g, 3840, 2160, brush::srgb_table(), 1024 << 20).ok()
    });
    let mut show = |e: &mut Engine, s: &mut State| {
        if let (Some(g), Some(c)) = (gpu.as_ref(), comp.as_mut()) {
            let _ = e.picture_gpu(s, g, c);
        } else {
            let _ = e.picture(s);
        }
    };
    show(&mut e, &mut s);
    let mut rows = Vec::new();
    let before = layer(&e);
    let mut cases: Vec<(String, usize, usize)> = vec![
        ("hue+saturation".into(), 0, 0),
        ("blur 8".into(), 0, 1),
        ("curves".into(), 1, 0),
        ("levels".into(), 2, 0),
        ("gradient map".into(), 3, 0),
    ];
    for (i, (id, _)) in adjust::FILTERS.iter().enumerate() {
        cases.push((format!("filter {id}"), adjust::FILTER_KIND, i));
    }
    let open = timed(|| {
        other(&mut e, &mut s, adjust::OPEN);
    });
    for (name, kind, k) in &cases {
        let ui = s.adjust.as_mut().unwrap();
        *ui = AdjustUi::default();
        set_kind(ui, *kind, *k);
        let t = Instant::now();
        // the window's thread: a tick and the picture each frame (8 ms apart), timed
        let mut frames = Vec::new();
        let mut ticks = Vec::new();
        loop {
            let t0 = Instant::now();
            e.tick(&mut s, Instant::now());
            ticks.push(t0.elapsed().as_secs_f64() * 1e3);
            show(&mut e, &mut s);
            frames.push(t0.elapsed().as_secs_f64() * 1e3);
            if !adjust::busy(&e) && t.elapsed() > Duration::from_millis(10) {
                break;
            }
            if t.elapsed() > Duration::from_secs(60) {
                break;
            }
            std::thread::sleep(Duration::from_millis(6));
        }
        let lat = t.elapsed().as_secs_f64() * 1e3;
        let changed = differ(&before, &layer(&e));
        rows.push(json!({"kind": name, "preview_ms": (lat * 10.0).round() / 10.0,
            "window_frames": stats(&mut frames), "ticks": stats(&mut ticks), "gpu": gpu.is_some(), "over_33ms": frames.iter().filter(|v| **v > 33.0).count(),
            "changed_px": changed, "load": load()}));
        eprintln!("{}", rows.last().unwrap());
    }
    // settings changed mid-preview: the newest shows in the end
    let ui = s.adjust.as_mut().unwrap();
    *ui = AdjustUi::default();
    set_kind(ui, adjust::FILTER_KIND, 1);
    e.tick(&mut s, Instant::now());
    let ui = s.adjust.as_mut().unwrap();
    *ui = AdjustUi::default();
    set_kind(ui, 0, 0);
    let (lat, longest) = adjust_wait(&mut e, &mut s);
    let apply = timed(|| {
        other(&mut e, &mut s, adjust::APPLY);
    });
    let after = layer(&e);
    let undo = timed(|| {
        e.apply(&mut s, &Action::Undo);
        e.painter.flush();
    });
    settle(&mut e, &mut s, 50);
    let undone_px = differ(&before, &layer(&e));
    let undone = undone_px == 0;
    e.apply(&mut s, &Action::Redo);
    settle(&mut e, &mut s, 50);
    let redone_px = differ(&after, &layer(&e));
    let v = json!({"open_ms": open, "kinds": rows,
        "changed_mid_preview": {"until_newest_ms": lat, "longest_tick_ms": longest},
        "apply_ms": apply, "undo_ms": undo, "undo_restores": undone, "undo_differ_px": undone_px, "redo_differ_px": redone_px,
        "applied_changed_px": differ(&before, &after), "load": load()});
    save_json("b6-adjust-4k.json", &v);
    assert!(undone);
}

/// Adjust: several previews (another kind, then another) before Apply; one undo puts the
/// layer back as it was before the panel opened.
#[test]
fn adjust_after_several_previews_undoes_to_the_layer_before() {
    let mut res = serde_json::Map::new();
    for (tag, seq) in [
        ("one_preview", vec![(0usize, 0usize)]),
        ("two_previews_same_kind", vec![(0, 0), (0, 1)]),
        ("colour_then_filter", vec![(0, 0), (adjust::FILTER_KIND, 1)]),
        ("filter_then_colour", vec![(adjust::FILTER_KIND, 1), (0, 0)]),
        ("three_kinds", vec![(1, 0), (2, 0), (3, 0)]),
    ] {
        let (mut e, mut s) = small();
        block(
            &mut e,
            &mut s,
            [100.0, 100.0, 160.0, 160.0],
            [0.9, 0.1, 0.1, 1.0],
        );
        block(
            &mut e,
            &mut s,
            [160.0, 100.0, 220.0, 160.0],
            [0.1, 0.2, 0.9, 1.0],
        );
        let before = layer(&e);
        other(&mut e, &mut s, adjust::OPEN);
        let mut previews = Vec::new();
        for (kind, k) in &seq {
            let ui = s.adjust.as_mut().unwrap();
            *ui = AdjustUi::default();
            set_kind(ui, *kind, *k);
            adjust_wait(&mut e, &mut s);
            previews.push(layer(&e));
        }
        other(&mut e, &mut s, adjust::APPLY);
        settle(&mut e, &mut s, 10);
        let after = layer(&e);
        e.apply(&mut s, &Action::Undo);
        settle(&mut e, &mut s, 10);
        let undone = layer(&e);
        let like_preview: Vec<usize> = previews.iter().map(|p| differ(p, &undone)).collect();
        res.insert(
            tag.into(),
            json!({"undo_differs_from_before_px": differ(&before, &undone),
                "applied_differs_from_before_px": differ(&before, &after),
                "undone_vs_each_preview_px": like_preview,
                "pass": differ(&before, &undone) == 0}),
        );
    }
    let v = Value::Object(res);
    save_json("b6-adjust-previews-undo.json", &v);
    assert!(
        v.as_object().unwrap().values().all(|r| r["pass"] == true),
        "{v}"
    );
}

#[test]
#[ignore = "4K: run alone with PP_B6_4K"]
fn adjust_undo_at_4k_minimal() {
    let Some((mut e, mut s)) = open_4k() else {
        return;
    };
    let mut res = serde_json::Map::new();
    let ids: Vec<u32> = e.painter.layers().iter().map(|l| l.id).collect();
    for (n, id) in ids.iter().enumerate().take(4) {
        set_active(&mut e, &mut s, *id);
        let before = layer(&e);
        let all_before = all_layers(&e);
        other(&mut e, &mut s, adjust::OPEN);
        if s.adjust.is_none() {
            res.insert(format!("layer{n}"), json!({"note": s.project.note}));
            continue;
        }
        set_kind(s.adjust.as_mut().unwrap(), 0, 0);
        adjust_wait(&mut e, &mut s);
        other(&mut e, &mut s, adjust::APPLY);
        settle(&mut e, &mut s, 20);
        let after = layer(&e);
        e.apply(&mut s, &Action::Undo);
        settle(&mut e, &mut s, 50);
        let undone = layer(&e);
        let others: usize = all_before
            .iter()
            .zip(all_layers(&e))
            .map(|(a, b)| differ(&a.1, &b.1))
            .sum();
        res.insert(
            format!("layer{n}"),
            json!({"id": id, "active_after": e.painter.active_layer(),
                "name": e.painter.layers().iter().find(|l| l.id == *id).map(|l| l.props.name.clone()),
                "applied_changed": differ(&before, &after), "undo_differs": differ(&before, &undone),
                "all_layers_differ_after_undo": others, "undo_equals_applied": undone == after}),
        );
    }
    let v = Value::Object(res);
    save_json("b6-adjust-undo-4k.json", &v);
}

/// The projects `tools/native-qa/b6_window.py` opens: the demo with guides on (a ruler
/// across the middle, a square grid, 2-point perspective, radial symmetry of 8, drawing
/// assist on every layer), and (with PP_B6_4K) the 4K fixture with its Paper layer active
/// (a box over the whole canvas when everything is lifted).
#[test]
#[ignore = "writes the window's projects: run with PP_QA_OUT"]
fn projects_for_the_window() {
    init();
    let mut s = State::demo();
    s.workspace = Workspace::Draw;
    s.onion = false;
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    settle(&mut e, &mut s, 50);
    let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
    s.tooling.guides_for = (w as u32, h as u32);
    let g = &mut s.tooling.guides;
    g.grid.on = true;
    g.ruler = guides::Ruler {
        on: true,
        a: [w * 0.05, h * 0.5],
        b: [w * 0.95, h * 0.5],
    };
    *g = guides::with_perspective(g, 2, w, h);
    g.symmetry = guides::Symmetry {
        mode: "radial".into(),
        n: 8.0,
        c: [w / 2.0, h / 2.0],
        mirror: false,
        rotational: false,
        angle: 0.0,
    };
    s.tooling.assist = e.painter.layers().iter().map(|l| l.id).collect();
    let p = out_dir().join("b6-window-guides.ppstudio");
    let _ = std::fs::remove_file(&p);
    assert!(files::save_to(&mut e, &mut s, &p));
    files::wait_for_save(&mut e, &mut s);
    settle(&mut e, &mut s, 50);
    let m = zip_manifest(&p);
    eprintln!("guides saved: {}", m["extra"]["guides"]);
    // (and with symmetry off: the ruler, grid, perspective and assist only)
    s.tooling.guides.symmetry.mode = "off".into();
    let p = out_dir().join("b6-window-guides-nosym.ppstudio");
    let _ = std::fs::remove_file(&p);
    assert!(files::save_to(&mut e, &mut s, &p));
    files::wait_for_save(&mut e, &mut s);
    settle(&mut e, &mut s, 50);
    if let Some((mut e, mut s)) = open_4k() {
        let paper = e
            .painter
            .layers()
            .iter()
            .find(|l| l.props.name == "Paper")
            .map(|l| l.id)
            .unwrap();
        set_active(&mut e, &mut s, paper);
        let p = out_dir().join("b6-window-4k-paper.ppstudio");
        let _ = std::fs::remove_file(&p);
        assert!(files::save_to(&mut e, &mut s, &p));
        files::wait_for_save(&mut e, &mut s);
        settle(&mut e, &mut s, 200);
        eprintln!("4K saved: active {}", zip_manifest(&p)["activeLayer"]);
        // and with the top layer active (drawn on all over: Liquify has pixels to move)
        let top = e.painter.layers().last().map(|l| l.id).unwrap();
        set_active(&mut e, &mut s, top);
        let p = out_dir().join("b6-window-4k-top.ppstudio");
        let _ = std::fs::remove_file(&p);
        assert!(files::save_to(&mut e, &mut s, &p));
        files::wait_for_save(&mut e, &mut s);
        settle(&mut e, &mut s, 200);
    }
}

/// Liquify at 4K with a GPU picture each move (where the window stalled): the press, each
/// move with its frame, and the frame after letting go.
#[test]
#[ignore = "4K: run alone with PP_B6_4K"]
fn liquify_frames_at_4k() {
    let Some((mut e, mut s)) = open_4k() else {
        eprintln!("skipped: PP_B6_4K not set");
        return;
    };
    let gpu = krayumi_gpu::Gpu::new().ok();
    let mut comp = gpu.as_ref().and_then(|g| {
        krayumi_gpu::Compositor::new(g, 3840, 2160, brush::srgb_table(), 1024 << 20).ok()
    });
    let mut frame = |e: &mut Engine, s: &mut State| {
        e.tick(s, Instant::now());
        if let (Some(g), Some(c)) = (gpu.as_ref(), comp.as_mut()) {
            let _ = e.picture_gpu(s, g, c);
        } else {
            let _ = e.picture(s);
        }
    };
    // the bottom layer (the paper), as the window's run
    // (the top layer: the paper is one colour, Liquify there changes nothing)
    let paper = e.painter.layers().last().map(|l| l.id).unwrap();
    set_active(&mut e, &mut s, paper);
    frame(&mut e, &mut s);
    frame(&mut e, &mut s);
    s.tool = Tool::Liquify;
    s.tooling.liquify_size = 60.0;
    // through the middle of what's drawn on it
    let px = e.painter.layer_rgba(paper);
    let (mut sx, mut sy, mut n) = (0f64, 0f64, 0f64);
    for (i, p) in px.chunks(4).enumerate().step_by(97) {
        if p[3] > 128 {
            sx += (i % 3840) as f64;
            sy += (i / 3840) as f64;
            n += 1.0;
        }
    }
    // (on a painted pixel near the middle of them: thin strokes, the mean may be paper)
    let (mx, my) = (sx / n.max(1.0), sy / n.max(1.0));
    let hit = px
        .chunks(4)
        .enumerate()
        .filter(|(_, p)| p[3] > 128)
        .map(|(i, _)| ((i % 3840) as f64, (i / 3840) as f64))
        .min_by(|a, b| {
            let da = (a.0 - mx).powi(2) + (a.1 - my).powi(2);
            da.total_cmp(&((b.0 - mx).powi(2) + (b.1 - my).powi(2)))
        })
        .unwrap_or((1500.0, 1000.0));
    let (cx, cy) = (hit.0 as f32 - 300.0, hit.1 as f32);
    let px_before = e.painter.layer_rgba(paper);
    let down = timed(|| e.pointer(&mut s, Phase::Down, at(cx, cy)));
    let first = timed(|| frame(&mut e, &mut s));
    let mut moves = Vec::new();
    for i in 1..=120u32 {
        let t0 = Instant::now();
        let x = cx + i as f32 * 5.0;
        e.pointer(
            &mut s,
            Phase::Move,
            Sample {
                ms: i * 2,
                ..at(x, cy + (i as f32 / 10.0).sin() * 80.0)
            },
        );
        frame(&mut e, &mut s);
        moves.push(t0.elapsed().as_secs_f64() * 1e3);
    }
    let moved = e.painter.layer_rgba(paper) != px_before;
    let up = timed(|| {
        e.pointer(&mut s, Phase::Up, at(cx + 600.0, cy));
    });
    let after_up = e.painter.layer_rgba(paper) != px_before;
    let up_frame = timed(|| frame(&mut e, &mut s));
    eprintln!(
        "changed while moving {moved}, after letting go {after_up}, after a frame {}",
        e.painter.layer_rgba(paper) != px_before
    );
    assert_ne!(e.painter.layer_rgba(paper), px_before, "it liquified");
    let worst = moves.iter().cloned().fold(0.0, f64::max);
    let mut sorted = moves.clone();
    sorted.sort_by(f64::total_cmp);
    eprintln!(
        "liquify 4K: press {down} ms, first frame {first} ms, move+frame p50 {:.1} p99 {:.1} max {worst:.1} ms, let go {up} ms (+ frame {up_frame} ms); gpu {}; load {}",
        sorted[sorted.len() / 2],
        sorted[sorted.len() * 99 / 100],
        comp.is_some(),
        std::fs::read_to_string("/proc/loadavg")
            .unwrap_or_default()
            .trim()
    );
}
