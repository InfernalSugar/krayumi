//! QA for Phase 7 batch 5 ("the timeline and production stages"): the native frame tools, cel
//! drags, exposure-sheet keys, stage guesses, trace names, stage views, light tables, export
//! passes, stage file names and the onion skin against the current app's own code, case by
//! case. The cases and the current app's answers come from `tools/native-qa/b5_oracle.mjs`
//! (its `frametools.ts`, `timeline.ts`, `stages.ts`, `onion.ts`, `flip.ts`, `exporting.ts`
//! run as they are, from a fixed seed):
//!
//! ```sh
//! node tools/native-qa/b5_oracle.mjs 3000 > target/b5qa/oracle.json
//! PP_B5_ORACLE=target/b5qa/oracle.json PP_QA_OUT=target/b5qa/out \
//!   env -u DISPLAY -u WAYLAND_DISPLAY dbus-run-session -- \
//!   cargo test --release -p krayumi-native --test b5_oracle_qa -- --include-ignored
//! ```
//!
//! Each test counts its cases and the ones that differ (the first few written out, and all
//! of them in `PP_QA_OUT/b5-oracle-<kind>.json`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use krayumi_native::settings::Settings;
use krayumi_native::shell::engine::export::stage_file;
use krayumi_native::shell::engine::frames::{
    self, Cel, FrameRange, Mark, Track, guess_stage, hidden_by_stages, single_stage, table_layers,
    trace_name, trace_stages, view_hidden_layers, view_name, view_stages,
};
use krayumi_native::state::{Layer, State};
use serde_json::{Value, json};

fn oracle() -> Option<&'static Value> {
    static O: OnceLock<Option<Value>> = OnceLock::new();
    O.get_or_init(|| {
        let p = std::env::var_os("PP_B5_ORACLE")?;
        let text = std::fs::read_to_string(p).ok()?;
        serde_json::from_str(&text).ok()
    })
    .as_ref()
}

fn out_dir() -> PathBuf {
    let d = std::env::var_os("PP_QA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("pp-b5-oracle"));
    let _ = std::fs::create_dir_all(&d);
    d
}

/// The cases of one kind, or None (no oracle file: the test is skipped).
fn cases(kind: &str) -> Option<&'static Vec<Value>> {
    let Some(o) = oracle() else {
        eprintln!("PP_B5_ORACLE not set: skipped");
        return None;
    };
    o[kind].as_array()
}

/// Writes what differed and fails if anything did.
fn report(kind: &str, total: usize, bad: Vec<Value>) {
    let summary = json!({"kind": kind, "cases": total, "differ": bad.len(), "examples": bad});
    let _ = std::fs::write(
        out_dir().join(format!("b5-oracle-{kind}.json")),
        serde_json::to_string_pretty(&summary).unwrap_or_default(),
    );
    eprintln!("{kind}: {} of {total} cases differ", bad.len());
    for b in bad.iter().take(6) {
        eprintln!("  {b}");
    }
    assert!(total > 0, "{kind}: no cases");
    assert!(bad.is_empty(), "{kind}: {} of {total} differ", bad.len());
}

fn u(v: &Value) -> u32 {
    v.as_i64().unwrap_or(0).max(0) as u32
}

fn track_of(v: &Value) -> Track {
    let mut t = Track::new(1, 'C');
    for e in v.as_array().into_iter().flatten() {
        t.cels.push(Cel::new(u(&e[0]), u(&e[1]), Mark::None));
    }
    t
}

fn enc(t: &Track) -> Value {
    json!(
        t.cels
            .iter()
            .map(|c| [c.drawing, c.hold])
            .collect::<Vec<_>>()
    )
}

