//! WebAssembly bindings for the Krayumi grader, its feedback, and the drills (`crates/drills`:
//! each drill's target and a round's score, shared with the native app).

use serde::Serialize;
use wasm_bindgen::prelude::*;

fn js_err(e: impl std::fmt::Debug) -> JsError {
    JsError::new(&format!("{e:?}"))
}

fn to_js<T: Serialize>(v: &T) -> Result<JsValue, JsError> {
    v.serialize(&serde_wasm_bindgen::Serializer::json_compatible())
        .map_err(|e| JsError::new(&e.to_string()))
}

/// Grade a drawing against a reference. Both are grayscale, `width * height`
/// bytes (0 = black, 255 = white).
///
/// `options` is `undefined`/`null`, an object, or a JSON string:
/// `{ category?, weights?, curve?, strokes?, keypoints? }` (camelCase, see
/// `grader::GradeOptions`). Returns the `grader::Grade` as a plain JS object
/// (`None` becomes `null`), its score the drills' (`drills::score::grade_picture`), with
/// `offPx`, `tips` (`{title, text, lesson}`, the worst first), `praiseText` and `shown`
/// (where it's off, in the drawing's pixels: [`shown_json`]).
#[wasm_bindgen]
pub fn grade(
    width: u32,
    height: u32,
    drawing: Vec<u8>,
    reference: Vec<u8>,
    options: JsValue,
) -> Result<JsValue, JsError> {
    let opts: grader::GradeOptions = if options.is_undefined() || options.is_null() {
        grader::GradeOptions::default()
    } else if let Some(s) = options.as_string() {
        serde_json::from_str(&s).map_err(|e| JsError::new(&format!("bad options: {e}")))?
    } else {
        serde_wasm_bindgen::from_value(options)
            .map_err(|e| JsError::new(&format!("bad options: {e}")))?
    };
    let d = grader::Gray::new(width, height, drawing).map_err(js_err)?;
    let r = grader::Gray::new(width, height, reference).map_err(js_err)?;
    let r = drills::score::grade_picture(&d, &r, &opts).map_err(js_err)?;
    let mut o = serde_json::to_value(&r.grade).map_err(|e| JsError::new(&e.to_string()))?;
    o["offPx"] = serde_json::json!(r.off_px);
    o["tips"] = serde_json::json!(r.tips);
    o["praiseText"] = serde_json::json!(r.praise);
    o["shown"] = shown_json(&r.shown);
    to_js(&o)
}

/// `{ drawn: [x, y, worth…], asked: [x, y, missing…], greys: [x, y, off…], cell }`: flat, three
/// numbers each (thousands of them).
fn shown_json(s: &drills::precise::Shown) -> serde_json::Value {
    let r = |v: f64| (v * 100.0).round() / 100.0;
    let flat = |v: Vec<[f64; 3]>| v.into_iter().flatten().map(r).collect::<Vec<_>>();
    serde_json::json!({
        "drawn": flat(s.drawn.iter().map(|(p, w)| [p.x, p.y, *w]).collect()),
        "asked": flat(s.asked.iter().map(|(p, m)| [p.x, p.y, f64::from(u8::from(*m))]).collect()),
        "greys": flat(s.greys.iter().map(|(p, v)| [p.x, p.y, *v]).collect()),
        "cell": drills::precise::Shown::CELL,
    })
}

/// Default weights for a category id (`anime`, `real-life`, `animals`,
/// `environment`, `fundamentals`).
#[wasm_bindgen(js_name = defaultWeights)]
pub fn default_weights(category: &str) -> Result<JsValue, JsError> {
    let c: grader::Category = serde_json::from_value(serde_json::Value::String(category.into()))
        .map_err(|e| JsError::new(&format!("unknown category: {e}")))?;
    to_js(&grader::Weights::for_category(c))
}

#[derive(serde::Deserialize)]
struct NamedValue {
    name: String,
    value: f32,
}

/// Turn a grade's `measurements` (`[{name, value}]`) into ranked tips:
/// `{ fixes: Item[], praise: Item | null }`. `seed` picks tip wordings
/// (use something stable per attempt, e.g. its timestamp). `mode`: "finished"
/// (default) or "sketch".
#[wasm_bindgen]
pub fn feedback(
    measurements: JsValue,
    category: &str,
    seed: u32,
    mode: Option<String>,
) -> Result<JsValue, JsError> {
    let ms: Vec<NamedValue> =
        serde_wasm_bindgen::from_value(measurements).map_err(|e| JsError::new(&e.to_string()))?;
    let pairs: Vec<(String, f32)> = ms.into_iter().map(|m| (m.name, m.value)).collect();
    let mode = mode.as_deref().unwrap_or("finished");
    let f = feedback::feedback_for(feedback::Library::builtin(), &pairs, category, mode, seed);
    f.serialize(&serde_wasm_bindgen::Serializer::json_compatible())
        .map_err(|e| JsError::new(&e.to_string()))
}

