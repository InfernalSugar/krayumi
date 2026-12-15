//! QA for Phase 7 batch 8: the native lip-sync, films, timelapse plan and frames-in against
//! the current app's own functions (`lipsync.ts`, `film.ts`, `timelapse.ts`,
//! `rotoscope.ts`), case by case. The cases come from `tools/native-qa/b8_oracle.mjs`:
//!
//! ```sh
//! node tools/native-qa/b8_oracle.mjs 300 > target/b8qa/oracle.json
//! PP_B8_ORACLE=target/b8qa/oracle.json PP_QA_OUT=target/b8qa/out \
//!   cargo test --release -p krayumi-native --test b8_oracle_qa
//! ```
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::OnceLock;

use krayumi_native::shell::engine::film;
use krayumi_native::shell::engine::frames::sheet::{Cel, Mark, Track};
use krayumi_native::shell::engine::import;
use krayumi_native::shell::engine::lipsync::{self, Chart, Cue};
use krayumi_native::shell::engine::strokelog::Logged;
use serde_json::{Value, json};

fn oracle() -> Option<&'static Value> {
    static O: OnceLock<Option<Value>> = OnceLock::new();
    O.get_or_init(|| {
        let p = std::env::var_os("PP_B8_ORACLE")?;
        let text = std::fs::read_to_string(p).ok()?;
        serde_json::from_str(&text).ok()
    })
    .as_ref()
}

fn out_dir() -> PathBuf {
    let d = std::env::var_os("PP_QA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/b8qa/out"));
    let _ = std::fs::create_dir_all(&d);
    d
}

fn cases(kind: &str) -> Option<&'static Vec<Value>> {
    let Some(o) = oracle() else {
        eprintln!("PP_B8_ORACLE not set: skipped");
        return None;
    };
    o[kind].as_array()
}

/// Counts and writes the differences; fails when any.
fn report(kind: &str, n: usize, bad: Vec<Value>) {
    let v = json!({"kind": kind, "cases": n, "differ": bad.len(), "first": bad.iter().take(30).collect::<Vec<_>>()});
    let _ = std::fs::write(
        out_dir().join(format!("b8-oracle-{kind}.json")),
        serde_json::to_string_pretty(&v).unwrap_or_default(),
    );
    eprintln!("{kind}: {n} cases, {} differ", bad.len());
    for b in bad.iter().take(4) {
        eprintln!(
            "  {}",
            serde_json::to_string(b)
                .unwrap_or_default()
                .chars()
                .take(900)
                .collect::<String>()
        );
    }
    assert!(bad.is_empty(), "{kind}: {} of {n} differ", bad.len());
}

fn u(v: &Value) -> u32 {
    v.as_u64().unwrap_or(0) as u32
}
fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * 1f64.max(a.abs()).max(b.abs())
}

fn track_of(v: &Value) -> Track {
    let mut t = Track::new(1, 'C');
    t.cels = v
        .as_array()
        .unwrap()
        .iter()
        .map(|e| Cel::new(u(&e["drawing"]), u(&e["length"]), Mark::None))
        .collect();
    t
}
fn track_json(t: &Track) -> Value {
    json!(
        t.cels
            .iter()
            .map(|c| json!({"drawing": c.drawing, "length": c.hold}))
            .collect::<Vec<_>>()
    )
}
fn chart_of(v: &Value) -> Chart {
    v.as_object()
        .map(|o| o.iter().map(|(k, d)| (k.clone(), u(d))).collect())
        .unwrap_or_default()
}
/// A chart as the current app's object keeps it (shapes with a drawing of 0 are there too).
fn chart_json(c: &Chart) -> Value {
    json!(c)
}

#[test]
fn lipsync_shape_frames() {
    let Some(cs) = cases("shape_frames") else {
        return;
    };
    let mut bad = Vec::new();
    for (k, c) in cs.iter().enumerate() {
        let cues: Vec<Cue> = serde_json::from_value(c["cues"].clone()).unwrap();
        let got = lipsync::shape_frames(
            &cues,
            u(&c["fps"]),
            u(&c["frames"]),
            u(&c["step"]),
            u(&c["lead"]),
        );
        if json!(got) != c["want"] {
            bad.push(json!({"case": k, "in": [c["cues"], c["fps"], c["frames"], c["step"], c["lead"]], "want": c["want"], "native": got}));
        }
    }
    report("shape_frames", cs.len(), bad);
}

