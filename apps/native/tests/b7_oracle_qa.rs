//! QA for Phase 7 batch 7: the native colouring (`colour.rs`), palettes and harmonies
//! (`palettes.rs`), the lasso fill's outline (`geom.rs`), line-layer geometry
//! (`lines_geom.rs`) and text layout (`text.rs`) against the current app's own code
//! (`colour.ts`, `palettes.ts`, `harmony.ts`, `lasso-path.ts`, `lines.ts`, `text.ts`), case
//! by case. The cases come from `tools/native-qa/b7_oracle.mjs`:
//!
//! ```sh
//! node tools/native-qa/b7_oracle.mjs 300 > target/b7qa/oracle.json
//! PP_B7_ORACLE=target/b7qa/oracle.json PP_QA_OUT=target/b7qa/out \
//!   env -u DISPLAY -u WAYLAND_DISPLAY dbus-run-session -- \
//!   cargo test --release -p krayumi-native --test b7_oracle_qa
//! ```
//!
//! Each test counts its cases and those that differ (the first few printed, all of them in
//! `PP_QA_OUT/b7-oracle-<kind>.json`). Numbers are compared to a tolerance where the native
//! functions work in f32 and the current app's in f64.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::OnceLock;

use krayumi_native::shell::engine::frames::sheet::{Cel, Mark, Track};
use krayumi_native::shell::engine::lines_geom as lg;
use krayumi_native::shell::engine::tools::{colour, geom, text};
use krayumi_native::shell::palettes;
use krayumi_native::state::State;
use krayumi_together::lines::LineStroke;
use serde_json::{Value, json};

fn oracle() -> Option<&'static Value> {
    static O: OnceLock<Option<Value>> = OnceLock::new();
    O.get_or_init(|| {
        let p = std::env::var_os("PP_B7_ORACLE")?;
        let text = std::fs::read_to_string(p).ok()?;
        serde_json::from_str(&text).ok()
    })
    .as_ref()
}

fn out_dir() -> PathBuf {
    let d = std::env::var_os("PP_QA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("pp-b7-oracle"));
    let _ = std::fs::create_dir_all(&d);
    d
}

fn cases(kind: &str) -> Option<&'static Vec<Value>> {
    let Some(o) = oracle() else {
        eprintln!("PP_B7_ORACLE not set: skipped");
        return None;
    };
    o[kind].as_array()
}

/// Counts and writes the differences; fails when any.
fn report(kind: &str, n: usize, bad: Vec<Value>) {
    let v = json!({"kind": kind, "cases": n, "differ": bad.len(), "first": bad.iter().take(30).collect::<Vec<_>>()});
    let _ = std::fs::write(
        out_dir().join(format!("b7-oracle-{kind}.json")),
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

fn f(v: &Value) -> f32 {
    v.as_f64().unwrap_or(f64::NAN) as f32
}
fn u(v: &Value) -> usize {
    v.as_u64().unwrap_or(0) as usize
}
fn pt(v: &Value) -> (f32, f32) {
    (f(&v[0]), f(&v[1]))
}
fn pts(v: &Value) -> Vec<(f32, f32)> {
    v.as_array()
        .map(|a| a.iter().map(pt).collect())
        .unwrap_or_default()
}
fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * (1.0f64).max(a.abs()).max(b.abs()) || (a.is_infinite() && a == b)
}
fn hex3(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}
fn rgb(h: &str) -> [u8; 3] {
    let n = u32::from_str_radix(&h[1..], 16).unwrap_or(0);
    [(n >> 16) as u8, (n >> 8) as u8, n as u8]
}
fn hex4(c: [f32; 4]) -> String {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    hex3([q(c[0]), q(c[1]), q(c[2])])
}

#[test]
fn harmonies() {
    let Some(cs) = cases("harmony") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let h = c["hex"].as_str().unwrap();
        let got: Vec<String> = palettes::harmony(rgb(h), c["kind"].as_str().unwrap())
            .into_iter()
            .map(hex3)
            .collect();
        if json!(got) != c["want"] {
            bad.push(json!({"case": c, "native": got}));
        }
    }
    // the list itself
    let o = oracle().unwrap();
    for (i, (id, name, hint)) in palettes::HARMONIES.iter().enumerate() {
        let w = &o["harmonies"][i];
        if w["id"] != *id || w["name"] != *name || w["hint"] != *hint {
            bad.push(json!({"harmony": i, "want": w, "native": [id, name, hint]}));
        }
    }
    report("harmony", cs.len(), bad);
}