#[test]
fn frame_tools_as_the_current_app() {
    let Some(cs) = cases("frametools") else {
        return;
    };
    let mut bad = Vec::new();
    for c in cs {
        let mut t = track_of(&c["track"]);
        let r = FrameRange {
            from: u(&c["from"]),
            to: u(&c["to"]),
        };
        let op = c["op"].as_str().unwrap_or("");
        let mut got = json!({});
        match op {
            "copy" => {
                let clip: Vec<u32> = t.copy_frames(r).iter().map(|x| x.0).collect();
                got["clip"] = json!(clip);
            }
            "paste" => {
                let clip: Vec<(u32, Mark)> = c["clip"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|d| (u(d), Mark::None))
                    .collect();
                t.paste_frames(u(&c["at"]), &clip);
            }
            "duplicate" => {
                got["at"] = json!(t.duplicate_frames(r, |d| d + 100));
            }
            "reverse" => t.reverse_frames(r),
            "cycle" | "pingpong" => t.cycle_frames(r, u(&c["times"]), op == "pingpong"),
            "exposure" => {
                got["range"] = match t.exposure_range(r.from) {
                    Some(x) => json!([x.from, x.to]),
                    None => Value::Null,
                };
            }
            _ => {}
        }
        got["out"] = enc(&t);
        let want_keys: &[&str] = match op {
            "copy" => &["clip", "out"],
            "duplicate" => &["at", "out"],
            "exposure" => &["range", "out"],
            _ => &["out"],
        };
        if want_keys.iter().any(|k| got[*k] != c[*k]) {
            bad.push(json!({"case": c, "native": got}));
        }
    }
    report("frametools", cs.len(), bad);
}

#[test]
fn cel_drags_as_the_current_app() {
    let Some(cs) = cases("drags") else {
        return;
    };
    let mut bad = Vec::new();
    let mut n = 0;
    for c in cs {
        let t0 = track_of(&c["track"]);
        let i = u(&c["index"]) as usize;
        let by = c["by"].as_i64().unwrap_or(0);
        // the body dragged (`by` frames), as the timeline drops it (`drop_place`, then the
        // engine's "Move cel: i to")
        if by != 0 {
            n += 1;
            let mut t = t0.clone();
            let to = t.drop_place(i, by);
            t.move_cel(i, to);
            let frame = t.start_of(to.min(t.cels.len().saturating_sub(1)));
            let got = json!({"to": to, "frame": frame, "out": enc(&t)});
            if got["to"] != c["to"] || got["frame"] != c["frame"] || got["out"] != c["out"] {
                bad.push(json!({"case": c, "native": got}));
            }
        }
        // the right edge dragged: the engine's "Set hold: i n" (1–999)
        n += 1;
        let mut t = t0.clone();
        let h = c["hold"].as_i64().unwrap_or(1).max(0) as u32;
        t.cels[i].hold = h.clamp(1, Track::HOLD_MAX);
        if enc(&t) != c["held"] {
            bad.push(json!({"case": c, "native_held": enc(&t)}));
        }
    }
    report("drags", n, bad);
}

#[test]
fn exposure_sheet_keys_as_the_current_app() {
    let Some(cs) = cases("keys") else {
        return;
    };
    let mut bad = Vec::new();
    for c in cs {
        let mut t = track_of(&c["track"]);
        t.set_key(u(&c["frame"]), u(&c["drawing"]));
        if enc(&t) != c["out"] {
            bad.push(json!({"case": c, "native": enc(&t)}));
        }
    }
    let ns = cases("numbers").cloned().unwrap_or_default();
    for c in &ns {
        let t = track_of(&c["track"]);
        let mut got: Vec<(u32, usize)> = t.drawing_numbers().into_iter().collect();
        got.sort_by_key(|x| x.1);
        if json!(got) != c["numbers"] {
            bad.push(json!({"numbers": c, "native": got}));
        }
    }
    report("keys", cs.len() + ns.len(), bad);
}

#[test]
fn stage_guesses_as_the_current_app() {
    let Some(cs) = cases("guess") else {
        return;
    };
    let mut bad = Vec::new();
    for c in cs {
        let got = guess_stage(
            c["name"].as_str().unwrap_or(""),
            c["lines"].as_bool().unwrap_or(false),
            c["adjust"].as_bool().unwrap_or(false),
            c["static"].as_bool().unwrap_or(false),
        );
        if json!(got) != c["out"] {
            bad.push(
                json!({"name": c["name"], "lines": c["lines"], "adjust": c["adjust"],
                "static": c["static"], "current": c["out"], "native": got}),
            );
        }
    }
    report("guess", cs.len(), bad);
}

