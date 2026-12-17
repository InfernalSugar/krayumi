//! Phase 7 batch 4 ("Brushes") QA gate, written apart from the builder's own checks.
//!
//! The oracle is the current app: its brush list (`assets/brushes/manifest.json`,
//! what `brushes.ts` loads) and, for strokes and the pen's maths, what
//! `tools/native-qa/b4_gate_oracle.mjs` writes: the current app's own engine build
//! (WebAssembly) driven by its own `stabilizer.ts`, `pressure.ts`, `brush-import.ts` and
//! `custom-brushes.ts`, as `PaintCanvas.svelte` drives them.
//!
//! The plain tests need nothing. The `#[ignore]`d ones need the oracle's folder:
//!
//! ```sh
//! node tools/native-qa/b4_gate_oracle.mjs <pkg> <oracle>            # strokes
//! node tools/native-qa/b4_gate_oracle.mjs <pkg> <oracle> maths
//! python3 -I tools/native-qa/b4_gate.py fixtures <fx>
//! node tools/native-qa/b4_gate_oracle.mjs <pkg> <oracle> imports <fx>
//! PP_B4Q_ORACLE=<oracle> PP_B4Q_FX=<fx> PP_QA_OUT=<out> KRAYUMI_HOME=<empty temp dir> \
//!   cargo test --release -p krayumi-native --test b4_brush_gate_qa -- --include-ignored --test-threads 1
//! ```
//!
//! `KRAYUMI_HOME` must be an empty scratch folder (under /tmp or a `target/` folder): the import and favourites tests
//! write My brushes and settings there (never the user's).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg(target_os = "linux")]

use std::path::PathBuf;

use hokusai::BrushSetting;
use krayumi_native::shell::engine::brushes::{
    self, BUILT_BRUSHES as BRUSHES, BUILT_CATEGORIES as CATEGORIES,
};
use krayumi_native::shell::engine::{Engine, Phase, Sample};
use krayumi_native::state::{State, Tool};
use serde_json::Value;

fn web_brushes() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/brushes")
}

/// The current app's brush list: its manifest, plus the private packs when this build has
/// them (as the app adds them on: `addPacks`).
fn manifest() -> Value {
    serde_json::from_str(brushes::MANIFEST).unwrap()
}