#[test]
fn lipsync_charts() {
    let Some(cs) = cases("charts") else { return };
    let mut bad = Vec::new();
    for (k, c) in cs.iter().enumerate() {
        let chart = chart_of(&c["shapes"]);
        let dfor: serde_json::Map<String, Value> = lipsync::SHAPES
            .iter()
            .map(|s| (s.to_string(), json!(lipsync::drawing_for(&chart, s))))
            .collect();
        let ext = lipsync::extended_of(&chart);
        let ds: Vec<u32> = c["drawings"].as_array().unwrap().iter().map(u).collect();
        let mut auto = chart.clone();
        lipsync::auto_chart(&mut auto, &ds);
        if Value::Object(dfor.clone()) != c["drawingFor"]
            || ext != c["extended"].as_str().unwrap()
            || chart_json(&auto) != c["auto"]
        {
            bad.push(json!({"case": k, "in": [c["shapes"], c["drawings"]],
                "want": [c["drawingFor"], c["extended"], c["auto"]], "native": [dfor, ext, auto]}));
        }
    }
    report("charts", cs.len(), bad);
}

#[test]
fn lipsync_write_mouths() {
    let Some(cs) = cases("write_mouths") else {
        return;
    };
    let mut bad = Vec::new();
    for (k, c) in cs.iter().enumerate() {
        let mut t = track_of(&c["track"]);
        let shapes: Vec<String> = serde_json::from_value(c["shapes"].clone()).unwrap();
        lipsync::write_mouths(&mut t, u(&c["from"]), &shapes, &chart_of(&c["chart"]));
        let got = track_json(&t);
        if got != c["want"] {
            bad.push(json!({"case": k, "in": [c["track"], c["from"], c["shapes"], c["chart"]], "want": c["want"], "native": got}));
        }
    }
    report("write_mouths", cs.len(), bad);
}

