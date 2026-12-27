//! Lottie export (S15-T10's web half): the open cut as a Lottie JSON animation, for web
//! pages (lottie-web) and apps.
//!
//! A vector layer's drawings become shape layers, each shown on its frames: every stroke a
//! path with its colour, width and opacity (round caps). A layer's motion keys become its
//! transform's keyframes. What can't be a vector (paint on plain layers, fills, pictures,
//! erased marks, widths that change along a stroke) goes in as a picture on its frames
//! (an embedded PNG), and the export says which layers those were.

use std::path::{Path, PathBuf};

use krayumi_together::lines::STRIDE;
use serde_json::{Value, json};

use super::Engine;
use super::frames;
use super::tools::lines_tool;
use crate::state::State;

/// A key of an animated value: its frame, its value, its timing curve to the next key
/// (None: it holds) and, for the position, the path's handles out of it and into the next
/// key (Lottie's `to` and `ti`, offsets as Krayumi keeps them).
type LKey = (
    u32,
    Vec<f32>,
    Option<[f32; 4]>,
    Option<([f32; 2], [f32; 2])>,
);

/// A value, animated from motion keys (or still). The eases go in as Lottie's Bézier
/// easing (the same curves); a position's bends as its spatial tangents, which Lottie
/// also follows by distance, as Krayumi does.
fn prop(keys: &[LKey], still: Vec<f32>) -> Value {
    if keys.len() < 2 {
        let v = keys.first().map_or(still, |k| k.1.clone());
        return json!({"a": 0, "k": v});
    }
    let n = keys.len();
    let k: Vec<Value> = keys
        .iter()
        .enumerate()
        .map(|(i, (t, v, curve, path))| {
            if i + 1 == n {
                return json!({"t": t, "s": v});
            }
            let Some(c) = curve else {
                return json!({"t": t, "s": v, "h": 1});
            };
            // (a spatial value's easing is one curve for all of it)
            let d = if path.is_some() { 1 } else { v.len() };
            let mut o = json!({"t": t, "s": v, "o": {"x": vec![c[0]; d], "y": vec![c[1]; d]}, "i": {"x": vec![c[2]; d], "y": vec![c[3]; d]}});
            if let Some((to, ti)) = path {
                o["to"] = json!(to);
                o["ti"] = json!(ti);
            }
            o
        })
        .collect();
    json!({"a": 1, "k": k})
}

/// A layer's transform from its motion keys (the motion turns and sizes about the canvas's
/// middle: the anchor there).
fn transform(keys: &[ppstudio::MotionKey], (w, h): (u32, u32)) -> Value {
    use super::motion::curve_of;
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let each = |get: &dyn Fn(&ppstudio::MotionKey) -> Vec<f32>| -> Vec<LKey> {
        keys.iter()
            .map(|k| (k.frame, get(k), curve_of(k), None))
            .collect()
    };
    let p: Vec<LKey> = keys
        .iter()
        .enumerate()
        .map(|(i, k)| {
            let next = keys.get(i + 1);
            let path = next.map(|b| {
                let to = k.path_out.unwrap_or([0.0, 0.0]);
                let ti = b.path_in.unwrap_or([0.0, 0.0]);
                // (no handles either side: straight, as Krayumi goes)
                if super::motion::bend(k, b).is_none() {
                    ([0.0, 0.0], [0.0, 0.0])
                } else {
                    (to, ti)
                }
            });
            (k.frame, vec![cx + k.x, cy + k.y], curve_of(k), path)
        })
        .collect();
    // (a motion turns anticlockwise; Lottie's rotation turns clockwise)
    let r = each(&|k| vec![-k.angle]);
    let s = each(&|k| vec![k.scale * 100.0, k.scale * 100.0]);
    let o = each(&|k| vec![k.opacity * 100.0]);
    json!({
        "a": {"a": 0, "k": [cx, cy]},
        "p": prop(&p, vec![cx, cy]),
        "r": prop(&r, vec![0.0]),
        "s": prop(&s, vec![100.0, 100.0]),
        "o": prop(&o, vec![100.0]),
    })
}