#[test]
fn trace_names_and_stages_as_the_current_app() {
    let Some(cs) = cases("trace") else {
        return;
    };
    let mut bad = Vec::new();
    for c in cs {
        let got = trace_name(
            c["name"].as_str().unwrap_or(""),
            c["stage"].as_str().unwrap_or(""),
        );
        if json!(got) != c["out"] {
            bad.push(
                json!({"name": c["name"], "stage": c["stage"], "current": c["out"], "native": got}),
            );
        }
    }
    let ts = cases("traceStages").cloned().unwrap_or_default();
    for c in &ts {
        let got = trace_stages(c["stage"].as_str());
        if json!(got) != c["out"] {
            bad.push(json!({"traceStages": c, "native": got}));
        }
    }
    report("trace", cs.len() + ts.len(), bad);
}

/// A state with the case's layers (given bottom → top, as the current app keeps them; the
/// native timeline's tracks are top first), their stages and the view.
fn view_state(c: &Value) -> State {
    let mut s = State::demo();
    let ls: Vec<&Value> = c["layers"].as_array().into_iter().flatten().rev().collect();
    s.sheet.tracks = ls.iter().map(|l| Track::new(u(&l["id"]), 'C')).collect();
    s.layers = ls
        .iter()
        .map(|l| Layer {
            name: format!("L{}", u(&l["id"])),
            clip: l["clip"].as_bool().unwrap_or(false),
            visible: l["visible"].as_bool().unwrap_or(true),
            adjust: l["adjust"].as_bool().unwrap_or(false),
            ..Layer::default()
        })
        .collect();
    s.stages = c["stages"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, v)| (k.parse().unwrap_or(0), v.as_str().unwrap_or("").to_string()))
        .collect();
    s.stage_view = c["view"]["id"].as_str().unwrap_or("all").to_string();
    s.view_custom = c["view"]["stages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(str::to_string))
        .collect();
    s
}

fn sorted(v: &Value) -> Vec<u32> {
    let mut x: Vec<u32> = v.as_array().into_iter().flatten().map(u).collect();
    x.sort_unstable();
    x
}

#[test]
fn stage_views_as_the_current_app() {
    let Some(cs) = cases("views") else {
        return;
    };
    let mut bad = Vec::new();
    for c in cs {
        let s = view_state(c);
        let mut hidden = view_hidden_layers(&s);
        hidden.sort_unstable();
        let got = json!({
            "hidden": hidden,
            "single": single_stage(&s),
            "stagesShown": view_stages(&s),
            "label": view_name(&s),
        });
        if hidden != sorted(&c["hidden"])
            || got["single"] != c["single"]
            || got["stagesShown"] != c["stagesShown"]
            || got["label"] != c["label"]
        {
            bad.push(json!({"case": c, "native": got}));
        }
    }
    report("views", cs.len(), bad);
}

#[test]
fn stage_light_table_layers_as_the_current_app() {
    let Some(cs) = cases("tables") else {
        return;
    };
    let mut bad = Vec::new();
    for c in cs {
        let mut s = view_state(c);
        s.table_stage = c["table"].as_str().map(str::to_string);
        let mut got: Vec<u32> = table_layers(&s)
            .into_iter()
            .map(|i| s.sheet.tracks[i].layer)
            .collect();
        got.sort_unstable();
        if got != sorted(&c["out"]) {
            bad.push(json!({"case": c, "native": got}));
        }
    }
    report("tables", cs.len(), bad);
}

/// What the native export leaves out for each pass, as `export::left_out` decides it (the
/// Layers row: 0 every layer, 1 Final, 2 as the view shows, 3 each stage: the stages with
/// layers in `STAGE_NAMES` order, each pass leaving out the other stages AND the layers with
/// no stage).
fn native_passes(s: &State, show: &str) -> Vec<(Option<String>, Vec<u32>)> {
    let fin: Vec<String> = frames::VIEW_PRESETS
        .iter()
        .find(|p| p.0 == "final")
        .and_then(|p| p.2)
        .unwrap_or(&[])
        .iter()
        .map(|x| x.to_string())
        .collect();
    match show {
        "final" => vec![(None, hidden_by_stages(s, &fin))],
        "view" => vec![(None, view_hidden_layers(s))],
        "each" => {
            let used: Vec<(&str, &str)> = frames::STAGE_NAMES
                .iter()
                .filter(|(k, _)| s.stages.values().any(|x| x == k))
                .copied()
                .collect();
            if used.is_empty() {
                return vec![(None, Vec::new())];
            }
            used.iter()
                // (the export's own: krayumi_native's `hidden_for`)
                .map(|(k, n)| {
                    let h = krayumi_native::shell::engine::export::hidden_for(
                        s,
                        krayumi_native::shell::engine::export::SHOW_EACH,
                        Some(k),
                    );
                    (Some(n.to_string()), h)
                })
                .collect()
        }
        _ => vec![(None, Vec::new())],
    }
}

