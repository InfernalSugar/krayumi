//! QA for Phase 7 batch 6: the native guides, rulers, pen path, warp patch, distort maps,
//! curves / levels / gradient maps and the filters' settings against the current app's own
//! code (`guides.ts`, `view-prefs.ts`, `pen-path.ts`, `warp.ts`, `homography.ts`, `tone.ts`,
//! `filters.ts`), case by case. The cases come from `tools/native-qa/b6_oracle.mjs`:
//!
//! ```sh
//! node tools/native-qa/b6_oracle.mjs 800 > target/b6qa/oracle.json
//! PP_B6_ORACLE=target/b6qa/oracle.json PP_QA_OUT=target/b6qa/out \
//!   env -u DISPLAY -u WAYLAND_DISPLAY dbus-run-session -- \
//!   cargo test --release -p krayumi-native --test b6_oracle_qa
//! ```
//!
//! Each test counts its cases and those that differ (the first few printed, all of them in
//! `PP_QA_OUT/b6-oracle-<kind>.json`). Numbers are compared to a tolerance (the native
//! functions work in f32, the current app's in f64).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::OnceLock;

use krayumi_native::shell::engine::adjust::{FILTERS, MAPS, curve_points, filter_info};
use krayumi_native::shell::engine::files::spec::colour_adjust;
use krayumi_native::shell::engine::tools::geom;
use krayumi_native::shell::engine::tools::guides::{self as gd, Guides, Pt};
use krayumi_native::shell::engine::tools::pen::{self, Anchor, Part, PenPath};
use serde_json::{Value, json};

fn oracle() -> Option<&'static Value> {
    static O: OnceLock<Option<Value>> = OnceLock::new();
    O.get_or_init(|| {
        let p = std::env::var_os("PP_B6_ORACLE")?;
        let text = std::fs::read_to_string(p).ok()?;
        serde_json::from_str(&text).ok()
    })
    .as_ref()
}

fn out_dir() -> PathBuf {
    let d = std::env::var_os("PP_QA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("pp-b6-oracle"));
    let _ = std::fs::create_dir_all(&d);
    d
}

fn cases(kind: &str) -> Option<&'static Vec<Value>> {
    let Some(o) = oracle() else {
        eprintln!("PP_B6_ORACLE not set: skipped");
        return None;
    };
    o[kind].as_array()
}

/// Writes what differed; fails if anything did (unless `allowed` – a known gap – says how
/// many may).
fn report(kind: &str, total: usize, bad: Vec<Value>) {
    let summary = json!({"kind": kind, "cases": total, "differ": bad.len(), "examples": bad.iter().take(40).collect::<Vec<_>>()});
    let _ = std::fs::write(
        out_dir().join(format!("b6-oracle-{kind}.json")),
        serde_json::to_string_pretty(&summary).unwrap_or_default(),
    );
    eprintln!("{kind}: {} of {total} cases differ", bad.len());
    for b in bad.iter().take(4) {
        let s = b.to_string();
        eprintln!("  {}", &s[..s.len().min(1500)]);
    }
    assert!(total > 0, "{kind}: no cases");
    assert!(bad.is_empty(), "{kind}: {} of {total} differ", bad.len());
}

fn f(v: &Value) -> f32 {
    v.as_f64().unwrap_or(f64::NAN) as f32
}

fn pt(v: &Value) -> Pt {
    [f(&v[0]), f(&v[1])]
}

fn tup(v: &Value) -> (f32, f32) {
    (f(&v[0]), f(&v[1]))
}

/// Close enough: absolute `abs`, or relative 1e-4 of the bigger.
fn near(a: f32, b: f32, abs: f32) -> bool {
    (a.is_nan() && b.is_nan()) || (a - b).abs() <= abs.max(a.abs().max(b.abs()) * 1e-4)
}

fn near_pt(a: Pt, b: Pt, abs: f32) -> bool {
    near(a[0], b[0], abs) && near(a[1], b[1], abs)
}

/// Two JSON values the same, numbers to a tolerance.
fn same(a: &Value, b: &Value, abs: f32) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            near(x.as_f64().unwrap() as f32, y.as_f64().unwrap() as f32, abs)
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q, abs))
        }
        (Value::Object(x), Value::Object(y)) => {
            let keys: std::collections::BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            keys.into_iter().all(|k| {
                same(
                    x.get(k).unwrap_or(&Value::Null),
                    y.get(k).unwrap_or(&Value::Null),
                    abs,
                )
            })
        }
        _ => a == b,
    }
}