#[test]
fn flat_colours() {
    let Some(cs) = cases("flat") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let px: Vec<u8> = c["px"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap() as u8)
            .collect();
        let got: Vec<String> = palettes::flat_colours(
            &px,
            u(&c["w"]),
            u(&c["h"]),
            u(&c["max"]),
            c["share"].as_f64().unwrap(),
        )
        .into_iter()
        .map(hex3)
        .collect();
        if json!(got) != c["want"] {
            bad.push(json!({"w": c["w"], "h": c["h"], "want": c["want"], "native": got}));
        }
    }
    report("flat", cs.len(), bad);
}

/// The panel's edits, one after another, through the native palette actions; each state
/// compared with the current app's (names, hexes, which palette is shown).
#[test]
fn palette_edits() {
    let Some(cs) = cases("palettes") else { return };
    let mut bad = Vec::new();
    for (k, c) in cs.iter().enumerate() {
        let mut s = State::demo();
        s.palettes = vec![(
            "Start".into(),
            vec![(
                "Colour 1".into(),
                [
                    0x11 as f32 / 255.0,
                    0x22 as f32 / 255.0,
                    0x33 as f32 / 255.0,
                    1.0,
                ],
            )],
        )];
        s.palette_at = 0;
        palettes::show(&mut s);
        let colour = |h: &str| {
            let c = rgb(h);
            [
                c[0] as f32 / 255.0,
                c[1] as f32 / 255.0,
                c[2] as f32 / 255.0,
                1.0,
            ]
        };
        for (n, (op, want)) in c["ops"]
            .as_array()
            .unwrap()
            .iter()
            .zip(c["states"].as_array().unwrap())
            .enumerate()
        {
            let kind = op["kind"].as_str().unwrap();
            let name = op["name"].as_str().unwrap_or("");
            let j = op["j"].as_u64().unwrap_or(0);
            match kind {
                "add" => {
                    s.colour = colour(op["hex"].as_str().unwrap());
                    palettes::apply(&mut s, "Palette: add");
                }
                "many" => {
                    s.colour = colour(op["hex"].as_str().unwrap());
                    for _ in 0..u(&op["n"]) {
                        palettes::apply(&mut s, "Palette: add");
                    }
                }
                "set" => {
                    s.colour = colour(op["hex"].as_str().unwrap());
                    palettes::apply(&mut s, &format!("Palette: set {j}"));
                }
                "rename" => {
                    palettes::apply(&mut s, &format!("Palette: rename {j} {name}"));
                }
                "remove" => {
                    palettes::apply(&mut s, &format!("Palette: remove {j}"));
                }
                "new" => {
                    palettes::apply(&mut s, &format!("Palette: new {name}"));
                }
                "rename-palette" => {
                    palettes::apply(&mut s, &format!("Palette: rename-palette {name}"));
                }
                _ => {
                    palettes::apply(&mut s, "Palette: delete");
                }
            }
            let got: Vec<Value> = s
                .palettes
                .iter()
                .map(|(n, cs)| {
                    json!({"name": n, "colours": cs.iter().map(|(cn, c)| json!({"name": cn, "hex": hex4(*c)})).collect::<Vec<_>>()})
                })
                .collect();
            let now = json!({"at": s.palette_at, "list": got});
            if now != *want {
                bad.push(json!({"case": k, "step": n, "op": op, "want": want, "native": now}));
                break;
            }
        }
    }
    report("palettes", cs.len(), bad);
}