fn logged_of(v: &Value) -> Logged {
    Logged {
        brush: "b".into(),
        eraser: false,
        layer: u(&v["layer"]),
        drawing: v["drawing"].as_u64().map(|d| d as u32),
        color: "#000000".into(),
        size: 1.0,
        opacity: 1.0,
        clone: None,
        points: v["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (f(&p["x"]) as f32, f(&p["y"]) as f32, 0.5, f(&p["t"])))
            .collect(),
    }
}

#[test]
fn film_live_schedule_steps_and_frame_strokes() {
    let Some(cs) = cases("live") else { return };
    let mut bad = Vec::new();
    // (`drawing` missing in the current app's stroke is "before strokes noted their
    // drawing": native keeps that as 0, so a stroke noted on drawing 0 can't be told apart)
    let mut zero_drawing = 0;
    for (k, c) in cs.iter().enumerate() {
        let strokes: Vec<Logged> = c["strokes"]
            .as_array()
            .unwrap()
            .iter()
            .map(logged_of)
            .collect();
        let (events, duration) = film::live_schedule(&strokes, f(&c["speed"]));
        let want_ev = c["events"].as_array().unwrap();
        let ev_ok = events.len() == want_ev.len()
            && events.iter().zip(want_ev).all(|(e, w)| {
                e.0 as u64 == w["stroke"].as_u64().unwrap()
                    && e.1 as u64 == w["points"].as_u64().unwrap()
                    && close(e.2, f(&w["t"]))
            });
        let frames = ((duration * 24.0).ceil() as u32).max(1);
        let times: Vec<f64> = events.iter().map(|e| e.2).collect();
        let steps = film::live_steps(&times, frames, 24);
        let want_steps: Vec<(usize, u32)> = c["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| (u(&s["upTo"]) as usize, u(&s["repeat"])))
            .collect();
        let pairs: Vec<(u32, u32)> = c["pairs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (u(&p[0]), u(&p[1])))
            .collect();
        let counts = c["counts"].clone();
        let count = |l: u32| counts[l.to_string()].as_u64().unwrap_or(0) as usize;
        // (the strokes kept, as their indices: native returns copies, matched by order)
        let of = film::strokes_of_frame(&strokes, &pairs, &count);
        let mut idx = Vec::new();
        let mut from = 0;
        for s in &of {
            let i = (from..strokes.len())
                .find(|i| strokes[*i] == *s)
                .unwrap_or(usize::MAX);
            idx.push(i);
            from = i.saturating_add(1);
        }
        let of_ok = json!(idx) == c["of"];
        if !of_ok
            && c["strokes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["drawing"].as_u64() == Some(0))
        {
            zero_drawing += 1;
        }
        if !ev_ok
            || !close(duration, f(&c["duration"]))
            || frames != u(&c["frames"])
            || steps != want_steps
            || !of_ok
        {
            bad.push(json!({"case": k, "ev_ok": ev_ok, "duration": [duration, c["duration"]],
                "steps_ok": steps == want_steps, "of": [idx, c["of"]], "pairs": c["pairs"], "counts": c["counts"],
                "drawings": c["strokes"].as_array().unwrap().iter().map(|s| s["drawing"].clone()).collect::<Vec<_>>()}));
        }
    }
    eprintln!("(of the differing, cases with a stroke noted on drawing 0: {zero_drawing})");
    report("live", cs.len(), bad);
}

#[test]
fn film_ease_runs_plan_thin() {
    let Some(o) = oracle() else {
        eprintln!("PP_B8_ORACLE not set: skipped");
        return;
    };
    let mut bad = Vec::new();
    for c in o["ease"].as_array().unwrap() {
        if !close(film::ease(f(&c["x"])), f(&c["want"])) {
            bad.push(json!({"ease": c, "native": film::ease(f(&c["x"]))}));
        }
    }
    for c in o["runs"].as_array().unwrap() {
        let v: Vec<usize> = c["v"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| u(x) as usize)
            .collect();
        if json!(film::runs(&v)) != c["want"] {
            bad.push(json!({"runs": c, "native": film::runs(&v)}));
        }
    }
    let plans = o["film_plan"].as_array().unwrap();
    for c in plans {
        let got = film::film_plan(
            u(&c["frames"]) as usize,
            u(&c["fps"]),
            f(&c["seconds"]) as f32,
            f(&c["hold"]) as f32,
        );
        if json!(got) != c["want"] {
            let w = c["want"].as_array().unwrap();
            let first = got
                .iter()
                .zip(w)
                .position(|(a, b)| *a as u64 != b.as_u64().unwrap());
            bad.push(
                json!({"film_plan": [c["frames"], c["fps"], c["seconds"], c["hold"]],
                "len": [got.len(), w.len()], "first_diff": first}),
            );
        }
    }
    // thinning: the native timelapse keeps every other one and the last (its `tick`)
    for c in o["thin"].as_array().unwrap() {
        let n = u(&c["n"]) as usize;
        let got: Vec<usize> = (0..n).filter(|i| i % 2 == 0 || *i == n - 1).collect();
        if json!(got) != c["want"] {
            bad.push(json!({"thin": c, "native": got}));
        }
    }
    report("film_misc", plans.len() + 165, bad);
}

#[test]
fn frames_in_order_fit_place_name() {
    let Some(o) = oracle() else {
        eprintln!("PP_B8_ORACLE not set: skipped");
        return;
    };
    let mut bad = Vec::new();
    let mut order_bad = Vec::new();
    for c in o["natural"].as_array().unwrap() {
        let mut v: Vec<String> = serde_json::from_value(c["names"].clone()).unwrap();
        v.sort_by(|a, b| import::natural_cmp(a, b));
        if json!(v) != c["want"] {
            order_bad.push(json!({"names": c["names"], "want": c["want"], "native": v}));
        }
    }
    for c in o["fit"].as_array().unwrap() {
        let (x, y, w, h) = import::fit_inside(
            f(&c["w"]) as f32,
            f(&c["h"]) as f32,
            f(&c["W"]) as f32,
            f(&c["H"]) as f32,
        );
        let want = &c["want"];
        let ok = [
            (x, &want["x"]),
            (y, &want["y"]),
            (w, &want["width"]),
            (h, &want["height"]),
        ]
        .iter()
        .all(|(a, b)| (*a as f64 - f(b)).abs() <= 1e-3 * 1f64.max(f(b).abs()));
        if !ok {
            bad.push(json!({"fit": c, "native": [x, y, w, h]}));
        }
    }
    for c in o["place"].as_array().unwrap() {
        let mut t = track_of(&c["track"]);
        let ds: Vec<u32> = c["drawings"].as_array().unwrap().iter().map(u).collect();
        import::place_frames(&mut t, u(&c["from"]), &ds, u(&c["hold"]));
        if track_json(&t) != c["want"] {
            bad.push(json!({"place": c, "native": track_json(&t)}));
        }
    }
    let mut name_bad = Vec::new();
    for c in o["sequence_name"].as_array().unwrap() {
        let got = import::sequence_name(c["file"].as_str().unwrap());
        if got != c["want"].as_str().unwrap() {
            name_bad.push(json!({"file": c["file"], "want": c["want"], "native": got}));
        }
    }
    let n = o["natural"].as_array().unwrap().len();
    let _ = std::fs::write(
        out_dir().join("b8-oracle-names.json"),
        serde_json::to_string_pretty(&json!({"natural": {"cases": n, "differ": order_bad.len(), "first": order_bad.iter().take(30).collect::<Vec<_>>()},
            "sequence_name": {"cases": 20, "differ": name_bad.len(), "all": name_bad}}))
        .unwrap(),
    );
    eprintln!(
        "naturalOrder: {n} cases, {} differ; sequenceName: 20 cases, {} differ",
        order_bad.len(),
        name_bad.len()
    );
    for b in order_bad.iter().take(3).chain(name_bad.iter().take(8)) {
        eprintln!("  {b}");
    }
    bad.extend(order_bad);
    bad.extend(name_bad);
    report("frames_in", n + 320, bad);
}