#[test]
fn export_passes_as_the_current_app() {
    let Some(cs) = cases("passes") else {
        return;
    };
    let mut bad = Vec::new();
    for c in cs {
        let s = view_state(c);
        let got: Vec<Value> = native_passes(&s, c["show"].as_str().unwrap_or("all"))
            .into_iter()
            .map(|(label, mut h)| {
                h.sort_unstable();
                h.dedup();
                json!({"label": label, "hidden": h})
            })
            .collect();
        let want: Vec<Value> = c["passes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| json!({"label": p["label"], "hidden": sorted(&p["hidden"])}))
            .collect();
        if got != want {
            bad.push(
                json!({"show": c["show"], "layers": c["layers"], "stages": c["stages"],
                "current": want, "native": got}),
            );
        }
    }
    report("passes", cs.len(), bad);
}

#[test]
fn stage_file_names_as_the_current_app() {
    let Some(cs) = cases("files") else {
        return;
    };
    let mut bad = Vec::new();
    for c in cs {
        let got = stage_file(
            Path::new(c["path"].as_str().unwrap_or("")),
            c["label"].as_str().unwrap_or(""),
        );
        let got = got.to_string_lossy().to_string();
        if json!(got) != c["out"] {
            bad.push(
                json!({"path": c["path"], "label": c["label"], "current": c["out"], "native": got}),
            );
        }
    }
    report("files", cs.len(), bad);
}

#[test]
fn onion_settings_cleaned_as_the_current_app() {
    let Some(cs) = cases("cleanOnion") else {
        return;
    };
    let mut bad = Vec::new();
    for c in cs {
        let o = Settings::parse(&json!({"onion": c["raw"]}).to_string()).onion;
        let w = &c["out"];
        let same = json!(o.on) == w["on"]
            && json!(o.before) == w["before"]
            && json!(o.after) == w["after"]
            && (o.opacity as f64 - w["opacity"].as_f64().unwrap_or(-1.0)).abs() < 1e-6
            && o.before_colour
                .eq_ignore_ascii_case(w["beforeColour"].as_str().unwrap_or(""))
            && o.after_colour
                .eq_ignore_ascii_case(w["afterColour"].as_str().unwrap_or(""))
            && json!(o.layers) == w["layers"]
            && json!(o.keys_only) == w["keysOnly"];
        if !same {
            bad.push(json!({"raw": c["raw"], "current": w, "native": {
                "on": o.on, "before": o.before, "after": o.after, "opacity": o.opacity,
                "beforeColour": o.before_colour, "afterColour": o.after_colour,
                "layers": o.layers, "keysOnly": o.keys_only}}));
        }
    }
    report("cleanOnion", cs.len(), bad);
}

fn mark_of(kind: &Value) -> Mark {
    match kind.as_str() {
        Some("key") => Mark::Key,
        Some("breakdown") => Mark::Breakdown,
        Some("inbetween") => Mark::InBetween,
        _ => Mark::None,
    }
}

/// The case's layers (ids 1…n bottom → top) as native tracks (top first), each cel marked
/// as the current app marks its drawing.
fn tracks_state(c: &Value) -> State {
    let mut s = State::demo();
    let obj = c["tracks"].as_object().cloned().unwrap_or_default();
    let mut ids: Vec<u32> = obj.keys().filter_map(|k| k.parse().ok()).collect();
    ids.sort_unstable();
    ids.reverse();
    s.sheet.tracks = ids
        .iter()
        .map(|id| {
            let mut t = track_of(&obj[&id.to_string()]);
            t.layer = *id;
            for cel in &mut t.cels {
                cel.mark = mark_of(&c["kinds"][cel.drawing.to_string()]);
            }
            t
        })
        .collect();
    s.layers = ids
        .iter()
        .map(|id| Layer {
            name: format!("L{id}"),
            ..Layer::default()
        })
        .collect();
    s.stages.clear();
    s.stage_view = "all".into();
    s.table_stage = None;
    s.frames = 200;
    s
}

#[test]
fn onion_skin_as_the_current_app() {
    let Some(cs) = cases("onion") else {
        return;
    };
    let mut bad = Vec::new();
    let mut order_only = 0;
    for c in cs {
        let mut s = tracks_state(c);
        let st = &c["settings"];
        let o = &mut s.settings.onion;
        o.on = st["on"].as_bool().unwrap_or(false);
        o.before = u(&st["before"]);
        o.after = u(&st["after"]);
        o.opacity = st["opacity"].as_f64().unwrap_or(0.6) as f32;
        o.layers = st["layers"].as_str().unwrap_or("active").to_string();
        o.keys_only = st["keysOnly"].as_bool().unwrap_or(false);
        s.onion = o.on;
        s.frame = u(&c["frame"]);
        let active = u(&c["active"]);
        s.active_layer = s
            .sheet
            .tracks
            .iter()
            .position(|t| t.layer == active)
            .unwrap_or(0);
        s.pins = c["pinned"]
            .as_array()
            .into_iter()
            .flatten()
            .map(u)
            .collect();
        s.pins_in = (s.cuts.scene, s.cuts.cut);
        let e = frames::onion_entries(&s);
        let got: Vec<(u32, u32, u32)> = e.chunks(3).map(|x| (x[0], x[1], x[2])).collect();
        let want: Vec<(u32, u32, u32)> = c["out"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|x| {
                let col = x[1].as_str().unwrap_or("#000000").trim_start_matches('#');
                (
                    u(&x[0]),
                    u32::from_str_radix(col, 16).unwrap_or(0),
                    u(&x[2]),
                )
            })
            .collect();
        let close = |a: &[(u32, u32, u32)], b: &[(u32, u32, u32)]| {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(x, y)| x.0 == y.0 && x.1 == y.1 && x.2.abs_diff(y.2) <= 1)
        };
        if close(&got, &want) {
            continue;
        }
        let (mut g, mut w) = (got.clone(), want.clone());
        g.sort_unstable();
        w.sort_unstable();
        if close(&g, &w) {
            // (the same drawings, laid over each other in another order)
            order_only += 1;
        }
        bad.push(json!({"case": c, "current": want, "native": got}));
    }
    eprintln!("onion: {order_only} differ only in the order layers are laid");
    report("onion", cs.len(), bad);
}