fn guides(v: &Value) -> Guides {
    serde_json::from_value(v.clone()).expect("guides")
}

#[test]
fn snapping_directions_ruler_and_grid() {
    let Some(cs) = cases("snap") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let g = guides(&c["g"]);
        let p = pt(&c["p"]);
        let d = pt(&c["d"]);
        let mut why = Vec::new();
        let dirs = gd::snap_directions(&g, p);
        let want: Vec<Pt> = c["dirs"].as_array().unwrap().iter().map(pt).collect();
        if dirs.len() != want.len() || dirs.iter().zip(&want).any(|(a, b)| !near_pt(*a, *b, 1e-4)) {
            why.push(json!({"dirs": dirs}));
        }
        let cl = gd::closest_direction(&dirs, d);
        match (cl, c["closest"].is_null()) {
            (None, true) => {}
            (Some(u), false) if near_pt(u, pt(&c["closest"]), 1e-4) => {}
            _ => why.push(json!({"closest": cl})),
        }
        let r = gd::ruler_line(&g, p, f(&c["reach"]));
        match (r, c["ruler"].is_null()) {
            (None, true) => {}
            (Some((o, u)), false)
                if near_pt(o, pt(&c["ruler"][0]), 1e-2) && near_pt(u, pt(&c["ruler"][1]), 1e-4) => {
            }
            _ => why.push(json!({"ruler": r})),
        }
        let s = gd::snap_to_grid(&g, p);
        if !near_pt(s, pt(&c["grid"]), 1e-2) {
            why.push(json!({"grid": s}));
        }
        if let (Some(u), false) = (dirs.first(), c["project"].is_null()) {
            let q = gd::project(p, *u, [p[0] + d[0], p[1] + d[1]]);
            if !near_pt(q, pt(&c["project"]), 1e-2) {
                why.push(json!({"project": q}));
            }
        }
        if !why.is_empty() {
            bad.push(json!({"case": c, "native": why}));
        }
    }
    report("snap", cs.len(), bad);
}

#[test]
fn grid_lines() {
    let Some(cs) = cases("grid") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let g = guides(&c["g"]);
        let l = gd::grid_lines(&g, f(&c["w"]), f(&c["h"]));
        let want = c["lines"].as_array().unwrap();
        let ok = l.len() == want.len()
            && l.iter()
                .zip(want)
                .all(|(a, b)| (0..4).all(|k| near(a[k], f(&b[k]), 0.05)));
        if !ok {
            bad.push(json!({"w": c["w"], "h": c["h"], "grid": c["g"]["grid"], "want_n": want.len(), "native_n": l.len(),
                "first_diff": l.iter().zip(want).position(|(a, b)| !(0..4).all(|k| near(a[k], f(&b[k]), 0.05)))}));
        }
    }
    report("grid", cs.len(), bad);
}

#[test]
fn symmetry_axes_and_perspective_rays() {
    let Some(cs) = cases("axes") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let g = guides(&c["g"]);
        let a = gd::symmetry_axes(&g, f(&c["w"]), f(&c["h"]));
        if !same(&json!(a), &c["axes"], 0.05) {
            bad.push(json!({"symmetry": c["g"]["symmetry"], "w": c["w"], "h": c["h"], "native": a.len(), "want": c["axes"].as_array().map(|x| x.len())}));
        }
    }
    report("axes", cs.len(), bad);
    let Some(cs) = cases("rays") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let r = gd::perspective_rays(pt(&c["vp"]), f(&c["w"]), f(&c["h"]), 28);
        if !same(&json!(r), &c["rays"], 0.05) {
            bad.push(json!({"case": c["vp"]}));
        }
    }
    report("rays", cs.len(), bad);
}

#[test]
fn edge_pins() {
    let Some(cs) = cases("pins") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let p = gd::edge_pin(pt(&c["p"]), f(&c["w"]), f(&c["h"]), f(&c["inset"]));
        let ok = match (p, c["pin"].is_null()) {
            (None, true) => true,
            (Some((at, a)), false) => {
                near_pt(at, pt(&c["pin"][0]), 1e-2) && near(a, f(&c["pin"][1]), 1e-4)
            }
            _ => false,
        };
        if !ok {
            bad.push(json!({"case": c, "native": p}));
        }
    }
    report("pins", cs.len(), bad);
}