/// The open cut as Lottie JSON, and the layers that went in as pictures.
pub fn build(e: &mut Engine, s: &State) -> Result<(Value, Vec<String>), String> {
    frames::catch_up(e, s);
    let (w, h) = (e.painter.width(), e.painter.height());
    let len = s.frames.max(1);
    let mut layers: Vec<Value> = Vec::new();
    let mut assets: Vec<Value> = Vec::new();
    let mut pictures: Vec<String> = Vec::new();
    let mut ind = 1;
    // top first, as Lottie lists them
    for (i, t) in s.sheet.tracks.iter().enumerate() {
        let Some(l) = s.layers.get(i) else { continue };
        if !l.visible || l.adjust {
            continue;
        }
        let vector = e
            .painter
            .layers()
            .iter()
            .any(|p| p.id == t.layer && p.props.lines);
        // (parents and pivots baked into its own keys: S23-T08)
        let ks = transform(&super::motion::effective_keys(s, t.layer), (w, h));
        let spans: Vec<(u32, u32, u32)> = if t.kind == 'S' {
            vec![(0, len, t.drawing_at(0))]
        } else {
            t.spans()
                .into_iter()
                .filter(|(at, c)| c.drawing != 0 && *at < len)
                .map(|(at, c)| (at, (at + c.hold).min(len), c.drawing))
                .collect()
        };
        let mut baked = false;
        for (from, to, d) in spans {
            if d == 0 {
                continue;
            }
            frames::load_drawings(e, &[d]);
            let strokes = if vector {
                lines_tool::strokes_of_drawing(e, d)
            } else {
                Vec::new()
            };
            let erased = strokes.iter().any(|st| st.erase || !st.clip.is_empty());
            if vector && !strokes.is_empty() && !erased {
                let shapes: Vec<Value> = strokes
                    .iter()
                    .filter(|st| st.point_count() >= 2)
                    .map(|st| {
                        let v: Vec<[f32; 2]> = st.pts.chunks(STRIDE).map(|p| [p[0], p[1]]).collect();
                        let zero = vec![[0.0f32, 0.0]; v.len()];
                        let n = u32::from_str_radix(st.color.trim_start_matches('#'), 16).unwrap_or(0);
                        let rgb = [((n >> 16) & 255) as f32 / 255.0, ((n >> 8) & 255) as f32 / 255.0, (n & 255) as f32 / 255.0, 1.0];
                        json!({
                            "ty": "gr",
                            "it": [
                                {"ty": "sh", "ks": {"a": 0, "k": {"c": false, "v": v, "i": zero, "o": zero}}},
                                {"ty": "st", "c": {"a": 0, "k": rgb}, "o": {"a": 0, "k": st.opacity * 100.0}, "w": {"a": 0, "k": st.radius * 2.0}, "lc": 2, "lj": 2},
                                {"ty": "tr", "p": {"a": 0, "k": [0, 0]}, "a": {"a": 0, "k": [0, 0]}, "s": {"a": 0, "k": [100, 100]}, "r": {"a": 0, "k": 0}, "o": {"a": 0, "k": 100}}
                            ],
                        })
                    })
                    .collect();
                layers.push(json!({
                    "ty": 4, "ind": ind, "nm": format!("{} {}", l.name, from + 1),
                    "ip": from, "op": to, "st": 0, "sr": 1, "ao": 0,
                    "ks": ks, "shapes": shapes,
                }));
            } else {
                // a picture of the drawing, on its frames
                let rgba = e.painter.drawing_rgba(d);
                if rgba.iter().skip(3).step_by(4).all(|a| *a == 0) {
                    continue;
                }
                let mut png = Vec::new();
                {
                    use image::ImageEncoder;
                    image::codecs::png::PngEncoder::new(&mut png)
                        .write_image(&rgba, w, h, image::ExtendedColorType::Rgba8)
                        .map_err(|x| x.to_string())?;
                }
                use base64_engine::encode;
                let id = format!("image_{}", assets.len());
                assets.push(json!({"id": id, "w": w, "h": h, "u": "", "p": format!("data:image/png;base64,{}", encode(&png)), "e": 1}));
                layers.push(json!({
                    "ty": 2, "ind": ind, "nm": format!("{} {}", l.name, from + 1), "refId": id,
                    "ip": from, "op": to, "st": 0, "sr": 1, "ao": 0, "ks": ks,
                }));
                baked = true;
            }
            ind += 1;
        }
        if baked {
            pictures.push(l.name.clone());
        }
    }
    let doc = json!({
        "v": "5.7.4",
        "fr": s.fps.max(1),
        "ip": 0,
        "op": len,
        "w": w,
        "h": h,
        "nm": s.project.name,
        "ddd": 0,
        "assets": assets,
        "layers": layers,
    });
    Ok((doc, pictures))
}