fn pt(p: drills::svg::Pt) -> serde_json::Value {
    serde_json::json!({ "x": p.x, "y": p.y })
}

fn pt_of(v: &serde_json::Value) -> Option<drills::svg::Pt> {
    Some(drills::svg::Pt {
        x: v["x"].as_f64()?,
        y: v["y"].as_f64()?,
    })
}

fn pair_of(v: &serde_json::Value) -> Option<(drills::svg::Pt, drills::svg::Pt)> {
    Some((pt_of(&v["a"])?, pt_of(&v["b"])?))
}

/// A target as the website has it (`DrillTarget`): the fields it has, and no others.
fn target_json(t: &drills::Target) -> serde_json::Value {
    let mut o = serde_json::Map::new();
    o.insert("prompt".into(), t.prompt.clone().into());
    o.insert("answer".into(), t.answer.clone().into());
    if let Some(g) = &t.guide {
        o.insert("guide".into(), g.clone().into());
    }
    if let Some((a, b)) = t.segment {
        o.insert(
            "segment".into(),
            serde_json::json!({ "a": pt(a), "b": pt(b) }),
        );
    }
    if let Some(a) = t.angle {
        o.insert("angle".into(), a.into());
    }
    if let Some((a, b)) = t.taper {
        o.insert(
            "taper".into(),
            serde_json::json!({ "a": pt(a), "b": pt(b) }),
        );
    }
    serde_json::Value::Object(o)
}

/// A drill's target for a seed on a `w` × `h` canvas (`DrillTarget`: `prompt`, `answer`,
/// `guide?`, `segment?`, `angle?`, `taper?`), or `null` for an unknown drill.
#[wasm_bindgen(js_name = drillTarget)]
pub fn drill_target(id: &str, seed: u32, w: f64, h: f64) -> Result<JsValue, JsError> {
    match drills::target(id, seed, w, h) {
        Some(t) => to_js(&target_json(&t)),
        None => Ok(JsValue::NULL),
    }
}

/// Scores one drill round. `drawing` and `answer` are grey, `width * height` bytes (the
/// answer: the target's `answer` SVG, or a real picture, drawn on white); `strokes` the
/// round's strokes; `target` the round's `DrillTarget`, whole (without its answer's lines and
/// its marks the score would be another than the app's). Returns `{ score, graderScore,
/// lineConfidence, line, offPx, offGrey, tips, praiseText, shown }` (see [`grade`]).
#[wasm_bindgen(js_name = drillRound)]
pub fn drill_round(
    id: &str,
    width: u32,
    height: u32,
    drawing: Vec<u8>,
    answer: Vec<u8>,
    strokes: JsValue,
    target: JsValue,
) -> Result<JsValue, JsError> {
    let drill = drills::drill(id).ok_or_else(|| JsError::new(&format!("no drill {id}")))?;
    let strokes: Vec<grader::Stroke> = if strokes.is_undefined() || strokes.is_null() {
        Vec::new()
    } else {
        serde_wasm_bindgen::from_value(strokes)
            .map_err(|e| JsError::new(&format!("bad strokes: {e}")))?
    };
    let t: serde_json::Value = if target.is_undefined() || target.is_null() {
        serde_json::Value::Null
    } else {
        serde_wasm_bindgen::from_value(target)
            .map_err(|e| JsError::new(&format!("bad target: {e}")))?
    };
    let target = drills::Target {
        answer: t["answer"].as_str().unwrap_or("").into(),
        guide: t["guide"].as_str().map(String::from),
        segment: pair_of(&t["segment"]),
        angle: t["angle"].as_f64(),
        taper: pair_of(&t["taper"]),
        ..Default::default()
    };
    let r = drills::score::grade_round(
        drill,
        width as usize,
        height as usize,
        &drawing,
        &answer,
        &strokes,
        &target,
    );
    let line = r.line.map(|l| {
        let mut o = serde_json::Map::new();
        o.insert("straightness".into(), l.straightness.into());
        if let Some(v) = l.endpoint_error {
            o.insert("endpointError".into(), v.into());
        }
        if let Some(v) = l.angle_error {
            o.insert("angleError".into(), v.into());
        }
        if target.taper.is_some() {
            o.insert(
                "taper".into(),
                l.taper.map_or(serde_json::Value::Null, |t| {
                    serde_json::json!({ "drop": t.drop, "steadiness": t.steadiness, "score": t.score })
                }),
            );
        }
        o.insert("score".into(), l.score.into());
        serde_json::Value::Object(o)
    });
    to_js(&serde_json::json!({
        "score": r.score,
        "graderScore": r.grader_score,
        "lineConfidence": r.line_confidence,
        "line": line,
        "offPx": r.off_px,
        "offGrey": r.off_grey,
        "tips": r.tips,
        "praiseText": r.praise,
        "shown": shown_json(&r.shown),
    }))
}