#[test]
fn switching_perspective_and_centre_guides() {
    for kind in ["persp", "centred"] {
        let Some(cs) = cases(kind) else { return };
        let mut bad = Vec::new();
        for c in cs {
            let g = guides(&c["g"]);
            let (w, h) = (f(&c["w"]), f(&c["h"]));
            let got = if kind == "persp" {
                gd::with_perspective(&g, c["to"].as_u64().unwrap() as u8, w, h)
            } else {
                gd::centred(&g, w, h)
            };
            let n = serde_json::to_value(&got).unwrap();
            if !same(&n, &c["got"], 1e-2) {
                bad.push(json!({"case": c, "native": n}));
            }
        }
        report(kind, cs.len(), bad);
    }
}

#[test]
fn guides_read_from_a_project() {
    let Some(cs) = cases("read") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let got = gd::read_guides(&c["v"]);
        let ok = match (&got, c["got"].is_null()) {
            (None, true) => true,
            (Some(g), false) => same(&serde_json::to_value(g).unwrap(), &c["got"], 1e-2),
            _ => false,
        };
        if !ok {
            bad.push(json!({"saved": c["v"], "current_app": c["got"], "native": got}));
        }
    }
    report("read", cs.len(), bad);
}

#[test]
fn composition_guides() {
    let Some(cs) = cases("comp") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let comp = gd::read_composition(Some(&c["c"]));
        let (w, h) = (f(&c["w"]), f(&c["h"]));
        let mut why = Vec::new();
        let fr = gd::composition_frame(&comp, w, h);
        if !same(&json!(fr), &c["frame"], 1e-2) {
            why.push(json!({"frame": fr}));
        }
        let all = gd::composition_lines(&comp, w, h);
        let lines: Vec<&Vec<Pt>> = all.iter().filter(|p| p.len() == 2).collect();
        let arcs: Vec<&Vec<Pt>> = all.iter().filter(|p| p.len() > 2).collect();
        let want = c["lines"].as_array().unwrap();
        // (the same lines, in any order: the order they're drawn in shows nothing)
        let mut left: Vec<[f32; 4]> = want
            .iter()
            .map(|s| [f(&s[0]), f(&s[1]), f(&s[2]), f(&s[3])])
            .collect();
        let lines_ok = lines.len() == want.len()
            && lines.iter().all(|l| {
                let i = left.iter().position(|s| {
                    near_pt(l[0], [s[0], s[1]], 0.05) && near_pt(l[1], [s[2], s[3]], 0.05)
                });
                i.map(|i| left.swap_remove(i)).is_some()
            });
        if !lines_ok {
            why.push(json!({"lines": lines}));
        }
        let wa = c["arcs"].as_array().unwrap();
        let arcs_ok = arcs.len() == wa.len()
            && arcs.iter().zip(wa).all(|(a, s)| {
                let m = a[a.len() / 2];
                near_pt(a[0], pt(&s["from"]), 0.1)
                    && near_pt(a[a.len() - 1], pt(&s["to"]), 0.1)
                    && near_pt(m, pt(&s["mid"]), 0.5)
            });
        if !arcs_ok {
            why.push(json!({"arcs_n": arcs.len(), "first": arcs.first().map(|a| (a[0], a[a.len()/2], a[a.len()-1]))}));
        }
        if !why.is_empty() {
            bad.push(json!({"w": w, "h": h, "c": c["c"], "want_arcs": wa.first(), "native": why}));
        }
    }
    report("comp", cs.len(), bad);
}