/// A brush's file as the current app ships it (a private pack's in its own folder).
fn brush_file(id: &str) -> String {
    let m = manifest();
    let dir = m["brushes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == id)
        .and_then(|b| b["dir"].as_str().map(String::from));
    let p = match dir {
        Some(d) => web_brushes().join(d).join(format!("{id}.myb")),
        None => web_brushes().join(format!("{id}.myb")),
    };
    std::fs::read_to_string(p).unwrap()
}

fn oracle() -> PathBuf {
    PathBuf::from(std::env::var_os("PP_B4Q_ORACLE").expect("PP_B4Q_ORACLE: the oracle's folder"))
}

fn save(name: &str, v: &Value) {
    if let Some(d) = std::env::var_os("PP_QA_OUT") {
        let d = PathBuf::from(d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(name), serde_json::to_string_pretty(v).unwrap()).unwrap();
    }
    let s = v.to_string();
    eprintln!("{name}: {}", &s[..s.len().min(4000)]);
}

// ---- the library: every brush, every category ----

#[test]
fn the_library_is_every_brush_the_current_app_ships() {
    let m = manifest();
    let cats: Vec<(&str, &str)> = m["categories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["id"].as_str().unwrap(), c["name"].as_str().unwrap()))
        .collect();
    assert_eq!(
        CATEGORIES.to_vec(),
        cats,
        "categories, in the current app's order"
    );
    let list = m["brushes"].as_array().unwrap();
    assert!(list.len() >= 312, "the free brushes at least");
    assert_eq!(
        BRUSHES.len(),
        list.len(),
        "every brush the current app ships"
    );
    for (b, want) in BRUSHES.iter().zip(list) {
        assert_eq!(b.id, want["id"].as_str().unwrap());
        assert_eq!(b.name, want["name"].as_str().unwrap(), "{}", b.id);
        assert_eq!(b.author, want["author"].as_str().unwrap(), "{}", b.id);
        assert_eq!(b.category, want["category"].as_str().unwrap(), "{}", b.id);
        let file = brush_file(b.id);
        assert_eq!(b.myb, file, "{}: the file as shipped", b.id);
        assert!(brushes::parsed(b.id).is_some(), "{} parses", b.id);
        assert_eq!(brushes::name(b.id), b.name);
    }
    // per category, as the current app's tabs list them
    for (c, _) in CATEGORIES {
        let want: Vec<&str> = list
            .iter()
            .filter(|b| b["category"] == *c)
            .map(|b| b["id"].as_str().unwrap())
            .collect();
        let got: Vec<&str> = brushes::in_category(c).map(|b| b.id).collect();
        assert_eq!(got, want, "category {c}");
    }
    // the current app's default brush
    assert_eq!(brushes::DEFAULT_BRUSH, "deevad-2b-pencil");
    assert_eq!(State::demo().brush_id, "deevad-2b-pencil");
}

/// The current app's search (`BrushPicker.svelte` `shown`): the query trimmed and lowered,
/// in a brush's name or author.
fn js_search(m: &Value, q: &str) -> Vec<String> {
    let q = q.trim().to_lowercase();
    m["brushes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| {
            b["name"].as_str().unwrap().to_lowercase().contains(&q)
                || b["author"].as_str().unwrap().to_lowercase().contains(&q)
        })
        .map(|b| b["id"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn search_finds_what_the_current_app_finds() {
    let m = manifest();
    let mut queries: Vec<String> = [
        "pencil",
        "PENCIL",
        "  Ink  ",
        "deevad",
        "Ramon",
        "aotz",
        "eraser",
        "water",
        "2b",
        "-",
        "(",
        "pen",
        "Marker ",
        "smudge",
        "hair",
        "x",
        "zz",
        "no such brush",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    // every author and every name's first word too
    for b in BRUSHES {
        queries.push(b.author.to_string());
        queries.push(b.name.split(' ').next().unwrap().to_string());
    }
    queries.sort();
    queries.dedup();
    let mut differ = Vec::new();
    for q in &queries {
        let want = js_search(&m, q);
        let got: Vec<String> = brushes::search(q)
            .iter()
            .map(|b| b.id.to_string())
            .collect();
        if got != want {
            differ.push(serde_json::json!({"q": q, "want": want.len(), "got": got.len()}));
        }
    }
    save(
        "b4q-search.json",
        &serde_json::json!({"queries": queries.len(), "differ": differ}),
    );
    assert!(differ.is_empty(), "{differ:?}");
}

// ---- the pen's maths against the current app's ----

fn maths() -> Value {
    serde_json::from_str(&std::fs::read_to_string(oracle().join("maths.json")).unwrap()).unwrap()
}

fn f(v: &Value) -> f32 {
    v.as_f64().unwrap() as f32
}

#[test]
#[ignore = "needs PP_B4Q_ORACLE (b4_gate_oracle.mjs maths)"]
fn size_keys_drag_and_slider_are_the_current_apps() {
    let m = maths();
    let mut bad = Vec::new();
    for k in m["keys"].as_array().unwrap() {
        let top = f(&k["top"]);
        for (dir, bigger) in [("up", true), ("down", false)] {
            let want = k[dir].as_array().unwrap();
            let mut s = f(&want[0]);
            for (i, w) in want.iter().enumerate().skip(1) {
                s = brushes::size_step(s, bigger, top);
                if (s - f(w)).abs() > 1e-4 {
                    bad.push(format!("{dir} top {top} step {i}: {s} vs {}", f(w)));
                    s = f(w);
                }
            }
        }
    }
    for d in m["drags"].as_array().unwrap() {
        let (top, from, dx, want) = (f(&d[0]), f(&d[1]), f(&d[2]), f(&d[3]));
        let got = brushes::size_dragged(from, dx, top);
        if (got - want).abs() > 1e-4 {
            bad.push(format!(
                "drag top {top} from {from} dx {dx}: {got} vs {want}"
            ));
        }
    }
    for d in m["slider"].as_array().unwrap() {
        let (top, v, want) = (f(&d[0]), f(&d[1]), f(&d[2]));
        let mut s = State::demo();
        s.settings.max_brush_size = top;
        brushes::set_from_slider(&mut s, v);
        if (s.brush_scale - want).abs() > 1e-4 {
            bad.push(format!(
                "slider top {top} at {v}: {} vs {want}",
                s.brush_scale
            ));
        }
        // and back: the slider shows where the size is
        let back = brushes::slider_of(&s);
        if (2f32.powf(back) - s.brush_scale.min(top)).abs() > 1e-3 {
            bad.push(format!("slider of {}: {back}", s.brush_scale));
        }
    }
    save(
        "b4q-size-maths.json",
        &serde_json::json!({"mismatches": bad}),
    );
    assert!(
        bad.is_empty(),
        "{} mismatches: {:?}",
        bad.len(),
        &bad[..bad.len().min(20)]
    );
    // the range itself: ¼× to 64× (25 % to 6400 %), Settings' choices of the largest
    assert_eq!(brushes::SIZE_MIN, 0.25);
    assert_eq!(brushes::SIZE_TOP, 64.0);
    assert_eq!(brushes::SIZE_TOPS, [1.0, 2.0, 4.0, 6.06, 16.0, 32.0, 64.0]);
}

#[test]
#[ignore = "needs PP_B4Q_ORACLE (b4_gate_oracle.mjs maths)"]
fn pressure_curve_and_steady_lines_are_the_current_apps() {
    use brushes::stabilizer::{Stabilizer, string_length};
    let m = maths();
    let mut worst_curve = 0f32;
    for c in m["curve"].as_array().unwrap() {
        let got = brushes::pressure_curve(f(&c[0]), f(&c[1]));
        worst_curve = worst_curve.max((got - f(&c[2])).abs());
    }
    let mut worst_len = 0f32;
    for c in m["lengths"].as_array().unwrap() {
        worst_len = worst_len.max((string_length(f(&c[0])) - f(&c[1])).abs());
    }
    let mut worst_tip = 0f32;
    let mut slack_differs = 0;
    for st in m["strings"].as_array().unwrap() {
        let mut s = Stabilizer::default();
        s.length = f(&st["length"]);
        s.reset(None);
        for (i, o) in st["ins"]
            .as_array()
            .unwrap()
            .iter()
            .zip(st["outs"].as_array().unwrap())
        {
            let got = s.push(f(&i[0]), f(&i[1]), f(&i[2]));
            match (got, o.as_array()) {
                (Some(t), Some(w)) => {
                    worst_tip = worst_tip
                        .max((t.x - f(&w[0])).abs())
                        .max((t.y - f(&w[1])).abs())
                        .max((t.p - f(&w[2])).abs());
                }
                (None, None) => {}
                _ => slack_differs += 1,
            }
        }
        let cu = s.catch_up(4.0);
        let want = st["catchUp"].as_array().unwrap();
        assert_eq!(cu.len(), want.len(), "catch-up points at {}", st["amount"]);
        for (t, w) in cu.iter().zip(want) {
            worst_tip = worst_tip
                .max((t.x - f(&w[0])).abs())
                .max((t.y - f(&w[1])).abs())
                .max((t.p - f(&w[2])).abs());
        }
    }
    let r = serde_json::json!({"curveMaxDiff": worst_curve, "stringLengthMaxDiff": worst_len,
        "tipMaxDiff": worst_tip, "slackDiffers": slack_differs});
    save("b4q-pen-maths.json", &r);
    assert!(
        worst_curve < 1e-5 && worst_len < 1e-3 && worst_tip < 2e-3 && slack_differs == 0,
        "{r}"
    );
    // Pen feel's presets and range
    assert_eq!(
        brushes::PEN_FEELS.map(|p| p.1),
        [0.55, 1.0, 1.8],
        "Light touch, Normal, Heavy hand"
    );
    assert_eq!(brushes::FIRMNESS, (0.3, 3.0));
}

// ---- strokes: every brush, the current app's pixels ----

struct Case {
    name: String,
    w: u32,
    h: u32,
    scale: f32,
    opacity: f32,
    rgb: [u8; 3],
    firmness: f32,
    smoothing: f32,
    zoom: f32,
    eraser: bool,
    brushes: Vec<String>,
    /// x, y, pressure, tilt x, tilt y (degrees), ms
    samples: Vec<[f32; 6]>,
}

fn cases() -> Vec<Case> {
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(oracle().join("cases.json")).unwrap())
            .unwrap();
    v["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| Case {
            name: c["name"].as_str().unwrap().into(),
            w: c["w"].as_u64().unwrap() as u32,
            h: c["h"].as_u64().unwrap() as u32,
            scale: f(&c["scale"]),
            opacity: f(&c["opacity"]),
            rgb: [0, 1, 2].map(|i| c["rgb"][i].as_u64().unwrap() as u8),
            firmness: f(&c["firmness"]),
            smoothing: f(&c["smoothing"]),
            zoom: f(&c["zoom"]),
            eraser: c["eraser"].as_bool().unwrap(),
            brushes: c["brushes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|b| b.as_str().unwrap().into())
                .collect(),
            samples: c["samples"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| {
                    [
                        f(&p["x"]),
                        f(&p["y"]),
                        f(&p["pressure"]),
                        f(&p["tiltX"]),
                        f(&p["tiltY"]),
                        f(&p["time"]),
                    ]
                })
                .collect(),
        })
        .collect()
}

/// The coral band under every stroke, painted on the painter directly (as the oracle's
/// `base`): set up by hand here, not with the app's own setup.
fn base(e: &mut Engine, w: u32, h: u32) {
    let src = std::fs::read_to_string(web_brushes().join("classic-marker-fat.myb")).unwrap();
    let mut b = hokusai::myb::from_str(&src).unwrap();
    let natural = b.get(BrushSetting::Radius).base_value;
    b.get_mut(BrushSetting::Radius).base_value = natural + 2f32.log2();
    b.get_mut(BrushSetting::OpaqueMultiply).base_value = 1.0;
    brush::set_brush_rgb(&mut b, 0xe8, 0x49, 0x2f);
    b.get_mut(BrushSetting::Eraser).base_value = 0.0;
    let p = &mut e.painter;
    p.set_strands(0, 0.0, 0.0, 0.0);
    p.set_dab_style(0, 1.0, 0.0, 0, 0, 0.0, 0.0, 1);
    p.begin_stroke();
    for i in 0..=40 {
        let t = i as f64 / 40.0;
        let x = 20.0 + t * (w as f64 - 40.0);
        let y = h as f64 / 2.0 + 10.0 * (t * 9.0).cos();
        p.stroke_to(
            &b,
            x as f32,
            y as f32,
            0.9,
            0.0,
            0.0,
            if i > 0 { 0.004 } else { 0.0 },
        );
    }
    p.end_stroke(&b);
}

/// How the pen's lift arrives: the last sample again, or with no pressure (as tablets send
/// it), or not at all apart from the Up itself.
#[derive(Clone, Copy, Debug)]
enum Lift {
    Same,
    NoPressure,
}

/// The state the case paints with, as the interface would leave it.
fn state_for(c: &Case, id: &str) -> State {
    let mut s = State::demo();
    s.tool = if c.eraser { Tool::Eraser } else { Tool::Brush };
    if c.eraser {
        s.eraser_id = id.into();
    } else {
        s.brush_id = id.into();
    }
    s.brush_scale = c.scale;
    s.panel.opacity = c.opacity * 100.0;
    s.colour = [c.rgb[0], c.rgb[1], c.rgb[2], 255].map(|v| v as f32 / 255.0);
    s
}

/// What the native app paints for brush `id` in case `c`: the shell's part done as the shell
/// does it (tilt in degrees / 90, the pressure through Pen feel's curve), then the Engine.
fn native(c: &Case, id: &str, lift: Lift) -> Vec<u8> {
    let mut s = state_for(c, id);
    s.settings.smoothing.brush = c.smoothing;
    s.settings.smoothing.eraser = c.smoothing;
    s.settings.pressure_firmness = c.firmness;
    s.view.zoom = c.zoom;
    let mut e = Engine::new(c.w, c.h);
    // (smudge sampling's rand(): fresh, as the oracle's fresh engine)
    hokusai::brushmodes::reset_get_color_rng();
    base(&mut e, c.w, c.h);
    let sample = |p: &[f32; 6], pressure: f32| Sample {
        x: p[0],
        y: p[1],
        pressure: brushes::pressure_curve(pressure, s.settings.pressure_firmness),
        tilt: (p[3] / 90.0, p[4] / 90.0),
        ms: p[5] as u32,
    };
    let samples: Vec<Sample> = c.samples.iter().map(|p| sample(p, p[2])).collect();
    let last = c.samples.last().unwrap();
    let up = match lift {
        Lift::Same => sample(last, last[2]),
        Lift::NoPressure => sample(last, 0.0),
    };
    for (i, p) in samples.into_iter().enumerate() {
        e.pointer(&mut s, if i == 0 { Phase::Down } else { Phase::Move }, p);
    }
    e.pointer(&mut s, Phase::Up, up);
    e.painter.flush();
    e.painter.rgba().to_vec()
}

fn diff(a: &[u8], b: &[u8]) -> (u8, usize) {
    let mut worst = 0u8;
    let mut over = 0;
    for (x, y) in a.iter().zip(b) {
        let d = x.abs_diff(*y);
        worst = worst.max(d);
        if d > 1 {
            over += 1;
        }
    }
    (worst, over)
}

fn stroke_gate(only: Option<&str>, lift: Lift) -> Value {
    let mut out = Vec::new();
    let mut failed_total = 0;
    for c in cases() {
        if only.is_some_and(|o| o != c.name) || (only.is_none() && c.name == "tap") {
            continue;
        }
        let mut failed = Vec::new();
        let mut worst = 0u8;
        for id in &c.brushes {
            let want = std::fs::read(oracle().join(&c.name).join(format!("{id}.rgba"))).unwrap();
            let got = native(&c, id, lift);
            assert_eq!(got.len(), want.len());
            let (d, over) = diff(&got, &want);
            worst = worst.max(d);
            if d > 1 {
                failed.push(serde_json::json!({"id": id, "maxDiff": d, "channelsOver1": over}));
            }
        }
        failed_total += failed.len();
        eprintln!(
            "{}: {} brushes, {} off by more than 1 (worst {worst})",
            c.name,
            c.brushes.len(),
            failed.len()
        );
        out.push(
            serde_json::json!({"case": c.name, "brushes": c.brushes.len(),
            "failed": failed.len(), "worst": worst, "failures": failed}),
        );
    }
    serde_json::json!({"lift": format!("{lift:?}"), "failedTotal": failed_total, "cases": out})
}

#[test]
#[ignore = "needs PP_B4Q_ORACLE (b4_gate_oracle.mjs): every brush × 5 cases"]
fn every_brush_paints_as_the_current_app() {
    let r = stroke_gate(None, Lift::Same);
    save("b4q-strokes.json", &r);
    assert_eq!(
        r["failedTotal"], 0,
        "brushes off by more than 1 (see b4q-strokes.json)"
    );
}

#[test]
#[ignore = "needs PP_B4Q_ORACLE: the lift as tablets send it (pressure 0)"]
fn a_lift_with_no_pressure_changes_nothing() {
    let r = stroke_gate(Some("pen"), Lift::NoPressure);
    save("b4q-strokes-lift0.json", &r);
    assert_eq!(
        r["failedTotal"], 0,
        "the pen's lift (pressure 0) painted something"
    );
}

#[test]
#[ignore = "needs PP_B4Q_ORACLE: a tap (down, up, no move)"]
fn a_tap_paints_as_the_current_app() {
    let r = stroke_gate(Some("tap"), Lift::Same);
    save("b4q-strokes-tap.json", &r);
    assert_eq!(
        r["failedTotal"], 0,
        "a tap: the current app paints what its engine paints for one point"
    );
}

/// The same stroke straight on a painter, the oracle's steps written out here (the brush set
/// up by hand, the pulled string as `stabilizer.ts`): tells a difference in the app's own
/// path from one between the engine built natively and for the browser.
fn direct(c: &Case, id: &str) -> Vec<u8> {
    use brushes::stabilizer::{Stabilizer, string_length};
    let mut e = Engine::new(c.w, c.h);
    hokusai::brushmodes::reset_get_color_rng();
    base(&mut e, c.w, c.h);
    let src = brush_file(id);
    let mut b = hokusai::myb::from_str(&src).unwrap();
    let natural = b.get(BrushSetting::Radius).base_value;
    b.get_mut(BrushSetting::Radius).base_value = natural + c.scale.max(0.05).log2();
    slider_opacity(&mut b, c.opacity);
    brush::set_brush_rgb(&mut b, c.rgb[0], c.rgb[1], c.rgb[2]);
    b.get_mut(BrushSetting::Eraser).base_value = if c.eraser { 1.0 } else { 0.0 };
    let p = &mut e.painter;
    if id == "pencilpilot-hair-strands" {
        p.set_strands(6, 24.0, 0.3, 0.7);
    } else {
        p.set_strands(0, 0.0, 0.0, 0.0);
    }
    p.set_dab_style(0, 1.0, 0.0, 0, 0, 0.0, 0.0, 1);
    p.begin_stroke();
    let mut st = Stabilizer::default();
    st.reset(None);
    let mut last_t = c.samples[0][5];
    for r in &c.samples {
        let pr = r[2].clamp(0.0, 1.0).powf(c.firmness);
        st.length = string_length(c.smoothing) / c.zoom.max(0.01);
        let Some(tip) = st.push(r[0], r[1], pr) else {
            continue;
        };
        // (in f64, as the page's numbers are)
        let dt = ((r[5] as f64 - last_t as f64) / 1000.0).max(0.0);
        last_t = r[5];
        p.stroke_to(&b, tip.x, tip.y, tip.p, r[3] / 90.0, r[4] / 90.0, dt);
    }
    for q in st.catch_up(4.0) {
        p.stroke_to(&b, q.x, q.y, q.p, 0.0, 0.0, 0.004);
    }
    p.end_stroke(&b);
    p.flush();
    p.rgba().to_vec()
}

/// Where a stroke that differs from the current app's differs: in the app's own path (the
/// Engine against the same steps straight on a painter: must be none), or between the engine
/// built natively and for the browser (`engineBuildDiffers`: the libm behind f32 exp, ln,
/// pow, sin, atan2 differs by an ulp now and then, and some brushes magnify that).
#[test]
#[ignore = "needs PP_B4Q_ORACLE: where a stroke that differs differs"]
fn the_app_paints_through_the_current_apps_path() {
    let mut rows = Vec::new();
    let (mut app_path, mut engine_build) = (0, 0);
    for c in cases() {
        for id in &c.brushes {
            let want = std::fs::read(oracle().join(&c.name).join(format!("{id}.rgba"))).unwrap();
            let n = native(&c, id, Lift::Same);
            let (d, _) = diff(&n, &want);
            if d <= 1 {
                continue;
            }
            let dr = direct(&c, id);
            let (nd, nd_over) = diff(&n, &dr);
            let (dw, dw_over) = diff(&dr, &want);
            if nd > 1 && c.name != "tap" {
                app_path += 1;
            }
            if dw > 1 {
                engine_build += 1;
            }
            rows.push(
                serde_json::json!({"case": c.name, "id": id, "nativeVsDirect": [nd, nd_over],
                "directVsCurrentApp": [dw, dw_over]}),
            );
        }
    }
    let r = serde_json::json!({"appPathDiffers": app_path, "engineBuildDiffers": engine_build, "rows": rows});
    save("b4q-strokes-where.json", &r);
    assert_eq!(
        app_path, 0,
        "the Engine paints otherwise than the current app's steps (taps aside)"
    );
}

#[test]
#[ignore = "needs PP_B4Q_ORACLE: the same stroke twice, in one process"]
fn strokes_repeat_exactly() {
    let mut rows = Vec::new();
    for c in cases() {
        if c.name == "tap" || c.name == "top" {
            continue;
        }
        for id in &c.brushes {
            let (a, b) = (direct(&c, id), direct(&c, id));
            let (n1, n2) = (native(&c, id, Lift::Same), native(&c, id, Lift::Same));
            let (dd, _) = diff(&a, &b);
            let (nn, _) = diff(&n1, &n2);
            if dd > 0 || nn > 0 {
                rows.push(
                    serde_json::json!({"case": c.name, "id": id, "direct": dd, "native": nn}),
                );
            }
        }
    }
    save(
        "b4q-strokes-repeat.json",
        &serde_json::json!({"notRepeating": rows}),
    );
    assert!(
        rows.is_empty(),
        "{} strokes paint differently each time",
        rows.len()
    );
}

/// The opacity slider as the owner decided it (both apps, `brush::set_opacity`), written out
/// here: `opaque_multiply` at 1 (what 100 % always gave), the brush's own `opaque` (its base
/// and every input curve's outputs) scaled by the slider.
fn slider_opacity(b: &mut hokusai::Brush, opacity: f32) {
    let k = opacity.clamp(0.0, 1.0);
    b.get_mut(BrushSetting::OpaqueMultiply).base_value = 1.0;
    let o = b.get_mut(BrushSetting::Opaque);
    o.base_value *= k;
    for m in &mut o.inputs {
        for p in &mut m.points {
            p.1 *= k;
        }
    }
    for pts in o.unknown_inputs.values_mut() {
        for p in pts.iter_mut() {
            p.1 *= k;
        }
    }
}

/// One stroke on a blank canvas through the Engine (the app's own path) at `opacity`.
fn blank_stroke(id: &str, opacity: f32) -> Vec<u8> {
    let c = Case {
        name: "blank".into(),
        w: 256,
        h: 160,
        scale: 1.0,
        opacity,
        rgb: [0x16, 0x16, 0x1a],
        firmness: 1.0,
        smoothing: 0.0,
        zoom: 1.0,
        eraser: false,
        brushes: vec![],
        samples: (0..=60)
            .map(|i| {
                let t = i as f32 / 60.0;
                [
                    24.0 + t * 208.0,
                    80.0 + (t * 6.0).sin() * 36.0,
                    0.3 + 0.6 * t,
                    0.0,
                    0.0,
                    (1000 + i * 8) as f32,
                ]
            })
            .collect(),
    };
    let mut s = state_for(&c, id);
    s.settings.smoothing.brush = 0.0;
    let mut e = Engine::new(c.w, c.h);
    hokusai::brushmodes::reset_get_color_rng();
    for (i, p) in c.samples.iter().enumerate() {
        let smp = Sample {
            x: p[0],
            y: p[1],
            pressure: p[2],
            tilt: (0.0, 0.0),
            ms: p[5] as u32,
        };
        e.pointer(&mut s, if i == 0 { Phase::Down } else { Phase::Move }, smp);
    }
    let l = c.samples.last().unwrap();
    let up = Sample {
        x: l[0],
        y: l[1],
        pressure: l[2],
        tilt: (0.0, 0.0),
        ms: l[5] as u32,
    };
    e.pointer(&mut s, Phase::Up, up);
    e.painter.flush();
    e.painter.rgba().to_vec()
}

/// The same stroke on a blank painter with the brush set up as dev set it up (the slider on
/// `opaque_multiply`): at 100 % the new slider must paint exactly that.
fn blank_stroke_dev(id: &str) -> Vec<u8> {
    let src = brush_file(id);
    let mut b = hokusai::myb::from_str(&src).unwrap();
    b.get_mut(BrushSetting::OpaqueMultiply).base_value = 1.0;
    brush::set_brush_rgb(&mut b, 0x16, 0x16, 0x1a);
    b.get_mut(BrushSetting::Eraser).base_value = 0.0;
    let mut e = Engine::new(256, 160);
    hokusai::brushmodes::reset_get_color_rng();
    let p = &mut e.painter;
    if id == "pencilpilot-hair-strands" {
        p.set_strands(6, 24.0, 0.3, 0.7);
    } else {
        p.set_strands(0, 0.0, 0.0, 0.0);
    }
    p.set_dab_style(0, 1.0, 0.0, 0, 0, 0.0, 0.0, 1);
    p.begin_stroke();
    let mut last = 1000.0f64;
    for i in 0..=60 {
        let t = i as f32 / 60.0;
        let ms = (1000 + i * 8) as f64;
        let dt = (ms - last) / 1000.0;
        last = ms;
        p.stroke_to(
            &b,
            24.0 + t * 208.0,
            80.0 + (t * 6.0).sin() * 36.0,
            0.3 + 0.6 * t,
            0.0,
            0.0,
            dt,
        );
    }
    p.end_stroke(&b);
    p.flush();
    p.rgba().to_vec()
}

/// How much paint: how dark the stroke left the picture (the painter's picture is over
/// white paper, so alpha is always full: the red channel's darkening, as
/// crates/brush/tests/opacity.rs measures it).
fn coverage(px: &[u8]) -> u64 {
    px.chunks(4).map(|c| 255 - c[0] as u64).sum()
}

#[test]
#[ignore = "every brush twice: run with the others (release)"]
fn full_opacity_paints_as_dev_and_forty_percent_about_that_dark() {
    let mut differ = Vec::new();
    let mut ratios = Vec::new();
    let mut odd = Vec::new();
    for b in BRUSHES {
        let full = blank_stroke(b.id, 1.0);
        let (d, over) = diff(&full, &blank_stroke_dev(b.id));
        if d > 0 {
            differ.push(serde_json::json!({"id": b.id, "maxDiff": d, "over1": over}));
        }
        let c100 = coverage(&full);
        if c100 < 2000 {
            continue; // (erasers, smudgers: nothing on a blank canvas)
        }
        let r = coverage(&blank_stroke(b.id, 0.4)) as f64 / c100 as f64;
        ratios.push(r);
        if !(0.2..=0.7).contains(&r) {
            odd.push(serde_json::json!({"id": b.id, "ratio": (r * 1000.0).round() / 1000.0}));
        }
    }
    ratios.sort_by(f64::total_cmp);
    let q = |p: f64| ratios[((ratios.len() - 1) as f64 * p).round() as usize];
    let r = serde_json::json!({"fullDiffersFromDev": differ, "painting": ratios.len(),
        "ratio40": {"p10": q(0.1), "median": q(0.5), "p90": q(0.9)}, "outside0.2to0.7": odd});
    save("b4q-opacity.json", &r);
    assert!(
        differ.is_empty(),
        "at 100 % some brushes paint otherwise than dev: {differ:?}"
    );
    let m = q(0.5);
    assert!(
        (0.38..=0.52).contains(&m),
        "at 40 % the typical brush paints {m:.2} as much"
    );
}

// ---- imports: each format, damaged files ----

fn fx() -> PathBuf {
    PathBuf::from(std::env::var_os("PP_B4Q_FX").expect("PP_B4Q_FX: b4_gate.py fixtures' folder"))
}

#[test]
#[ignore = "needs PP_B4Q_ORACLE, PP_B4Q_FX and an empty KRAYUMI_HOME"]
fn imports_read_and_draw_as_in_the_current_app() {
    let home = std::env::var_os("KRAYUMI_HOME").expect("KRAYUMI_HOME: an empty temp dir");
    assert!(
        scratch_home(&PathBuf::from(&home)),
        "a temporary KRAYUMI_HOME"
    );
    let rep: Value = serde_json::from_str(
        &std::fs::read_to_string(oracle().join("imports/imports.json")).unwrap(),
    )
    .unwrap();
    let pen = cases().into_iter().find(|c| c.name == "pen").unwrap();
    let mut rows = Vec::new();
    let mut problems = Vec::new();
    for r in rep["files"].as_array().unwrap() {
        let (kind, name) = (r["kind"].as_str().unwrap(), r["file"].as_str().unwrap());
        let bytes = std::fs::read(fx().join(kind).join(name)).unwrap();
        let got = std::panic::catch_unwind(|| brushes::import::read_file(name, &bytes));
        let got = match got {
            Ok(g) => g,
            Err(_) => {
                problems.push(format!("{name}: panicked"));
                continue;
            }
        };
        let want_err = r.get("error").and_then(Value::as_str);
        match (&got, want_err) {
            (Err(e), Some(w)) => {
                if e.trim().is_empty() {
                    problems.push(format!("{name}: refused with no note"));
                }
                rows.push(serde_json::json!({"file": name, "native": e, "currentApp": w}));
            }
            (Err(e), None) => {
                problems.push(format!("{name}: refused ({e}); the current app reads it"))
            }
            (Ok(l), Some(w)) => problems.push(format!(
                "{name}: read {} brushes; the current app refuses it ({w})",
                l.len()
            )),
            (Ok(list), None) => {
                let want = r["brushes"].as_array().unwrap();
                if list.len() != want.len() {
                    problems.push(format!(
                        "{name}: {} brushes, the current app {}",
                        list.len(),
                        want.len()
                    ));
                }
                // kept as My brushes, then drawn
                let kept: Vec<_> = brushes::import::keep(list.clone())
                    .into_iter()
                    .map(|(c, _)| c)
                    .collect();
                for (i, ((b, k), w)) in list.iter().zip(&kept).zip(want).enumerate() {
                    if k.name != w["name"].as_str().unwrap() {
                        problems.push(format!(
                            "{name} #{i}: named {:?}, the current app {:?}",
                            k.name, w["name"]
                        ));
                    }
                    for (pic, key) in [(&b.tip, "tip"), (&b.grain, "grain")] {
                        let wp = &w[key];
                        match pic {
                            Some(g) if wp.is_object() => {
                                if (g.w, g.h)
                                    != (
                                        wp["w"].as_u64().unwrap() as u32,
                                        wp["h"].as_u64().unwrap() as u32,
                                    )
                                {
                                    problems.push(format!(
                                        "{name} #{i}: {key} {}×{} vs {}×{}",
                                        g.w, g.h, wp["w"], wp["h"]
                                    ));
                                }
                                let f = wp["px"].as_str().unwrap();
                                let want = std::fs::read(oracle().join("imports").join(f)).unwrap();
                                let (d, _) = diff(&g.px, &want);
                                if g.px.len() != want.len() || d > 1 {
                                    problems.push(format!("{name} #{i}: {key} pixels off by {d}"));
                                }
                            }
                            None if wp.is_null() => {}
                            _ => problems.push(format!(
                                "{name} #{i}: {key} {} vs {}",
                                pic.is_some(),
                                wp
                            )),
                        }
                    }
                    assert!(brushes::exists(&k.id), "{name}: kept as {}", k.id);
                    let px = native(&pen, &k.id, Lift::Same);
                    let file = w["rgba"].as_str().unwrap();
                    let want_px = std::fs::read(oracle().join("imports").join(file)).unwrap();
                    let (d, over) = diff(&px, &want_px);
                    if d > 1 {
                        problems.push(format!(
                            "{name} #{i}: paints off by {d} ({over} channels over 1)"
                        ));
                    }
                }
                rows.push(serde_json::json!({"file": name, "brushes": list.len()}));
            }
        }
    }
    // the whole way, as Import brushes… does it: files in, a note out, nothing crashes
    let mut paths: Vec<PathBuf> = ["good", "bad"]
        .iter()
        .flat_map(|k| {
            std::fs::read_dir(fx().join(k))
                .unwrap()
                .map(|e| e.unwrap().path())
        })
        .collect();
    paths.sort();
    let r = brushes::import::import_files(&paths);
    let (added, errors) = (r.added, r.errors);
    let note = brushes::import::note(added.len(), 0, &errors);
    let r = serde_json::json!({"files": rows, "problems": problems, "importFiles": {
        "added": added.len(), "errors": errors, "note": note}});
    save("b4q-imports.json", &r);
    assert!(problems.is_empty(), "{problems:#?}");
}

// ---- favourites, recent, sizes: kept in the settings ----

#[test]
#[ignore = "needs an empty KRAYUMI_HOME (writes settings there)"]
fn favourites_recent_and_sizes_are_kept() {
    let home = std::env::var_os("KRAYUMI_HOME").expect("KRAYUMI_HOME: an empty temp dir");
    assert!(
        scratch_home(&PathBuf::from(&home)),
        "a temporary KRAYUMI_HOME"
    );
    use krayumi_native::settings;
    let mut s = State::demo();
    s.settings = settings::load();
    for id in ["deevad-liner", "aotz-040-marker", "deevad-airbrush"] {
        brushes::toggle_favourite(&mut s, id);
    }
    brushes::toggle_favourite(&mut s, "aotz-040-marker");
    assert!(brushes::is_favourite(&s, "deevad-liner"));
    assert!(!brushes::is_favourite(&s, "aotz-040-marker"));
    s.settings.per_brush_size = true;
    s.brush_scale = 3.0;
    s.panel.opacity = 40.0;
    brushes::pick(&mut s, "deevad-liner");
    s.brush_scale = 0.5;
    brushes::pick(&mut s, "deevad-2b-pencil");
    assert_eq!(
        s.brush_scale, 3.0,
        "each brush its own size (the current app's pp.app.brushSizes)"
    );
    for id in BRUSHES.iter().take(20).map(|b| b.id) {
        brushes::pick(&mut s, id);
    }
    brushes::pick(&mut s, "no-such-brush");
    settings::save(&s.settings);
    // (written on another thread: wait for it, up to 5 s)
    let mut back = settings::load();
    for _ in 0..100 {
        if !back.favourite_brushes.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        back = settings::load();
    }
    assert_eq!(
        back.favourite_brushes,
        vec!["deevad-liner", "deevad-airbrush"]
    );
    assert_eq!(back.recent_brushes.len(), settings::RECENT_BRUSHES);
    assert_eq!(
        back.recent_brushes[0], BRUSHES[19].id,
        "the last picked first"
    );
    assert!(!back.recent_brushes.iter().any(|r| r == "no-such-brush"));
    assert!(back.per_brush_size);
    let liner = back
        .brush_sizes
        .get("deevad-liner")
        .expect("the liner's size kept");
    assert_eq!(liner.size, 0.5);
    save(
        "b4q-kept.json",
        &serde_json::json!({"favourites": back.favourite_brushes, "recent": back.recent_brushes}),
    );
}

/// A KRAYUMI_HOME made for the run: under /tmp or a `target/` folder, never the user's own.
fn scratch_home(p: &std::path::Path) -> bool {
    p.starts_with("/tmp") || p.components().any(|c| c.as_os_str() == "target")
}