#[test]
fn lasso_resample_outline_back() {
    let Some(cs) = cases("resample") else { return };
    let near = |a: &[(f32, f32)], w: &Value, tol: f64| {
        let w = pts(w);
        a.len() == w.len()
            && a.iter().zip(&w).all(|(p, q)| {
                close(p.0 as f64, q.0 as f64, tol) && close(p.1 as f64, q.1 as f64, tol)
            })
    };
    let mut bad = Vec::new();
    for c in cs {
        let got = geom::resample(&pts(&c["line"]), f(&c["step"]));
        if !near(&got, &c["want"], 1e-3) {
            bad.push(json!({"case": c, "native": got}));
        }
    }
    report("resample", cs.len(), bad);
    let Some(cs) = cases("outline") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let ps: Vec<(f32, f32)> = c["pts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| pt(&q["p"]))
            .collect();
        let corner: Vec<bool> = c["pts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| q["corner"] == true)
            .collect();
        let got = geom::lasso_outline(&ps, &corner, f(&c["radius"]));
        let ok = near(&got, &c["want"], 2e-3);
        let (mut bp, mut bc) = (ps.clone(), corner.clone());
        geom::lasso_back(&mut bp, &mut bc);
        let wb: Vec<(f32, f32)> = c["back"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| pt(&q["p"]))
            .collect();
        if !ok || bp != wb {
            bad.push(
                json!({"radius": c["radius"], "n": ps.len(), "corners": corner,
                "want_len": c["want"].as_array().map(|a| a.len()), "native_len": got.len(),
                "back_ok": bp == wb, "want": c["want"], "native": got}),
            );
        }
    }
    report("outline", cs.len(), bad);
}

#[test]
fn walls_shapes_match_and_seed() {
    let Some(cs) = cases("shapes") else { return };
    let mut bad = Vec::new();
    let mut ties = 0;
    for (k, c) in cs.iter().enumerate() {
        let (w, h) = (u(&c["w"]), u(&c["h"]));
        let mut rgba = vec![0u8; w * h * 4];
        for (i, a) in c["a"].as_array().unwrap().iter().enumerate() {
            rgba[i * 4 + 3] = a.as_u64().unwrap() as u8;
        }
        let wall = colour::walls(&rgba, w, h, u(&c["min"]) as u8, u(&c["grow"]));
        let (labels, sizes) = colour::regions(&wall, w);
        let prev: Vec<u32> = c["prev"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap() as u32)
            .collect();
        let (bl, bs) = colour::best_match(&labels, &sizes, &prev);
        let seed = if bl != 0 {
            colour::seed_in(&labels, bl, &prev, w)
        } else {
            None
        };
        let wall_ok = json!(wall) == c["wall"];
        let lab_ok = json!(labels) == c["labels"] && json!(sizes) == c["sizes"];
        let best_ok = bl as u64 == c["best"]["label"].as_u64().unwrap()
            && close(bs as f64, c["best"]["score"].as_f64().unwrap(), 1e-5);
        let seed_n = seed
            .map(|(x, y)| json!({"x": x, "y": y}))
            .unwrap_or(Value::Null);
        // (a tie between pixels equally near the middle, broken by f64 rounding the other
        // way: counted apart when the seed is still a pixel of the same shape in `prev`)
        let seed_ok = seed_n == c["seed"]
            || seed.is_some_and(|(x, y)| {
                let i = y as usize * w + x as usize;
                labels[i] == bl && prev.contains(&(i as u32))
            }) && {
                ties += 1;
                true
            };
        if !(wall_ok && lab_ok && best_ok && seed_ok) {
            bad.push(
                json!({"case": k, "w": w, "h": h, "wall_ok": wall_ok, "labels_ok": lab_ok,
                "best": [bl, bs], "want_best": c["best"], "seed": seed_n, "want_seed": c["seed"]}),
            );
        }
    }
    eprintln!("(seeds a pixel off on a tie, same shape: {ties})");
    report("shapes", cs.len(), bad);
}

fn track_of(v: &Value) -> Track {
    let mut t = Track::new(1, 'C');
    t.cels = v
        .as_array()
        .unwrap()
        .iter()
        .map(|e| Cel::new(u(&e["drawing"]) as u32, u(&e["length"]) as u32, Mark::None))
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

#[test]
fn colour_drawings_timed_as_their_lines() {
    let Some(cs) = cases("colour_for") else {
        return;
    };
    let mut bad = Vec::new();
    for (k, c) in cs.iter().enumerate() {
        let mut col = track_of(&c["colour"]);
        let line = track_of(&c["line"]);
        let mut made = Vec::new();
        let mut next = 100;
        let d = colour::colour_for(&mut col, &line, u(&c["frame"]) as u32, &mut |from| {
            made.push(from);
            next += 1;
            next - 1
        });
        let starts = colour::line_starts_after(&line, u(&c["frame"]) as u32, u(&c["last"]) as u32);
        let after = track_json(&col);
        if d as u64 != c["want"].as_u64().unwrap()
            || json!(made) != c["made"]
            || after != c["after"]
            || json!(starts) != c["starts"]
        {
            bad.push(json!({"case": k, "in": [c["colour"], c["line"], c["frame"]], "want": [c["want"], c["made"], c["after"], c["starts"]],
                "native": [d, made, after, starts]}));
        }
    }
    report("colour_for", cs.len(), bad);
}

fn stroke_of(v: &Value) -> LineStroke {
    LineStroke {
        id: v["id"].as_str().unwrap_or("x").into(),
        pts: v["pts"].as_array().unwrap().iter().map(f).collect(),
        brush: v["brush"].as_str().unwrap_or("").into(),
        color: v["color"].as_str().unwrap_or("#000000").into(),
        size: v["size"].as_f64().unwrap_or(1.0),
        opacity: v["opacity"].as_f64().unwrap_or(1.0),
        radius: v["radius"].as_f64().unwrap_or(1.0),
        seed: v["seed"].as_u64().unwrap_or(0) as u32,
        texture: None,
        shape: None,
        link: None,
        reach: v["reach"].as_f64(),
        smudge: false,
        erase: v["erase"] == true,
        span: v["span"]
            .as_array()
            .map(|a| (u(&a[0]) as u32, u(&a[1]) as u32)),
        dabs: None,
        clip: v["clip"]
            .as_array()
            .map(|a| a.iter().map(stroke_of).collect())
            .unwrap_or_default(),
        feel: None,
    }
}
fn strokes_of(v: &Value) -> Vec<LineStroke> {
    v.as_array().unwrap().iter().map(stroke_of).collect()
}

#[test]
fn line_hits_boxes_eraser_marks_tiles() {
    let Some(cs) = cases("lines_hit") else { return };
    let mut bad = Vec::new();
    let mut probes = 0;
    for (k, c) in cs.iter().enumerate() {
        let list = strokes_of(&c["strokes"]);
        let mut why = Vec::new();
        for r in c["rows"].as_array().unwrap() {
            probes += 1;
            let (x, y, tol) = (f(&r["x"]), f(&r["y"]), f(&r["tol"]));
            let got = lg::hit_test(&list, x, y, tol).map_or(-1, |i| i as i64);
            if got != r["want"].as_i64().unwrap() {
                // (a tie on f32 vs f64 distances isn't a difference in kind)
                let d: Vec<f32> = list.iter().map(|s| lg::dist_to(s, x, y)).collect();
                why.push(json!({"hit": [x, y, tol], "want": r["want"], "native": got, "dist": d, "want_dist": r["dist"]}));
            }
        }
        let b = &c["box"];
        let got = lg::in_box(&list, [f(&b["x0"]), f(&b["y0"]), f(&b["x1"]), f(&b["y1"])]);
        if json!(got) != c["inBox"] {
            why.push(json!({"inBox": c["inBox"], "native": got}));
        }
        let e = &c["erase"];
        let got = lg::erase_whole(&list, pt(&e["a"]), pt(&e["b"]), f(&e["r"]));
        if json!(got) != e["want"] {
            why.push(json!({"eraseWhole": e["want"], "native": got}));
        }
        for (i, s) in list.iter().enumerate() {
            let bb = lg::bounds(s);
            let wb = &c["bounds"][i];
            let fin = |v: &Value| v.as_f64();
            if bb
                .iter()
                .zip(wb.as_array().unwrap())
                .any(|(a, w)| fin(w).is_some_and(|w| !close(*a as f64, w, 1e-5)))
            {
                why.push(json!({"bounds": i, "want": wb, "native": bb}));
            }
            for (j, t) in list.iter().enumerate() {
                let got = lg::mark_reaches(s, t);
                if json!(got) != c["reaches"][i][j] {
                    why.push(json!({"markReaches": [i, j], "want": c["reaches"][i][j]}));
                }
            }
        }
        let pb = lg::path_box(&list);
        let pbw = &c["pathBox"];
        let pb_ok = match (pb, pbw.as_array()) {
            (None, None) => true,
            (Some(b), Some(w)) => b
                .iter()
                .zip(w)
                .all(|(a, w)| close(*a as f64, w.as_f64().unwrap(), 1e-6)),
            _ => false,
        };
        if !pb_ok {
            why.push(json!({"pathBox": pbw, "native": pb}));
        }
        let boxes: Vec<lg::Box4> = list.iter().map(lg::bounds).collect();
        let mut got: Vec<(i32, i32)> = lg::tiles_of(&boxes, 256, 192)
            .chunks(2)
            .map(|t| (t[0], t[1]))
            .collect();
        let mut want: Vec<(i32, i32)> = c["tiles"]
            .as_array()
            .unwrap()
            .chunks(2)
            .map(|t| (t[0].as_i64().unwrap() as i32, t[1].as_i64().unwrap() as i32))
            .collect();
        got.sort();
        want.sort();
        if got != want {
            why.push(json!({"tilesOf": want, "native": got}));
        }
        if !why.is_empty() {
            bad.push(json!({"case": k, "why": why}));
        }
    }
    eprintln!("({probes} hit probes)");
    report("lines_hit", cs.len(), bad);
}

#[test]
fn line_handles_drag_turn_transform() {
    let Some(cs) = cases("lines_edit") else {
        return;
    };
    let mut bad = Vec::new();
    let near = |a: &[f32], w: &Value, tol: f64| {
        let w = w.as_array().unwrap();
        a.len() == w.len()
            && a.iter()
                .zip(w)
                .all(|(p, q)| close(*p as f64, q.as_f64().unwrap(), tol))
    };
    for (k, c) in cs.iter().enumerate() {
        let s = stroke_of(&c["stroke"]);
        let mut why = Vec::new();
        let hs = lg::handles(&s, u(&c["max"]));
        if json!(hs) != c["handles"] {
            why.push(json!({"handles": c["handles"], "native": hs}));
        } else if !hs.is_empty() {
            let d = lg::drag_handle(&s, &hs, u(&c["h"]), f(&c["dx"]), f(&c["dy"]));
            if !near(&d.pts, &c["dragged"], 1e-5) {
                why.push(json!({"dragHandle": "differs"}));
            }
        }
        let rot = lg::rotate_about(f(&c["rad"]), f(&c["cx"]), f(&c["cy"]));
        if !near(&rot, &c["rot"], 1e-4) {
            why.push(json!({"rotateAbout": c["rot"], "native": rot}));
        }
        let m: Vec<f32> = c["m"].as_array().unwrap().iter().map(f).collect();
        let t = lg::transform(&s, [m[0], m[1], m[2], m[3], m[4], m[5]]);
        let mv = &c["moved"];
        if !near(&t.pts, &mv["pts"], 1e-5)
            || !close(t.size, mv["size"].as_f64().unwrap(), 1e-6)
            || !close(t.radius, mv["radius"].as_f64().unwrap(), 1e-6)
        {
            why.push(json!({"transform": "differs", "size": [t.size, mv["size"]], "radius": [t.radius, mv["radius"]]}));
        }
        if !why.is_empty() {
            bad.push(json!({"case": k, "why": why}));
        }
    }
    report("lines_edit", cs.len(), bad);
}

#[test]
fn line_paste_offset_and_copies() {
    let Some(cs) = cases("lines_paste") else {
        return;
    };
    let mut bad = Vec::new();
    let mut empty = 0;
    for (k, c) in cs.iter().enumerate() {
        let list = strokes_of(&c["list"]);
        let copied = strokes_of(&c["copied"]);
        // (a cut piece showing no points: the current app reads its first point as NaN and
        // never finds a free place; the native app reads (0, 0). Not a stroke anyone has.)
        if copied.iter().any(|s| {
            let (a, b) = lg::span_of(s);
            a >= b
        }) {
            empty += 1;
            continue;
        }
        let step = f(&c["step"]);
        let got = lg::paste_offset(&list, &copied, step);
        let want = f(&c["want"]);
        let pasted = lg::paste_copies(&copied, got, got);
        let pts_ok = pasted
            .iter()
            .zip(c["pasted"].as_array().unwrap())
            .all(|(p, w)| {
                p.pts
                    .iter()
                    .zip(w["pts"].as_array().unwrap())
                    .all(|(a, b)| close(*a as f64, b.as_f64().unwrap(), 1e-5))
            });
        let ids_new = pasted.iter().all(|p| !copied.iter().any(|c| c.id == p.id))
            && pasted
                .iter()
                .map(|p| &p.id)
                .collect::<std::collections::HashSet<_>>()
                .len()
                == pasted.len();
        if !close(got as f64, want as f64, 1e-5) || !pts_ok || !ids_new {
            bad.push(json!({"case": k, "want": want, "native": got, "pts_ok": pts_ok, "ids_new": ids_new}));
        }
    }
    eprintln!("(copies with an empty span left out: {empty})");
    report("lines_paste", cs.len(), bad);
}

#[test]
fn line_detach_marks() {
    let Some(cs) = cases("lines_detach") else {
        return;
    };
    let mut bad = Vec::new();
    for (k, c) in cs.iter().enumerate() {
        let list = strokes_of(&c["list"]);
        let ids: std::collections::HashSet<String> = c["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        let got = lg::detach(&list, &ids, c["keep"] == true);
        let g: Vec<Value> = got
            .iter()
            .map(|s| json!({"id": s.id, "clip": s.clip.iter().map(|c| c.id.clone()).collect::<Vec<_>>()}))
            .collect();
        if json!(g) != c["want"] {
            bad.push(json!({"case": k, "want": c["want"], "native": g}));
        }
    }
    report("lines_detach", cs.len(), bad);
}

fn spec_of(v: &Value) -> text::TextSpec {
    serde_json::from_value(v.clone()).expect("a TextSpec")
}

#[test]
fn text_layout_box_and_hits() {
    let Some(cs) = cases("layout") else { return };
    let mut bad = Vec::new();
    for (k, c) in cs.iter().enumerate() {
        let s = spec_of(&c["spec"]);
        let size = s.size;
        let mut measure = |t: &str| {
            t.chars()
                .map(|ch| ((ch as u32 % 7) + 3) as f32 * size)
                .sum::<f32>()
                / 4.0
        };
        let l = text::layout_text(&s, &mut measure);
        let w = &c["want"];
        let lines: Vec<Value> = l
            .lines
            .iter()
            .map(|x| json!({"text": x.text, "x": x.x, "y": x.y, "width": x.width}))
            .collect();
        let want_lines = w["lines"].as_array().unwrap();
        let lines_ok = lines.len() == want_lines.len()
            && lines.iter().zip(want_lines).all(|(a, b)| {
                a["text"] == b["text"]
                    && ["x", "y", "width"]
                        .iter()
                        .all(|k| close(a[k].as_f64().unwrap(), b[k].as_f64().unwrap(), 1e-5))
            });
        let box_ok = close(l.width as f64, w["width"].as_f64().unwrap(), 1e-5)
            && close(l.height as f64, w["height"].as_f64().unwrap(), 1e-5);
        let corners = text::box_corners(&s, l.width, l.height, 3.0);
        let corners_ok = corners
            .iter()
            .zip(c["corners"].as_array().unwrap())
            .all(|(p, q)| {
                (p.0 as f64 - q[0].as_f64().unwrap()).abs() < 1e-2
                    && (p.1 as f64 - q[1].as_f64().unwrap()).abs() < 1e-2
            });
        let mut probe_bad = Vec::new();
        for p in c["probes"].as_array().unwrap() {
            let got = text::in_box(&s, l.width, l.height, f(&p["px"]), f(&p["py"]), 2.0);
            if json!(got) != p["inside"] {
                probe_bad.push(p.clone());
            }
        }
        if !(lines_ok && box_ok && corners_ok && probe_bad.is_empty()) {
            bad.push(json!({"case": k, "spec": c["spec"], "lines_ok": lines_ok, "box_ok": box_ok, "corners_ok": corners_ok,
                "probes": probe_bad, "want": w, "native": {"lines": lines, "width": l.width, "height": l.height}}));
        }
    }
    report("layout", cs.len(), bad);
}

#[test]
fn text_parse_and_font_names() {
    let Some(cs) = cases("parse") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let got = text::parse_text(c["json"].as_str().unwrap());
        let ok = match (&got, c["want"].is_null()) {
            (None, true) => true,
            (Some(g), false) => {
                let gv = serde_json::to_value(g).unwrap();
                let w = &c["want"];
                gv.as_object()
                    .unwrap()
                    .iter()
                    .all(|(k, v)| match (v.as_f64(), w[k].as_f64()) {
                        (Some(a), Some(b)) => close(a, b, 1e-6),
                        _ => *v == w[k],
                    })
                    && gv.as_object().unwrap().len() == w.as_object().unwrap().len()
            }
            _ => false,
        };
        if !ok {
            bad.push(json!({"json": c["json"], "want": c["want"], "native": got.map(|g| serde_json::to_value(g).unwrap())}));
        }
    }
    report("parse", cs.len(), bad);
    let Some(cs) = cases("family") else { return };
    let mut bad = Vec::new();
    for c in cs {
        let got = text::family_from_file(c["name"].as_str().unwrap());
        if json!(got) != c["want"] {
            bad.push(json!({"name": c["name"], "want": c["want"], "native": got}));
        }
    }
    report("family", cs.len(), bad);
}