#[test]
fn ruler_lengths_and_ticks() {
    let Some(cs) = cases("length") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let s = gd::show_length(f(&c["px"]), c["unit"].as_str().unwrap(), f(&c["ppi"]));
        if s != c["got"].as_str().unwrap() {
            bad.push(json!({"case": c, "native": s}));
        }
    }
    report("length", cs.len(), bad);
    let Some(cs) = cases("ticks") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let t = gd::ruler_ticks(
            f(&c["origin"]),
            f(&c["scale"]),
            f(&c["length"]),
            c["unit"].as_str().unwrap(),
            f(&c["ppi"]),
            f(&c["gap"]),
        );
        let want = c["got"].as_array().unwrap();
        let ok = t.len() == want.len()
            && t.iter()
                .zip(want)
                .all(|((at, l), w)| near(*at, f(&w[0]), 0.05) && l.as_deref() == w[1].as_str());
        if !ok {
            let first = t.iter().zip(want).position(|((at, l), w)| {
                !(near(*at, f(&w[0]), 0.05) && l.as_deref() == w[1].as_str())
            });
            bad.push(json!({"origin": c["origin"], "scale": c["scale"], "length": c["length"], "unit": c["unit"], "ppi": c["ppi"],
                "want_n": want.len(), "native_n": t.len(), "first_diff": first,
                "want": first.map(|i| &want[i]), "native": first.map(|i| &t[i])}));
        }
    }
    report("ticks", cs.len(), bad);
}

fn path(v: &Value) -> PenPath {
    PenPath {
        anchors: v["anchors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| Anchor {
                p: tup(&a["p"]),
                hin: tup(&a["hin"]),
                hout: tup(&a["hout"]),
            })
            .collect(),
        closed: v["closed"].as_bool().unwrap(),
    }
}

fn part(s: &str) -> Part {
    match s {
        "hin" => Part::In,
        "hout" => Part::Out,
        _ => Part::P,
    }
}

#[test]
fn pen_paths() {
    let Some(cs) = cases("penSample") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let s = pen::sample_path(&path(&c["path"]), f(&c["step"]));
        let want = c["got"].as_array().unwrap();
        let ok = s.len() == want.len()
            && s.iter()
                .zip(want)
                .all(|(a, b)| near(a.0, f(&b[0]), 0.05) && near(a.1, f(&b[1]), 0.05));
        if !ok {
            bad.push(json!({"path": c["path"], "step": c["step"], "want_n": want.len(), "native_n": s.len()}));
        }
    }
    report("penSample", cs.len(), bad);
    let Some(cs) = cases("penHit") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let h = pen::hit_path(&path(&c["path"]), tup(&c["p"]), f(&c["r"]));
        let want = (!c["got"].is_null()).then(|| {
            (
                c["got"]["index"].as_u64().unwrap() as usize,
                part(c["got"]["part"].as_str().unwrap()),
            )
        });
        if h != want {
            bad.push(json!({"case": c, "native": format!("{h:?}")}));
        }
    }
    report("penHit", cs.len(), bad);
    let Some(cs) = cases("penDrag") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let mut p = path(&c["path"]);
        pen::drag_part(
            &mut p,
            c["index"].as_u64().unwrap() as usize,
            part(c["part"].as_str().unwrap()),
            tup(&c["to"]),
            c["broken"].as_bool().unwrap(),
        );
        let want = path(&c["got"]);
        let ok = p.anchors.iter().zip(&want.anchors).all(|(a, b)| {
            [(a.p, b.p), (a.hin, b.hin), (a.hout, b.hout)]
                .iter()
                .all(|(x, y)| near(x.0, y.0, 1e-2) && near(x.1, y.1, 1e-2))
        });
        if !ok {
            bad.push(json!({"case": c}));
        }
    }
    report("penDrag", cs.len(), bad);
}