/// The current app's `rollFrames(drawingStarts(cut, [active]), frame)`, `keyFrames` and
/// `flipIndex` (flip.ts), checked against it below and then used for the engine's flips
/// (`b5_engine_qa`).
pub fn roll_frames(t: &Track, frame: u32) -> Vec<u32> {
    let starts: Vec<u32> = t
        .spans()
        .into_iter()
        .filter(|(_, c)| c.drawing != 0)
        .map(|(a, _)| a)
        .collect();
    match starts.iter().rposition(|&a| a <= frame) {
        None => starts.into_iter().take(3).collect(),
        Some(h) => starts[h.saturating_sub(2)..(h + 3).min(starts.len())].to_vec(),
    }
}

#[test]
fn flip_frames_as_the_current_app() {
    let Some(cs) = cases("flips") else {
        return;
    };
    let mut bad = Vec::new();
    for c in cs {
        let s = tracks_state(c);
        let active = u(&c["active"]);
        let t = s
            .sheet
            .tracks
            .iter()
            .find(|t| t.layer == active)
            .expect("the active track");
        let roll = roll_frames(t, u(&c["frame"]));
        let mut keys: Vec<u32> = s
            .sheet
            .tracks
            .iter()
            .flat_map(|t| {
                t.spans()
                    .into_iter()
                    .filter(|(_, c)| matches!(c.mark, Mark::Key | Mark::Breakdown))
                    .map(|(a, _)| a)
            })
            .collect();
        keys.sort_unstable();
        keys.dedup();
        if json!(roll) != c["roll"] || json!(keys) != c["keys"] {
            bad.push(json!({"case": c, "roll": roll, "keys": keys}));
        }
    }
    report("flips", cs.len(), bad);
}