/// Writes `<stem>.json` into `dir`.
pub fn write(
    e: &mut Engine,
    s: &mut State,
    dir: &Path,
    stem: &str,
) -> Result<Vec<PathBuf>, String> {
    let (doc, pictures) = build(e, s)?;
    let p = dir.join(format!("{stem}.json"));
    std::fs::write(&p, serde_json::to_vec(&doc).map_err(|x| x.to_string())?)
        .map_err(|x| x.to_string())?;
    s.game_export.note = if pictures.is_empty() {
        "Everything went in as vectors.".into()
    } else {
        format!(
            "Went in as pictures (not vector layers, or with erased marks): {}.",
            pictures.join(", ")
        )
    };
    Ok(vec![p])
}

/// Base64 (standard, padded) for the embedded pictures.
mod base64_engine {
    pub fn encode(b: &[u8]) -> String {
        data_encoding::BASE64.encode(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::{Phase, Sample};
    use crate::state::{Action, Tool};
    use std::time::Instant;

    #[test]
    fn a_line_layer_goes_in_as_vectors() {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        s.workspace = crate::state::Workspace::Draw;
        let mut e = Engine::new(200, 150);
        e.tick(&mut s, Instant::now());
        s.tool = Tool::Brush;
        s.view.zoom = 1.0;
        s.settings.quick_shape = false;
        s.settings.hold_to_move = false;
        s.settings.hold_to_pick = false;
        s.brush_id = "deevad-liner".into();
        s.set_brush_px(5.0);
        s.colour = [1.0, 0.0, 0.0, 1.0];
        e.apply(&mut s, &Action::Other("Layer: new vector layer".into()));
        e.tick(&mut s, Instant::now());
        for (i, x) in [20.0f32, 40.0, 60.0, 80.0].iter().enumerate() {
            let phase = match i {
                0 => Phase::Down,
                3 => Phase::Up,
                _ => Phase::Move,
            };
            e.pointer(
                &mut s,
                phase,
                Sample {
                    x: *x,
                    y: 50.0,
                    pressure: 0.7,
                    tilt: (0.0, 0.0),
                    ms: i as u32 * 10,
                },
            );
        }
        e.tick(&mut s, Instant::now());
        // only the vector layer shows
        let lines = e.painter.active_layer();
        for (i, t) in s.sheet.tracks.iter().enumerate() {
            if t.layer != lines {
                s.layers[i].visible = false;
            }
        }
        let (doc, pictures) = build(&mut e, &s).unwrap();
        assert!(pictures.is_empty(), "{pictures:?}");
        let layers = doc["layers"].as_array().unwrap();
        assert!(!layers.is_empty());
        let l = &layers[0];
        assert_eq!(l["ty"], 4);
        let gr = &l["shapes"][0]["it"];
        assert_eq!(gr[0]["ty"], "sh");
        assert!(gr[0]["ks"]["k"]["v"].as_array().unwrap().len() >= 2);
        assert_eq!(gr[1]["ty"], "st");
        assert_eq!(gr[1]["c"]["k"][0], 1.0);
        assert!(doc["assets"].as_array().unwrap().is_empty());
    }

    #[test]
    fn eases_curves_and_bent_paths_go_in_as_lotties_own() {
        let mut a = ppstudio::MotionKey::plain(0, 1.0, (0.0, 0.0), 1.0, 0.0, "curve");
        a.curve = Some([0.7, 0.0, 0.9, 0.6]);
        a.path_out = Some([60.0, -120.0]);
        let b = ppstudio::MotionKey::plain(20, 1.0, (200.0, 0.0), 1.0, 0.0, "in");
        let c = ppstudio::MotionKey::plain(30, 1.0, (200.0, 50.0), 1.0, 0.0, "linear");
        let t = transform(&[a, b, c], (400, 300));
        let p = &t["p"]["k"];
        assert_eq!(p[0]["o"]["x"], json!([0.7f32]));
        assert_eq!(p[0]["i"]["y"], json!([0.6f32]));
        assert_eq!(p[0]["to"], json!([60.0, -120.0]));
        assert_eq!(p[0]["ti"], json!([0.0, 0.0]));
        // a straight stretch: no tangents, its ease as a curve
        assert_eq!(p[1]["to"], json!([0.0, 0.0]));
        assert_eq!(p[1]["i"]["y"], json!([1.0f32 / 3.0]));
        // the opacity eases the same way, one curve each value
        assert_eq!(t["o"]["k"][0]["o"]["x"], json!([0.7f32]));
        assert!(t["o"]["k"][2].get("o").is_none());
    }
}