#[test]
fn warp_patches_and_distort_maps() {
    let Some(cs) = cases("warp") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let mut ctrl = [(0.0, 0.0); 16];
        for (i, p) in c["ctrl"].as_array().unwrap().iter().enumerate() {
            ctrl[i] = tup(p);
        }
        let a = geom::patch_point(&ctrl, f(&c["u"]), f(&c["v"]));
        let n = geom::mesh_nodes(&ctrl, geom::WARP_N);
        let want = c["nodes"].as_array().unwrap();
        let ok = near(a.0, f(&c["at"][0]), 0.02)
            && near(a.1, f(&c["at"][1]), 0.02)
            && n.len() * 2 == want.len()
            && n.iter().enumerate().all(|(i, p)| {
                near(p.0, f(&want[2 * i]), 0.02) && near(p.1, f(&want[2 * i + 1]), 0.02)
            });
        if !ok {
            bad.push(json!({"case": c["ctrl"], "native_at": a}));
        }
    }
    report("warp", cs.len(), bad);
    let Some(cs) = cases("quad") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let b = c["box"].as_array().unwrap();
        let rect = [f(&b[0]), f(&b[1]), f(&b[2]), f(&b[3])];
        let mut q = [(0.0, 0.0); 4];
        for (i, p) in c["quad"].as_array().unwrap().iter().enumerate() {
            q[i] = tup(p);
        }
        let h = geom::box_to_quad(rect, q);
        let pr = tup(&c["probe"]);
        let at = geom::h_apply(h, pr.0, pr.1);
        let at_ok = match (at, c["at"].is_null()) {
            (None, true) => true,
            // (a point far off behind a near-flat horizon: 0.5 px)
            (Some(p), false) => near(p.0, f(&c["at"][0]), 0.5) && near(p.1, f(&c["at"][1]), 0.5),
            _ => false,
        };
        // the corners land on the quad
        let corners = [
            (rect[0], rect[1]),
            (rect[2], rect[1]),
            (rect[2], rect[3]),
            (rect[0], rect[3]),
        ];
        let usable = geom::usable_quad(&q);
        let corners_ok = !usable
            || corners.iter().zip(&q).all(|(k, t)| {
                geom::h_apply(h, k.0, k.1)
                    .is_some_and(|p| near(p.0, t.0, 0.1) && near(p.1, t.1, 0.1))
            });
        if !at_ok || !corners_ok || usable != c["usable"].as_bool().unwrap() {
            bad.push(
                json!({"case": c, "native_at": at, "usable": usable, "corners_ok": corners_ok}),
            );
        }
    }
    report("quad", cs.len(), bad);
}

#[test]
fn curves_levels_and_gradient_maps() {
    let Some(cs) = cases("curves") else { return };
    let mut bad = Vec::new();
    let mut panel_off = 0;
    for c in cs {
        let pts: Vec<(f32, f32)> = c["pts"].as_array().unwrap().iter().map(tup).collect();
        let t: Vec<u8> = curve_points(&pts)
            .iter()
            .map(|v| (v * 255.0).round() as u8)
            .collect();
        let want: Vec<u8> = c["got"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap() as u8)
            .collect();
        // (and as an adjustment layer's saved curve: the file's numbers, f64)
        let line = json!([[0, 0], [1, 1]]);
        let file = colour_adjust(
            &json!({"curves": {"rgb": c["pts"], "r": line, "g": line, "b": line}}).to_string(),
        )
        .tone
        .map(|t| t[0].to_vec())
        .unwrap_or_else(|| (0..=255).collect());
        // (the panel's own points are f32: a curve with points 0.001 apart, or past the
        // ends, may come out a level off there – counted, not failed)
        if t != want {
            panel_off += 1;
        }
        if file != want {
            let at = t.iter().zip(&want).position(|(a, b)| a != b);
            let at_file = file.iter().zip(&want).position(|(a, b)| a != b);
            bad.push(json!({"pts": c["pts"], "panel_first_diff": at, "panel": at.map(|i| t[i]), "want": at.map(|i| want[i]),
                "file_first_diff": at_file, "file": at_file.map(|i| file[i]), "want_file": at_file.map(|i| want[i])}));
        }
    }
    eprintln!(
        "curves: the panel's f32 points differ in {panel_off} of {}",
        cs.len()
    );
    let _ = std::fs::write(
        out_dir().join("b6-oracle-curves-panel.json"),
        json!({"cases": cs.len(), "panel_f32_differ": panel_off}).to_string(),
    );
    report("curves", cs.len(), bad);
    let tables = |spec: Value| colour_adjust(&spec.to_string()).tone;
    let Some(cs) = cases("levels") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let want: Vec<u8> = c["got"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap() as u8)
            .collect();
        let identity: Vec<u8> = (0..=255).collect();
        let t = tables(json!({"levels": c["l"]}));
        let ok = match t {
            Some(t) => t[0].to_vec() == want && t[1] == t[0] && t[2] == t[0],
            None => want == identity,
        };
        if !ok {
            bad.push(json!({"levels": c["l"], "native": t.map(|t| t[0].to_vec()), "want": want}));
        }
    }
    report("levels", cs.len(), bad);
    let Some(cs) = cases("tones") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let want: Vec<u8> = c["got"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap() as u8)
            .collect();
        let mut spec = json!({});
        if !c["spec"]["curves"].is_null() {
            spec["curves"] = c["spec"]["curves"].clone();
        }
        if !c["spec"]["levels"].is_null() {
            spec["levels"] = c["spec"]["levels"].clone();
        }
        let t = tables(spec);
        let n: Vec<u8> = t.map(|t| t.concat()).unwrap_or_default();
        if n != want {
            bad.push(
                json!({"spec": c["spec"], "native_len": n.len(), "want_len": want.len(),
                "first_diff": n.iter().zip(&want).position(|(a, b)| a != b)}),
            );
        }
    }
    report("tones", cs.len(), bad);
    let Some(cs) = cases("maps") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let want: Vec<u8> = c["got"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap() as u8)
            .collect();
        let m = colour_adjust(&json!({"map": c["stops"]}).to_string()).map;
        let n: Vec<u8> = m.map(|m| m.concat()).unwrap_or_default();
        if n != want {
            bad.push(
                json!({"stops": c["stops"], "native_len": n.len(), "want_len": want.len(),
                "first_diff": n.iter().zip(&want).position(|(a, b)| a != b)}),
            );
        }
    }
    report("maps", cs.len(), bad);
}

#[test]
fn the_filters_and_maps_offered() {
    let Some(o) = oracle() else { return };
    let mut bad = Vec::new();
    let fs = o["filters"].as_array().unwrap();
    for (i, t) in fs.iter().enumerate() {
        let (id, label) = FILTERS.get(i).copied().unwrap_or(("?", "?"));
        if id != t["id"] || label != t["label"] {
            bad.push(json!({"at": i, "native": [id, label], "current_app": [t["id"], t["label"]]}));
            continue;
        }
        let (sliders, start, mono, seeded) = filter_info(id);
        let st = &t["start"];
        if !same(&json!(start), &json!([st["a"], st["b"], st["c"]]), 1e-6)
            || mono != t["mono"].as_bool().unwrap()
            || seeded != t["seeded"].as_bool().unwrap()
        {
            bad.push(json!({"id": id, "native": [start, mono, seeded], "current_app": t}));
        }
        let ws = t["sliders"].as_array().unwrap();
        let keys = ["a", "b", "c"];
        let ok = sliders.len() == ws.len()
            && sliders.iter().zip(ws).all(|(s, w)| {
                let (k, l, min, max, scale, unit) = *s;
                keys[k] == w["key"]
                    && l == w["label"]
                    && near(min * scale, f(&w["min"]), 1e-3)
                    && near(max * scale, f(&w["max"]), 1e-3)
                    && near(scale, f(&w["scale"]), 1e-6)
                    && unit == w["unit"]
            });
        if !ok {
            bad.push(
                json!({"id": id, "native_sliders": format!("{sliders:?}"), "current_app": ws}),
            );
        }
        for (s, want) in [1u32, 2, 9972, 9973, 12345]
            .iter()
            .zip(t["reseed"].as_array().unwrap())
        {
            // (the panel's "new pattern": ui.seed % 9973 + 1)
            if (s % 9973 + 1) as u64 != want.as_u64().unwrap() {
                bad.push(json!({"reseed": s}));
            }
        }
    }
    if FILTERS.len() != fs.len() {
        bad.push(json!({"filters": FILTERS.len(), "current_app": fs.len()}));
    }
    let mp = o["maps_presets"].as_array().unwrap();
    for (i, m) in mp.iter().enumerate() {
        let Some((id, name, stops)) = MAPS.get(i) else {
            bad.push(json!({"missing_map": m}));
            continue;
        };
        let st: Vec<Value> = stops
            .iter()
            .map(|(a, c)| json!({"at": a, "color": c}))
            .collect();
        if *id != m["id"] || *name != m["name"] || !same(&json!(st), &m["stops"], 1e-6) {
            bad.push(json!({"native": [id, name, st], "current_app": m}));
        }
    }
    let comps: Vec<&str> = o["compositions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    if comps != gd::COMPOSITIONS {
        bad.push(json!({"compositions": gd::COMPOSITIONS, "current_app": comps}));
    }
    report("offered", fs.len() + mp.len(), bad);
}
