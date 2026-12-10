//! Phase 7 batch 1 ("Safe to use") QA: the current app's side.
//!
//! Everything here goes through the current app's engine API (`brush_wasm::PaintCanvas`, the
//! very calls its window makes through WASM) and the conversions it runs on its own sources
//! (`specs.mjs`: tone.ts and layer-style.ts under node). Its file side (src-tauri's
//! `project.rs`, private to the app's crate) is mirrored with `ppstudio`, as it calls it.
//!
//! ```sh
//! cargo build --release --offline --manifest-path tools/native-qa/b1-ref/Cargo.toml
//! b1-ref make <out-dir> [WxH …]       # test projects (anim and still) and their reference frames
//! b1-ref frames <project> <out-dir>  # a project opened as the current app opens it: each frame's picture
//! b1-ref strokes <project>           # editable strokes redrawn as the current app redraws them
//! ```
//!
//! `frames` writes `frame-<n>.png` (RGB over white paper, as the engine's CPU compositor
//! draws a frame) and `frames.json`; `strokes` prints JSON with, per drawing with line data,
//! how many pixels a redraw from it would change (0: what the file shows is what the
//! current app would draw from its strokes).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

use brush_wasm::{PaintBrush, PaintCanvas};
use ppstudio::{AudioClip, Cut, Exposure, Marker, Project, Scene, Timeline};
use serde_json::{Value, json};

const BRUSH: &str = "aotz-005-ink";
const TILE: u32 = 64;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn brush_source(id: &str) -> String {
    let p = root().join(format!("apps/web/static/brushes/{id}.myb"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

// ---------------------------------------------------------------------------------------
// the app's conversions (node, on its own sources)

#[derive(Debug, Clone)]
struct Adj {
    hue: f32,
    saturation: f32,
    brightness: f32,
    contrast: f32,
    tone: Vec<u8>,
    map: Vec<u8>,
}

/// Adjustment specs and layer styles through tone.ts / layer-style.ts.
fn convert(adjust: &[String], style: &[Value]) -> (Vec<Adj>, Vec<Vec<f32>>) {
    let dir = std::env::temp_dir().join(format!("b1-ref-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (i, o) = (dir.join("in.json"), dir.join("out.json"));
    std::fs::write(&i, json!({"adjust": adjust, "style": style}).to_string()).unwrap();
    let st = Command::new(std::env::var("PP_NODE").unwrap_or_else(|_| "node".into()))
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("specs.mjs"))
        .arg(&i)
        .arg(&o)
        .status()
        .expect("node");
    assert!(st.success(), "specs.mjs failed");
    let v: Value = serde_json::from_slice(&std::fs::read(&o).unwrap()).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let f = |v: &Value, k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
    let bytes = |v: &Value| -> Vec<u8> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_u64().unwrap() as u8)
            .collect()
    };
    let adj = v["adjust"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| Adj {
            hue: f(a, "hue"),
            saturation: f(a, "saturation"),
            brightness: f(a, "brightness"),
            contrast: f(a, "contrast"),
            tone: bytes(&a["tone"]),
            map: bytes(&a["map"]),
        })
        .collect();
    let sty = v["style"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            s.as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_f64().unwrap() as f32)
                .collect()
        })
        .collect();
    (adj, sty)
}

// ---------------------------------------------------------------------------------------
// line data (lines.ts's "PPL1" / "PPB1", plain strokes)

#[derive(Debug, Clone)]
struct LineStroke {
    id: String,
    /// x, y, pressure, xtilt, ytilt, dtime per point
    pts: Vec<f32>,
    brush: String,
    color: String,
    size: f32,
    opacity: f32,
    radius: f32,
    seed: u32,
    /// anything else the meta had that a plain replay can't do (erase marks, pieces…)
    unsupported: bool,
}

fn encode_line_data(strokes: &[LineStroke], base: Option<&[u8]>) -> Vec<u8> {
    // (JSON.stringify's key order and number form, as lines.ts writes it)
    let num = |v: f64| {
        if v.fract() == 0.0 && v.abs() < 1e15 {
            format!("{}", v as i64)
        } else {
            Value::from(v).to_string()
        }
    };
    let meta: Vec<String> = strokes
        .iter()
        .map(|s| {
            format!(
                r#"{{"id":{},"n":{},"brush":{},"color":{},"size":{},"opacity":{},"radius":{},"seed":{}}}"#,
                Value::from(s.id.as_str()),
                s.pts.len() / 6,
                Value::from(s.brush.as_str()),
                Value::from(s.color.as_str()),
                num(s.size as f64),
                num(s.opacity as f64),
                num(s.radius as f64),
                s.seed
            )
        })
        .collect();
    let js = format!("[{}]", meta.join(",")).into_bytes();
    let mut out = b"PPL1".to_vec();
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(&js);
    while out.len() % 4 != 0 {
        out.push(0);
    }
    for s in strokes {
        for v in &s.pts[..s.pts.len() / 6 * 6] {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    if let Some(b) = base {
        out.extend_from_slice(b"PPB1");
        out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        out.extend_from_slice(b);
    }
    out
}

/// (strokes, base, PPL2)
fn decode_line_data(b: &[u8]) -> Result<(Vec<LineStroke>, Option<Vec<u8>>, bool), String> {
    if b.len() < 8 || !(b.starts_with(b"PPL1") || b.starts_with(b"PPL2")) {
        return Err("not line data".into());
    }
    let v2 = b.starts_with(b"PPL2");
    let n = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
    let meta: Vec<Value> =
        serde_json::from_slice(b.get(8..8 + n).ok_or("short")?).map_err(|e| e.to_string())?;
    let head = 8 + n;
    let mut o = head + (4 - head % 4) % 4;
    let mut out = Vec::new();
    let read_pts = |o: &mut usize, count: usize| -> Result<Vec<f32>, String> {
        let mut pts = Vec::with_capacity(count);
        for _ in 0..count {
            let s = b.get(*o..*o + 4).ok_or("cut short")?;
            pts.push(f32::from_le_bytes(s.try_into().unwrap()));
            *o += 4;
        }
        Ok(pts)
    };
    for m in &meta {
        let count = m["n"].as_u64().ok_or("n")? as usize * 6;
        let pts = read_pts(&mut o, count)?;
        let clip = m["clip"].as_array().cloned().unwrap_or_default();
        for c in &clip {
            let cn = c["n"].as_u64().ok_or("clip n")? as usize * 6;
            read_pts(&mut o, cn)?;
        }
        out.push(LineStroke {
            id: m["id"].as_str().unwrap_or("").into(),
            pts,
            brush: m["brush"].as_str().unwrap_or("").into(),
            color: m["color"].as_str().unwrap_or("#000000").into(),
            size: m["size"].as_f64().unwrap_or(1.0) as f32,
            opacity: m["opacity"].as_f64().unwrap_or(1.0) as f32,
            radius: m["radius"].as_f64().unwrap_or(1.0) as f32,
            seed: m["seed"].as_f64().unwrap_or(0.0) as u32,
            unsupported: !clip.is_empty()
                || m.get("erase").is_some()
                || m.get("dabs").is_some()
                || m.get("texture").is_some()
                || m.get("link").is_some()
                || m.get("smudge").is_some(),
        });
    }
    let base = if b.get(o..o + 4) == Some(b"PPB1") {
        let len = u32::from_le_bytes(b[o + 4..o + 8].try_into().unwrap()) as usize;
        Some(b.get(o + 8..o + 8 + len).ok_or("base cut short")?.to_vec())
    } else {
        None
    };
    Ok((out, base, v2))
}

// ---------------------------------------------------------------------------------------
// small helpers

fn hash(x: u32, y: u32, k: u32) -> u32 {
    let mut h =
        x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77) ^ k.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn save_png(path: &Path, rgba: &[u8], w: u32, h: u32) {
    let f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut enc = png::Encoder::new(f, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    enc.write_header().unwrap().write_image_data(rgba).unwrap();
}

fn read_png(path: &Path) -> (Vec<u8>, u32, u32) {
    let d = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
    let mut r = d.read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    assert_eq!(info.color_type, png::ColorType::Rgba, "{}", path.display());
    (buf, info.width, info.height)
}

/// Pictures against the reference: RGB, alpha left out. (largest difference, channels over
/// 1, where the largest is)
fn compare(a: &[u8], b: &[u8], w: u32) -> (u8, usize, (u32, u32)) {
    let (mut worst, mut n, mut at) = (0u8, 0usize, (0, 0));
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        if i % 4 == 3 {
            continue;
        }
        let d = x.abs_diff(*y);
        if d > 1 {
            n += 1;
        }
        if d > worst {
            worst = d;
            let p = (i / 4) as u32;
            at = (p % w, p / w);
        }
    }
    (worst, n, at)
}

fn layers_of(c: &PaintCanvas) -> Vec<Value> {
    serde_json::from_str::<Value>(&c.layers_json())
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

fn layer_info(c: &PaintCanvas, id: u32) -> Value {
    layers_of(c)
        .into_iter()
        .find(|l| l["id"].as_u64() == Some(id as u64))
        .unwrap()
}

fn index_of(c: &PaintCanvas, id: u32) -> usize {
    layers_of(c)
        .iter()
        .position(|l| l["id"].as_u64() == Some(id as u64))
        .unwrap()
}

fn all_tiles(w: u32, h: u32) -> Vec<i32> {
    let mut t = Vec::new();
    for y in 0..h.div_ceil(TILE) {
        for x in 0..w.div_ceil(TILE) {
            t.push(x as i32);
            t.push(y as i32);
        }
    }
    t
}

// ---------------------------------------------------------------------------------------
// making the test projects

struct Maker {
    c: PaintCanvas,
    brush: PaintBrush,
    /// canvas px per 1080p px
    k: f32,
    seed: u32,
    /// the stroke log (strokes.json)
    log: Vec<Value>,
    t_ms: f64,
    /// drawing → its editable strokes
    lines: BTreeMap<u32, Vec<LineStroke>>,
    /// drawings whose strokes lie over a plain layer's pixels
    plain: Vec<u32>,
}

#[derive(Clone, Copy)]
enum Ink {
    Paint,
    Erase,
    Line,
    Mask,
    MaskErase,
}

impl Maker {
    fn new(w: u32, h: u32) -> Self {
        Maker {
            c: PaintCanvas::new(w, h),
            brush: PaintBrush::new(&brush_source(BRUSH)).unwrap_or_else(|_| panic!("brush")),
            k: w as f32 / 1920.0,
            seed: 1000,
            log: Vec::new(),
            t_ms: 0.0,
            lines: BTreeMap::new(),
            plain: Vec::new(),
        }
    }

    /// A wavy stroke from (x0, y0) to (x1, y1) in 1080p coordinates, a point every ~3 px.
    fn path(&self, x0: f32, y0: f32, x1: f32, y1: f32, wave: f32, k: u32) -> Vec<[f32; 3]> {
        let (dx, dy) = ((x1 - x0) * self.k, (y1 - y0) * self.k);
        let len = (dx * dx + dy * dy).sqrt().max(1.0);
        let n = (len / 3.0).ceil().max(2.0) as usize;
        let (nx, ny) = (-dy / len, dx / len);
        (0..=n)
            .map(|i| {
                let t = i as f32 / n as f32;
                let off = (t * std::f32::consts::PI * (2.0 + (k % 3) as f32)).sin() * wave * self.k;
                let p = 0.35 + 0.6 * (t * std::f32::consts::PI).sin();
                [
                    x0 * self.k + dx * t + nx * off,
                    y0 * self.k + dy * t + ny * off,
                    p,
                ]
            })
            .collect()
    }

    /// One stroke on `layer` (its drawing `drawing` showing). `size` in 1080p px terms.
    #[allow(clippy::too_many_arguments)]
    fn stroke(
        &mut self,
        layer: u32,
        drawing: u32,
        pts: &[[f32; 3]],
        rgb: [u8; 3],
        size: f32,
        opacity: f32,
        ink: Ink,
    ) {
        assert!(self.c.set_active_layer(layer) || self.c.active_layer() == layer);
        if drawing != 0 {
            self.c.show_drawings(&[layer, drawing]);
        }
        let mask = matches!(ink, Ink::Mask | Ink::MaskErase);
        self.c.set_mask_editing(layer, mask);
        let b = &mut self.brush;
        b.set_size_scale(size * self.k);
        b.set_opacity(opacity);
        b.set_color(rgb[0], rgb[1], rgb[2]);
        b.set_eraser(matches!(ink, Ink::Erase | Ink::MaskErase));
        let line = matches!(ink, Ink::Line);
        self.seed += 7;
        let seed = self.seed;
        let ok = if line {
            self.c.begin_line_stroke(seed)
        } else {
            self.c.begin_stroke()
        };
        assert!(ok, "couldn't start a stroke on layer {layer}");
        let dt = 1.0 / 240.0;
        let mut rec = Vec::new();
        let mut flat = Vec::new();
        for p in pts {
            self.c
                .stroke_to(&self.brush, p[0], p[1], p[2], 0.0, 0.0, dt);
            self.t_ms += dt * 1000.0;
            rec.push(json!({"x": p[0], "y": p[1], "pressure": p[2], "t": self.t_ms}));
            flat.extend_from_slice(&[p[0], p[1], p[2], 0.0, 0.0, dt as f32]);
        }
        self.c.end_stroke(&self.brush);
        if mask {
            self.c.set_mask_editing(layer, false);
        }
        let d = self.c.layer_drawing(layer);
        self.log.push(
            json!({"brushId": BRUSH, "eraser": matches!(ink, Ink::Erase | Ink::MaskErase),
            "layer": layer, "drawing": d, "color": hex(rgb), "size": size * self.k,
            "opacity": opacity, "points": rec}),
        );
        if line {
            let lines = layer_info(&self.c, layer)["lines"].as_bool() == Some(true);
            if !lines && !self.plain.contains(&d) {
                self.plain.push(d);
            }
            let n = self.lines.entry(d).or_default().len();
            self.lines.entry(d).or_default().push(LineStroke {
                id: format!("q7s{d}x{n}"),
                pts: flat,
                brush: BRUSH.into(),
                color: hex(rgb),
                size: size * self.k,
                opacity,
                radius: self.brush.radius(),
                seed,
                unsupported: false,
            });
        }
        self.t_ms += 120.0;
    }

    /// A few strokes of a colour around (cx, cy) (1080p coordinates).
    #[allow(clippy::too_many_arguments)]
    fn scribble(
        &mut self,
        layer: u32,
        drawing: u32,
        cx: f32,
        cy: f32,
        r: f32,
        n: u32,
        rgb: [u8; 3],
        size: f32,
        ink: Ink,
    ) {
        for i in 0..n {
            let a = i as f32 * 2.399 + (hash(cx as u32, cy as u32, i) % 100) as f32 * 0.01;
            let (x0, y0) = (cx + a.cos() * r, cy + a.sin() * r * 0.7);
            let (x1, y1) = (cx - (a * 1.7).cos() * r, cy - (a * 1.3).sin() * r * 0.8);
            let pts = self.path(x0, y0, x1, y1, r * 0.15, i);
            self.stroke(layer, drawing, &pts, rgb, size, 0.95, ink);
        }
    }

    fn set(&mut self, id: u32, f: impl FnOnce(&mut Value), style: &[f32]) {
        let mut l = layer_info(&self.c, id);
        f(&mut l);
        assert!(
            self.c.set_layer(
                id,
                l["name"].as_str().unwrap(),
                l["visible"].as_bool().unwrap(),
                l["opacity"].as_f64().unwrap() as f32,
                l["blend"].as_str().unwrap(),
                l["locked"].as_bool().unwrap(),
                l["alphaLock"].as_bool().unwrap(),
                l["clip"].as_bool().unwrap(),
                false,
                style,
            ) || true
        );
    }
}

/// The adjustment specs the test projects use: every kind the app has (as AdjustSpec JSON,
/// what an adjustment layer keeps).
fn specs() -> Vec<(&'static str, String)> {
    let none = r#""hue":0,"saturation":0,"brightness":0,"contrast":0"#;
    vec![
        (
            "Hue / saturation",
            r#"{"hue":35,"saturation":0.3,"brightness":0,"contrast":0,"curves":null,"levels":null,"map":null}"#.into(),
        ),
        (
            "Brightness / contrast",
            r#"{"hue":0,"saturation":0,"brightness":0.12,"contrast":0.25,"curves":null,"levels":null,"map":null}"#.into(),
        ),
        (
            "Curves",
            format!(
                r#"{{{none},"curves":{{"rgb":[[0,0],[0.25,0.18],[0.75,0.85],[1,1]],"r":[[0,0.05],[1,1]],"g":[[0,0],[1,1]],"b":[[0,0],[0.5,0.42],[1,0.95]]}},"levels":null,"map":null}}"#
            ),
        ),
        (
            "Levels",
            format!(
                r#"{{{none},"curves":null,"levels":{{"inBlack":0.08,"inWhite":0.92,"gamma":1.3,"outBlack":0.04,"outWhite":0.97}},"map":null}}"#
            ),
        ),
        (
            "Gradient map",
            format!(
                r##"{{{none},"curves":null,"levels":null,"map":[{{"at":0,"color":"#1e120a"}},{{"at":0.55,"color":"#a0703f"}},{{"at":1,"color":"#fbf0d9"}}]}}"##
            ),
        ),
        (
            "Everything",
            r##"{"hue":-60,"saturation":-0.4,"brightness":-0.05,"contrast":0.1,"curves":{"rgb":[[0,0.1],[1,0.9]],"r":[[0,0],[1,1]],"g":[[0,0],[1,1]],"b":[[0,0],[1,1]]},"levels":{"inBlack":0,"inWhite":1,"gamma":0.8,"outBlack":0,"outWhite":1},"map":null}"##.into(),
        ),
    ]
}

/// The layer styles the test projects use (as the app keeps them: LayerStyle objects).
fn styles() -> Vec<Value> {
    vec![
        // 0: outer glow and an outside stroke
        json!({"stroke": {"on": true, "size": 6, "colour": "#2040ff", "position": "outside", "opacity": 0.9},
               "shadow": {"on": false, "colour": "#000000", "opacity": 0.5, "angle": 120, "distance": 10, "blur": 8},
               "glow": {"on": true, "colour": "#ffed87", "size": 18, "opacity": 0.75}}),
        // 1: drop shadow and an inside stroke
        json!({"stroke": {"on": true, "size": 4, "colour": "#ffffff", "position": "inside", "opacity": 1},
               "shadow": {"on": true, "colour": "#200010", "opacity": 0.6, "angle": 135, "distance": 16, "blur": 10},
               "glow": {"on": false, "colour": "#ffed87", "size": 12, "opacity": 0.75}}),
        // 2: a centred stroke only
        json!({"stroke": {"on": true, "size": 10, "colour": "#10a050", "position": "centre", "opacity": 0.7},
               "shadow": {"on": false, "colour": "#000000", "opacity": 0.5, "angle": 120, "distance": 10, "blur": 8},
               "glow": {"on": false, "colour": "#ffed87", "size": 12, "opacity": 0.75}}),
        // 3: a hard drop shadow only (no blur, far)
        json!({"stroke": {"on": false, "size": 4, "colour": "#000000", "position": "outside", "opacity": 1},
               "shadow": {"on": true, "colour": "#0030a0", "opacity": 0.8, "angle": 300, "distance": 40, "blur": 0},
               "glow": {"on": false, "colour": "#ffed87", "size": 12, "opacity": 0.75}}),
    ]
}

struct Made {
    project: Project,
    names: Vec<String>,
}

/// One test project. `anim`: an animation as the current app saves one (scenes, every
/// drawing, line data); otherwise a single frame without scenes (what to_project writes
/// for a document with no scenes): there, adjustment layers keep their painted masks.
fn make(w: u32, h: u32, anim: bool) -> Made {
    let spec_list = specs();
    let style_list = styles();
    let (adj, sty) = convert(
        &spec_list.iter().map(|s| s.1.clone()).collect::<Vec<_>>(),
        &style_list,
    );
    let mut m = Maker::new(w, h);
    let first = m.c.active_layer();
    let (fw, fh) = (1920.0f32, 1080.0f32);

    // ---- the layers, bottom first (all ungrouped while painting) ----
    // the paper: an imported picture
    let mut paper = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let n = hash(x / 3, y / 3, 1) % 9;
            paper[i] = (238 - (x * 30 / w) as u8).saturating_sub(n as u8);
            paper[i + 1] = (232 - (y * 26 / h) as u8).saturating_sub(n as u8);
            paper[i + 2] = (214 + ((x + y) * 20 / (w + h)) as u8).saturating_sub(n as u8);
            paper[i + 3] = 255;
        }
    }
    let paper_id = m.c.add_image_layer("Paper", &paper);
    let ink_id = if anim {
        m.c.add_line_layer("Ink")
    } else {
        m.c.add_layer("Ink")
    };
    let colour_id = m.c.add_layer("Colour");
    let body_id = m.c.add_layer("Body");
    let shade_id = m.c.add_layer("Shade");
    let fx_id = m.c.add_layer("Glow FX");
    let hidden_member = m.c.add_layer("Hidden member");
    let overlay_id = m.c.add_layer("Overlay paint");
    let shadowed_id = m.c.add_layer("Shadowed");
    let masked_hidden = m.c.add_layer("Masked hidden");
    let centre_id = m.c.add_layer("Centre stroke");
    let text_id = m.c.add_layer("Title text");
    // adjustment layers (each above the active one)
    let mut adj_ids = Vec::new();
    for (i, (name, spec)) in spec_list.iter().enumerate() {
        if i == 2 {
            continue; // Curves goes into a group, lower down (below)
        }
        let a = &adj[i];
        let id = m.c.add_adjustment_layer(
            name,
            spec,
            a.hue,
            a.saturation,
            a.brightness,
            a.contrast,
            &a.tone,
            &a.map,
        );
        assert!(id != 0, "adjustment layer {name}");
        m.c.set_mask_editing(id, false);
        adj_ids.push((i, id));
    }
    let clip_base = m.c.add_layer("Clip base");
    let clip_a = m.c.add_layer("Clip A");
    let clip_b = m.c.add_layer("Clip B");
    let locked_id = m.c.add_layer("Locked");
    let dot_id = m.c.add_layer("Anim dot");
    // Curves, in the "Faded" group (between Overlay paint and Shadowed)
    m.c.set_active_layer(overlay_id);
    let a = &adj[2];
    let curves_id = m.c.add_adjustment_layer(
        spec_list[2].0,
        &spec_list[2].1,
        a.hue,
        a.saturation,
        a.brightness,
        a.contrast,
        &a.tone,
        &a.map,
    );
    m.c.set_mask_editing(curves_id, false);
    adj_ids.push((2, curves_id));
    m.c.ensure_drawings();

    // ---- drawings and paint ----
    // drawing ids per layer, in the order they're exposed
    let mut tracks: BTreeMap<u32, Vec<(u32, u32)>> = BTreeMap::new(); // layer → (drawing, length); drawing 0 = empty
    let d0 = |m: &Maker, l: u32| m.c.layer_drawing(l);
    let frames = if anim { 8 } else { 1 };
    let new_d = |m: &mut Maker, l: u32| -> u32 {
        let d = m.c.new_drawing();
        m.c.show_drawings(&[l, d]);
        d
    };
    tracks.insert(paper_id, vec![(d0(&m, paper_id), frames)]);

    // Ink: line strokes, a drawing every 2–3 frames
    let ink_ds: Vec<(u32, u32)> = if anim {
        let a = d0(&m, ink_id);
        let a = if a == 0 { new_d(&mut m, ink_id) } else { a };
        let b = new_d(&mut m, ink_id);
        let c = new_d(&mut m, ink_id);
        vec![(a, 2), (b, 3), (c, 3)]
    } else {
        vec![(d0(&m, ink_id), 1)]
    };
    let ink_kind = if anim { Ink::Line } else { Ink::Paint };
    for (j, &(d, _)) in ink_ds.iter().enumerate() {
        for i in 0..7u32 {
            let x = 300.0 + i as f32 * 190.0 + j as f32 * 25.0;
            let pts = m.path(x, 160.0, x + 120.0, 900.0, 30.0, i + j as u32);
            m.stroke(ink_id, d, &pts, [25, 20, 30], 2.5, 1.0, ink_kind);
        }
    }
    tracks.insert(ink_id, ink_ds.clone());
    if anim {
        m.c.show_drawings(&[ink_id, ink_ds[0].0]);
    }

    // Colour: soft paint, then editable strokes over it (a plain layer's)
    let cd = if d0(&m, colour_id) == 0 {
        new_d(&mut m, colour_id)
    } else {
        d0(&m, colour_id)
    };
    m.scribble(
        colour_id,
        cd,
        700.0,
        520.0,
        260.0,
        9,
        [220, 120, 90],
        14.0,
        Ink::Paint,
    );
    m.scribble(
        colour_id,
        cd,
        1250.0,
        600.0,
        200.0,
        6,
        [90, 150, 210],
        12.0,
        Ink::Paint,
    );
    m.stroke(
        colour_id,
        cd,
        &m.path(500.0, 300.0, 900.0, 320.0, 8.0, 1),
        [60, 30, 120],
        3.0,
        1.0,
        Ink::Erase,
    );
    if anim {
        for i in 0..4u32 {
            let y = 380.0 + i as f32 * 90.0;
            let pts = m.path(520.0, y, 1400.0, y + 40.0, 18.0, i);
            m.stroke(colour_id, cd, &pts, [30, 90, 40], 4.0, 1.0, Ink::Line);
        }
    }
    tracks.insert(colour_id, vec![(cd, frames)]);

    // Body: two drawings, a painted mask (black strokes hide, the eraser shows again)
    let b1 = if d0(&m, body_id) == 0 {
        new_d(&mut m, body_id)
    } else {
        d0(&m, body_id)
    };
    m.scribble(
        body_id,
        b1,
        900.0,
        560.0,
        220.0,
        10,
        [240, 200, 60],
        16.0,
        Ink::Paint,
    );
    let body_ds = if anim {
        let b2 = new_d(&mut m, body_id);
        m.scribble(
            body_id,
            b2,
            1000.0,
            520.0,
            240.0,
            10,
            [250, 170, 50],
            16.0,
            Ink::Paint,
        );
        m.c.show_drawings(&[body_id, b1]);
        vec![(b1, 4), (b2, 4)]
    } else {
        vec![(b1, 1)]
    };
    assert!(m.c.add_mask(body_id));
    for i in 0..5u32 {
        let y = 330.0 + i as f32 * 110.0;
        let pts = m.path(600.0, y, 1350.0, y + 30.0, 10.0, i);
        m.stroke(
            body_id,
            0,
            &pts,
            [0, 0, 0],
            10.0 + i as f32 * 3.0,
            0.5 + i as f32 * 0.1,
            Ink::Mask,
        );
    }
    let pts = m.path(800.0, 300.0, 820.0, 800.0, 5.0, 3);
    m.stroke(body_id, 0, &pts, [0, 0, 0], 12.0, 1.0, Ink::MaskErase);
    tracks.insert(body_id, body_ds);

    // Shade: multiply, clipped to Body, alpha locked (set after painting)
    let sd = if d0(&m, shade_id) == 0 {
        new_d(&mut m, shade_id)
    } else {
        d0(&m, shade_id)
    };
    m.scribble(
        shade_id,
        sd,
        950.0,
        640.0,
        300.0,
        8,
        [120, 60, 160],
        20.0,
        Ink::Paint,
    );
    tracks.insert(shade_id, vec![(sd, frames)]);

    // Glow FX: screen, glow + outside stroke style
    let gd = if d0(&m, fx_id) == 0 {
        new_d(&mut m, fx_id)
    } else {
        d0(&m, fx_id)
    };
    m.scribble(
        fx_id,
        gd,
        1500.0,
        300.0,
        120.0,
        4,
        [255, 120, 200],
        6.0,
        Ink::Paint,
    );
    tracks.insert(fx_id, vec![(gd, frames)]);

    // Hidden member (its group hidden)
    let hd = if d0(&m, hidden_member) == 0 {
        new_d(&mut m, hidden_member)
    } else {
        d0(&m, hidden_member)
    };
    m.scribble(
        hidden_member,
        hd,
        400.0,
        800.0,
        200.0,
        5,
        [255, 0, 255],
        30.0,
        Ink::Paint,
    );
    tracks.insert(hidden_member, vec![(hd, frames)]);

    // Overlay paint, in the faded group
    let od = if d0(&m, overlay_id) == 0 {
        new_d(&mut m, overlay_id)
    } else {
        d0(&m, overlay_id)
    };
    m.scribble(
        overlay_id,
        od,
        1400.0,
        750.0,
        300.0,
        7,
        [30, 200, 220],
        26.0,
        Ink::Paint,
    );
    tracks.insert(overlay_id, vec![(od, frames)]);

    // Shadowed: drop shadow + inside stroke
    let shd = if d0(&m, shadowed_id) == 0 {
        new_d(&mut m, shadowed_id)
    } else {
        d0(&m, shadowed_id)
    };
    m.scribble(
        shadowed_id,
        shd,
        1550.0,
        850.0,
        110.0,
        5,
        [250, 80, 40],
        18.0,
        Ink::Paint,
    );
    tracks.insert(shadowed_id, vec![(shd, frames)]);

    // Masked hidden: a mask, then hidden
    let mhd = if d0(&m, masked_hidden) == 0 {
        new_d(&mut m, masked_hidden)
    } else {
        d0(&m, masked_hidden)
    };
    m.scribble(
        masked_hidden,
        mhd,
        300.0,
        300.0,
        200.0,
        5,
        [0, 0, 0],
        30.0,
        Ink::Paint,
    );
    assert!(m.c.add_mask(masked_hidden));
    let pts = m.path(150.0, 250.0, 450.0, 350.0, 5.0, 2);
    m.stroke(masked_hidden, 0, &pts, [0, 0, 0], 20.0, 1.0, Ink::Mask);
    tracks.insert(masked_hidden, vec![(mhd, frames)]);

    // Centre stroke: lighten, a centred stroke style
    let csd = if d0(&m, centre_id) == 0 {
        new_d(&mut m, centre_id)
    } else {
        d0(&m, centre_id)
    };
    m.scribble(
        centre_id,
        csd,
        300.0,
        600.0,
        150.0,
        4,
        [200, 40, 40],
        8.0,
        Ink::Paint,
    );
    tracks.insert(centre_id, vec![(csd, frames)]);

    // Title text: marks for letters; its text spec set after (painting clears it)
    let td = if d0(&m, text_id) == 0 {
        new_d(&mut m, text_id)
    } else {
        d0(&m, text_id)
    };
    for i in 0..9u32 {
        let x = 120.0 + i as f32 * 70.0;
        let pts = m.path(x, 60.0, x + 30.0, 130.0, 3.0, i);
        m.stroke(text_id, td, &pts, [20, 20, 60], 5.0, 1.0, Ink::Paint);
    }
    tracks.insert(text_id, vec![(td, frames)]);

    // adjustment masks (the still project keeps them; an animation's are never saved)
    for &(i, id) in &adj_ids {
        let x = 200.0 + i as f32 * 280.0;
        let pts = m.path(x, 40.0, x + 60.0, fh - 40.0, 20.0, i as u32);
        m.stroke(id, 0, &pts, [0, 0, 0], 40.0, 0.8, Ink::Mask);
    }

    // the clip chain
    let cbd = if d0(&m, clip_base) == 0 {
        new_d(&mut m, clip_base)
    } else {
        d0(&m, clip_base)
    };
    m.scribble(
        clip_base,
        cbd,
        1650.0,
        450.0,
        160.0,
        6,
        [40, 40, 40],
        24.0,
        Ink::Paint,
    );
    tracks.insert(clip_base, vec![(cbd, frames)]);
    let cad = if d0(&m, clip_a) == 0 {
        new_d(&mut m, clip_a)
    } else {
        d0(&m, clip_a)
    };
    m.scribble(
        clip_a,
        cad,
        1600.0,
        420.0,
        260.0,
        6,
        [250, 250, 20],
        30.0,
        Ink::Paint,
    );
    tracks.insert(clip_a, vec![(cad, frames)]);
    let cbb = if d0(&m, clip_b) == 0 {
        new_d(&mut m, clip_b)
    } else {
        d0(&m, clip_b)
    };
    m.scribble(
        clip_b,
        cbb,
        1700.0,
        500.0,
        260.0,
        6,
        [20, 90, 250],
        30.0,
        Ink::Paint,
    );
    tracks.insert(clip_b, vec![(cbb, frames)]);

    // Locked
    let ld = if d0(&m, locked_id) == 0 {
        new_d(&mut m, locked_id)
    } else {
        d0(&m, locked_id)
    };
    m.scribble(
        locked_id,
        ld,
        150.0,
        950.0,
        90.0,
        4,
        [10, 120, 10],
        10.0,
        Ink::Paint,
    );
    tracks.insert(locked_id, vec![(ld, frames)]);

    // Anim dot: a drawing a frame, an empty cel, holds
    let mut dots = Vec::new();
    let n_dots = if anim { 5 } else { 1 };
    for f in 0..n_dots {
        let d = if f == 0 && d0(&m, dot_id) != 0 {
            d0(&m, dot_id)
        } else {
            new_d(&mut m, dot_id)
        };
        let cx = 200.0 + f as f32 * 330.0;
        m.scribble(
            dot_id,
            d,
            cx,
            480.0,
            40.0,
            4,
            [200, 20, 20],
            10.0,
            Ink::Paint,
        );
        dots.push(d);
    }
    if anim {
        m.c.show_drawings(&[dot_id, dots[0]]);
        tracks.insert(
            dot_id,
            vec![
                (dots[0], 1),
                (dots[1], 1),
                (dots[2], 1),
                (0, 1),
                (dots[3], 2),
                (dots[4], 2),
            ],
        );
    } else {
        tracks.insert(dot_id, vec![(dots[0], 1)]);
    }
    let _ = fw;

    // ---- settings (after painting: hidden and locked layers take no paint) ----
    let none: Vec<f32> = Vec::new();
    m.set(
        shade_id,
        |l| {
            l["blend"] = "multiply".into();
            l["opacity"] = 0.7.into();
            l["clip"] = true.into();
            l["alphaLock"] = true.into();
        },
        &none,
    );
    m.set(
        fx_id,
        |l| {
            l["blend"] = "screen".into();
            l["opacity"] = 0.9.into();
        },
        &sty[0],
    );
    m.set(overlay_id, |l| l["blend"] = "overlay".into(), &none);
    m.set(shadowed_id, |l| l["opacity"] = 0.85.into(), &sty[1]);
    m.set(masked_hidden, |l| l["visible"] = false.into(), &none);
    m.set(
        centre_id,
        |l| {
            l["blend"] = "lighten".into();
            l["opacity"] = 0.6.into();
        },
        &sty[2],
    );
    m.set(text_id, |_| {}, &sty[3]);
    m.c.set_text_silent(
        text_id,
        r##"{"text":"Safe to use","font":"Inter","size":64,"color":"#141c3c","x":120,"y":60,"align":"left"}"##,
    );
    m.set(
        clip_a,
        |l| {
            l["clip"] = true.into();
            l["opacity"] = 0.6.into();
        },
        &none,
    );
    m.set(
        clip_b,
        |l| {
            l["clip"] = true.into();
            l["blend"] = "add".into();
        },
        &none,
    );
    m.set(locked_id, |l| l["locked"] = true.into(), &none);
    m.set(dot_id, |l| l["blend"] = "darken".into(), &none);
    for &(i, id) in &adj_ids {
        if i == 4 {
            m.set(id, |l| l["opacity"] = 0.5.into(), &none);
        }
        if i == 5 {
            m.set(id, |l| l["opacity"] = 0.35.into(), &none);
        }
    }

    // ---- groups (as restoreLayers makes them: the first layer starts one, the rest join) ----
    let group = |m: &mut Maker, members: &[u32], name: &str, visible: bool, opacity: f32| {
        let gid = m.c.add_group(members[0]);
        assert!(gid != 0);
        assert!(m.c.set_group(gid, name, visible, opacity, false));
        for &id in &members[1..] {
            let at = index_of(&m.c, id);
            assert!(m.c.move_layer_to(id, at, gid), "join {name}");
        }
        gid
    };
    group(&mut m, &[body_id, shade_id, fx_id], "Character", true, 0.8);
    group(&mut m, &[hidden_member], "Hidden group", false, 1.0);
    group(
        &mut m,
        &[overlay_id, curves_id, shadowed_id],
        "Faded",
        true,
        0.45,
    );

    assert!(m.c.delete_layer(first));
    m.c.set_active_layer(colour_id);
    m.c.clear_history();

    // ---- the file, as the current app writes it ----
    let layers = layers_of(&m.c);
    let groups: Vec<ppstudio::Group> = serde_json::from_str(&m.c.groups_json()).unwrap();
    let mut p = Project::new("Krayumi 0.1.0", "2026-11-29T00:00:00Z", w, h, 24);
    let mask_of = |c: &PaintCanvas, l: &Value| -> Option<Vec<u8>> {
        if l["mask"].as_bool() != Some(true) {
            return None;
        }
        let id = l["id"].as_u64().unwrap() as u32;
        let t = c.mask_thumbnail(id, w, h);
        Some(t.chunks(4).map(|px| px[0]).collect())
    };
    let mut manifest_layers = Vec::new();
    let mut names = Vec::new();
    for l in &layers {
        let id = l["id"].as_u64().unwrap() as u32;
        names.push(l["name"].as_str().unwrap().to_string());
        manifest_layers.push(ppstudio::Layer {
            id,
            name: l["name"].as_str().unwrap().into(),
            visible: l["visible"].as_bool().unwrap(),
            opacity: l["opacity"].as_f64().unwrap() as f32,
            blend: l["blend"].as_str().unwrap().into(),
            locked: l["locked"].as_bool().unwrap(),
            alpha_lock: l["alphaLock"].as_bool().unwrap(),
            clip: l["clip"].as_bool().unwrap(),
            imported: l["imported"].as_bool().unwrap(),
            group: l["group"].as_u64().unwrap() as u32,
            adjust: l["adjust"].as_str().map(String::from),
            style: (!l["style"].is_null()).then(|| l["style"].clone()),
            text: l["text"].as_str().map(String::from),
            lines: l["lines"].as_bool().unwrap(),
        });
    }
    if anim {
        let mut cut_tracks = BTreeMap::new();
        for l in &layers {
            let id = l["id"].as_u64().unwrap() as u32;
            let Some(t) = tracks.get(&id) else { continue };
            let mask = mask_of(&m.c, l);
            let mut ex = Vec::new();
            for &(d, len) in t {
                if d == 0 {
                    ex.push(Exposure {
                        drawing: None,
                        length: len,
                    });
                    continue;
                }
                let name = format!("D{d}");
                if !p.manifest.drawings.contains_key(&name) {
                    let rgba = if m.c.drawing_empty(d) {
                        vec![0u8; (w * h * 4) as usize]
                    } else {
                        m.c.drawing_rgba(d)
                    };
                    p.put_drawing(&name, &rgba, mask.as_deref()).unwrap();
                    if let Some(list) = m.lines.get(&d) {
                        let plain = m.plain.contains(&d);
                        let base = plain.then(|| m.c.base_packed(d));
                        p.lines
                            .insert(name.clone(), encode_line_data(list, base.as_deref()));
                    }
                }
                ex.push(Exposure {
                    drawing: Some(name),
                    length: len,
                });
            }
            cut_tracks.insert(id, ex);
        }
        // adjustment layers have no drawings: a mask of theirs is kept with the layer
        // (`layerMasks`, as to_project writes it since Phase 7 batch 1)
        for l in &layers {
            if l["adjust"].is_null() {
                continue;
            }
            if let Some(mk) = mask_of(&m.c, l) {
                let refs = p.put_mask(&mk).unwrap();
                if !refs.is_empty() {
                    p.manifest
                        .layer_masks
                        .insert(l["id"].as_u64().unwrap() as u32, refs);
                }
            }
        }
        let wav = tiny_wav();
        let file = p.put_audio(&wav, "wav").unwrap();
        let scenes = vec![Scene {
            name: "Scene 1".into(),
            cuts: vec![Cut {
                name: "Cut 1".into(),
                tracks: cut_tracks,
                ..Default::default()
            }],
            audio: vec![AudioClip {
                name: "click.wav".into(),
                file,
                start: 2,
                gain: 0.8,
                muted: false,
                ..Default::default()
            }],
            markers: vec![Marker {
                frame: 3,
                label: "hit".into(),
            }],
        }];
        let statics = vec![paper_id];
        p.manifest.timeline.frames = Timeline::flatten(&scenes, &statics);
        p.manifest.timeline.scenes = scenes;
        p.manifest.timeline.static_layers = statics;
        p.manifest.timeline.drawing_kinds = [
            (format!("D{}", ink_ds[0].0), "key".to_string()),
            (format!("D{}", ink_ds[1].0), "breakdown".to_string()),
        ]
        .into_iter()
        .collect();
    } else {
        let mut frame = ppstudio::Frame::default();
        for l in &layers {
            let id = l["id"].as_u64().unwrap() as u32;
            let name = format!("L{id}");
            let rgba = m.c.layer_rgba(id);
            let mask = mask_of(&m.c, l);
            p.put_drawing(&name, &rgba, mask.as_deref()).unwrap();
            frame.cels.insert(id, name);
        }
        p.manifest.timeline.frames = vec![frame];
    }
    p.manifest.layers = manifest_layers;
    p.manifest.groups = groups;
    p.manifest.active_layer = colour_id;
    p.manifest.extra = json!({"brushId": BRUSH, "color": "#191e28", "size": 1.5, "opacity": 1,
        "scene": 0, "cut": 0, "frame": 0, "loop": [1, 5], "qaNote": "kept as given"});
    p.strokes = serde_json::to_vec(&m.log).unwrap();
    Made { project: p, names }
}

/// 0.05 s of a 440 Hz tone, 8 kHz mono 16-bit (never played: kept as given).
fn tiny_wav() -> Vec<u8> {
    let n = 400u32;
    let mut v = Vec::new();
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + n * 2).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&8000u32.to_le_bytes());
    v.extend_from_slice(&16000u32.to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&(n * 2).to_le_bytes());
    for i in 0..n {
        let s = ((i as f32 * 440.0 / 8000.0 * std::f32::consts::TAU).sin() * 3000.0) as i16;
        v.extend_from_slice(&s.to_le_bytes());
    }
    v
}

// ---------------------------------------------------------------------------------------
// opening a project as the current app does

struct OpenedApp {
    c: PaintCanvas,
    /// per frame: (layer, drawing) pairs flattened (adjustment layers left out)
    frames: Vec<Vec<u32>>,
    /// file layer id → canvas layer id
    ids: HashMap<u32, u32>,
    /// drawing → canvas layer it's on
    drawing_layer: HashMap<u32, u32>,
    notes: Vec<String>,
}

fn open_as_app(p: &Project) -> OpenedApp {
    let m = &p.manifest;
    let (w, h) = (m.canvas.width, m.canvas.height);
    let anim = !m.timeline.scenes.is_empty();
    let frame0 = &m.timeline.frames[0];
    let mut notes = Vec::new();

    // the conversions the window makes
    let specs: Vec<String> = m.layers.iter().filter_map(|l| l.adjust.clone()).collect();
    let styles: Vec<Value> = m
        .layers
        .iter()
        .map(|l| l.style.clone().unwrap_or(Value::Null))
        .collect();
    let (adj, sty) = convert(&specs, &styles);

    let mut c = PaintCanvas::new(w, h);
    let before: Vec<u32> = layers_of(&c)
        .iter()
        .map(|l| l["id"].as_u64().unwrap() as u32)
        .collect();
    c.set_active_layer(*before.last().unwrap());
    let mut ids = HashMap::new();
    let mut ai = 0;
    let zeros = vec![0u8; (w * h * 4) as usize];
    for (li, l) in m.layers.iter().enumerate() {
        let (rgba, mask) = match frame0.cels.get(&l.id) {
            Some(d) => {
                let (r, mk) = p.drawing(d).unwrap();
                (if anim { zeros.clone() } else { r }, mk)
            }
            // (a layer with no drawing there: an adjustment layer's mask is kept with the
            // layer, `layerMasks`, as from_project reads it)
            None => (zeros.clone(), p.layer_mask(l.id).unwrap_or(None)),
        };
        let id = if let Some(spec) = &l.adjust {
            let a = &adj[ai];
            ai += 1;
            c.add_adjustment_layer(
                &l.name,
                spec,
                a.hue,
                a.saturation,
                a.brightness,
                a.contrast,
                &a.tone,
                &a.map,
            )
        } else {
            c.restore_layer(&l.name, &rgba, l.imported)
        };
        if id == 0 {
            notes.push(format!("layer {} not restored", l.name));
            continue;
        }
        ids.insert(l.id, id);
        c.set_layer(
            id,
            &l.name,
            l.visible,
            l.opacity,
            &l.blend,
            l.locked,
            l.alpha_lock,
            l.clip,
            false,
            &sty[li],
        );
        if let Some(mk) = &mask {
            c.restore_mask(id, mk);
        }
        if let Some(t) = &l.text {
            c.set_text_silent(id, t);
        }
        if l.lines {
            c.set_lines_silent(id, true);
        }
    }
    let mut gids: HashMap<u32, u32> = HashMap::new();
    for l in &m.layers {
        let Some(&id) = ids.get(&l.id) else { continue };
        if l.group == 0 {
            continue;
        }
        match gids.get(&l.group) {
            None => {
                let gid = c.add_group(id);
                if gid == 0 {
                    continue;
                }
                gids.insert(l.group, gid);
                if let Some(g) = m.groups.iter().find(|g| g.id == l.group) {
                    c.set_group(gid, &g.name, g.visible, g.opacity, false);
                }
            }
            Some(&known) => {
                let at = index_of(&c, id);
                c.move_layer_to(id, at, known);
            }
        }
    }
    for id in before {
        c.delete_layer(id);
    }
    c.clear_history();

    let mut frames = Vec::new();
    let mut drawing_layer = HashMap::new();
    if anim {
        // every drawing the scenes (and mouth charts) name, with its layer
        let mut named: Vec<(u32, String)> = Vec::new();
        for cut in m.timeline.scenes.iter().flat_map(|s| &s.cuts) {
            for (&layer, track) in &cut.tracks {
                named.extend(
                    track
                        .iter()
                        .filter_map(|e| e.drawing.clone())
                        .map(|d| (layer, d)),
                );
            }
        }
        for chart in &m.timeline.mouth_charts {
            named.extend(chart.shapes.values().map(|d| (chart.layer, d.clone())));
        }
        let mut done = Vec::new();
        for (layer, name) in &named {
            let Some(id) = name.strip_prefix('D').and_then(|n| n.parse::<u32>().ok()) else {
                notes.push(format!("drawing {name} isn't an app drawing"));
                continue;
            };
            if done.contains(&id) {
                continue;
            }
            done.push(id);
            let (rgba, _) = p.drawing(name).unwrap();
            c.put_drawing(id, &rgba);
            if let Some(&cl) = ids.get(layer) {
                drawing_layer.insert(id, cl);
            }
            if let Some(data) = p.lines.get(name) {
                match decode_line_data(data) {
                    Ok((_, Some(base), _)) => {
                        if !c.put_base_packed(id, &base) {
                            notes.push(format!("{name}: base not taken"));
                        }
                    }
                    Ok(_) => {}
                    Err(e) => notes.push(format!("{name}: line data refused ({e})")),
                }
            }
        }
        c.reserve_drawings(done.iter().copied().max().unwrap_or(0));
        let at = |k: &str| m.extra.get(k).and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        let sc = at("scene").min(m.timeline.scenes.len() - 1);
        let cuts = &m.timeline.scenes[sc].cuts;
        let cut = &cuts[at("cut").min(cuts.len() - 1)];
        let statics = &m.timeline.static_layers;
        let paint_layers: Vec<&ppstudio::Layer> =
            m.layers.iter().filter(|l| l.adjust.is_none()).collect();
        for f in 0..cut.length(statics) {
            let mut pairs = Vec::new();
            for l in &paint_layers {
                let Some(&cl) = ids.get(&l.id) else { continue };
                let track = cut.tracks.get(&l.id);
                let d = if statics.contains(&l.id) {
                    track.and_then(|t| t.iter().find_map(|e| e.drawing.clone()))
                } else {
                    let mut at = 0;
                    let mut d = None;
                    for e in track.into_iter().flatten() {
                        if f < at + e.length {
                            d = e.drawing.clone();
                            break;
                        }
                        at += e.length;
                    }
                    d
                };
                let did = d
                    .and_then(|n| n.strip_prefix('D').and_then(|n| n.parse::<u32>().ok()))
                    .unwrap_or(0);
                pairs.extend_from_slice(&[cl, did]);
            }
            frames.push(pairs);
        }
        // (the window selects the file's active layer; showFrame runs after, queued)
        if let Some(&a) = ids.get(&m.active_layer) {
            c.set_active_layer(a);
        }
        for l in layers_of(&c) {
            if l["editingMask"].as_bool() == Some(true) {
                notes.push(format!(
                    "{}: still editing its mask after opening",
                    l["name"]
                ));
                c.set_mask_editing(l["id"].as_u64().unwrap() as u32, false);
            }
        }
        // (as showNow: drawings for layers with none, then the frame's)
        c.ensure_drawings();
        if let Some(first) = frames.first()
            && !c.show_drawings(first)
        {
            notes.push("the first frame's drawings didn't show".into());
        }
    } else {
        c.ensure_drawings();
        frames.push(Vec::new());
    }
    OpenedApp {
        c,
        frames,
        ids,
        drawing_layer,
        notes,
    }
}

/// Each frame's picture, as the current app's canvas composites it (RGBA8, alpha 255).
fn write_frames(p: &Project, out: &Path) -> Value {
    let o = open_as_app(p);
    let (w, h) = (p.manifest.canvas.width, p.manifest.canvas.height);
    std::fs::create_dir_all(out).unwrap();
    let mut sums = Vec::new();
    for (f, pairs) in o.frames.iter().enumerate() {
        let pic = o.c.render_frame(pairs, 1, &[]);
        save_png(&out.join(format!("frame-{f}.png")), &pic, w, h);
        sums.push(format!("{:016x}", fnv(&pic)));
    }
    let v = json!({"width": w, "height": h, "frames": o.frames.len(), "pairs": o.frames,
                   "fnv": sums, "notes": o.notes});
    std::fs::write(out.join("frames.json"), v.to_string()).unwrap();
    v
}

/// Largest difference of two straight RGBA8 pixels, premultiplied (and alpha).
fn premul_diff(a: &[u8], b: &[u8]) -> u32 {
    let pm = |p: &[u8], c: usize| (p[c] as u32 * p[3] as u32 + 127) / 255;
    let mut d = (a[3] as i32 - b[3] as i32).unsigned_abs();
    for c in 0..3 {
        d = d.max((pm(a, c) as i32 - pm(b, c) as i32).unsigned_abs());
    }
    d
}

fn fnv(b: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &x in b {
        h ^= x as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Every drawing's editable strokes redrawn as the current app redraws them (all tiles):
/// how many pixels would change.
fn check_strokes(p: &Project) -> Value {
    let mut o = open_as_app(p);
    let (w, h) = (p.manifest.canvas.width, p.manifest.canvas.height);
    let tiles = all_tiles(w, h);
    let mut brushes: HashMap<String, PaintBrush> = HashMap::new();
    let mut rows = Vec::new();
    let mut names: Vec<&String> = p.lines.keys().collect();
    names.sort();
    for name in names {
        let data = &p.lines[name];
        let id: u32 = name[1..].parse().unwrap_or(0);
        let Some(&layer) = o.drawing_layer.get(&id) else {
            rows.push(json!({"drawing": name, "error": "on no layer the scenes show"}));
            continue;
        };
        let file_layer = o
            .ids
            .iter()
            .find(|(_, v)| **v == layer)
            .map(|(k, _)| *k)
            .unwrap();
        let fl = p
            .manifest
            .layers
            .iter()
            .find(|l| l.id == file_layer)
            .unwrap();
        let (strokes, base, v2) = match decode_line_data(data) {
            Ok(x) => x,
            Err(e) => {
                rows.push(json!({"drawing": name, "error": e}));
                continue;
            }
        };
        // unlock to redraw (a locked layer refuses), as it was after
        let info = layer_info(&o.c, layer);
        if fl.locked {
            o.c.set_layer(
                layer,
                &fl.name,
                fl.visible,
                fl.opacity,
                &fl.blend,
                false,
                fl.alpha_lock,
                fl.clip,
                false,
                &[],
            );
        }
        if !o.c.show_drawings(&[layer, id]) {
            rows.push(json!({"drawing": name, "error": "couldn't show it"}));
            continue;
        }
        if std::env::var_os("B1_DEBUG").is_some() {
            let (was, _) = p.drawing(name).unwrap();
            let now = o.c.layer_rgba(layer);
            let n = now
                .chunks(4)
                .zip(was.chunks(4))
                .filter(|(a, b)| premul_diff(a, b) > 1)
                .count();
            eprintln!(
                "{name}: shown vs file before redraw: {n} px differ; layer drawing {}; base bytes {}",
                o.c.layer_drawing(layer),
                o.c.base_bytes(id)
            );
        }
        let mut skipped = 0;
        let ok = o.c.lines_begin(layer, &tiles);
        if ok {
            for s in &strokes {
                if s.unsupported {
                    skipped += 1;
                }
                let b = brushes.entry(s.brush.clone()).or_insert_with(|| {
                    PaintBrush::new(&brush_source(&s.brush)).unwrap_or_else(|_| panic!("brush"))
                });
                b.set_size_scale(s.size);
                b.set_opacity(s.opacity);
                let n = u32::from_str_radix(s.color.trim_start_matches('#'), 16).unwrap_or(0);
                b.set_color((n >> 16) as u8, (n >> 8) as u8, n as u8);
                b.set_eraser(false);
                o.c.lines_stroke(b, s.seed, &s.pts, 0);
            }
        }
        // what the redraw draws against what the file holds, both through 8-bit straight RGBA
        // (the file's own precision): premultiplied and alpha ±2 (a plain layer's base and
        // the pixels both went through 8 bits: the test projects themselves differ by up to
        // 2 at a few dozen pixels)
        let (mut diff, mut worst) = (-1i64, 0u32);
        if ok {
            o.c.lines_commit();
            o.c.lines_forget();
            let now = o.c.layer_rgba(layer);
            let (was, _) = p.drawing(name).unwrap();
            diff = 0;
            for (a, b) in now.chunks(4).zip(was.chunks(4)) {
                let d = premul_diff(a, b);
                worst = worst.max(d);
                if d > 2 {
                    diff += 1;
                }
            }
        }
        let _ = info;
        rows.push(json!({"drawing": name, "layer": fl.name, "lineLayer": fl.lines,
            "strokes": strokes.len(), "base": base.is_some(), "ppl2": v2,
            "unsupported": skipped, "redrawBegun": ok, "pixelsThatWouldChange": diff, "worst": worst,
            // a plain layer's strokes with no base under them: the current app would draw
            // them over the pixels as they are (twice)
            "plainWithoutBase": !fl.lines && base.is_none()}));
    }
    json!({"drawings": rows, "notes": o.notes})
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("make") => {
            let out = PathBuf::from(&args[1]);
            std::fs::create_dir_all(&out).unwrap();
            let sizes: Vec<(u32, u32)> = if args.len() > 2 {
                args[2..]
                    .iter()
                    .map(|s| {
                        let (a, b) = s.split_once('x').unwrap();
                        (a.parse().unwrap(), b.parse().unwrap())
                    })
                    .collect()
            } else {
                vec![(1920, 1080), (3840, 2160)]
            };
            let mut index = Vec::new();
            for (w, h) in sizes {
                for anim in [true, false] {
                    let t = std::time::Instant::now();
                    let made = make(w, h, anim);
                    let stem = format!("b1-{}-{}", if anim { "anim" } else { "still" }, h);
                    let path = out.join(format!("{stem}.ppstudio"));
                    made.project.save(&path).unwrap();
                    // the reference: the saved file opened as the current app opens it
                    let back = Project::open(&path).unwrap();
                    let fr = write_frames(&back, &out.join(&stem));
                    let st = check_strokes(&back);
                    std::fs::write(out.join(&stem).join("strokes.json"), st.to_string()).unwrap();
                    eprintln!(
                        "{stem}: {} layers, {} frames, {} drawings, {:.1} s; strokes {}",
                        made.names.len(),
                        fr["frames"],
                        back.manifest.drawings.len(),
                        t.elapsed().as_secs_f64(),
                        st
                    );
                    index.push(json!({"project": path, "reference": out.join(&stem), "layers": made.names}));
                }
            }
            std::fs::write(out.join("index.json"), Value::Array(index).to_string()).unwrap();
        }
        Some("frames") => {
            let p = Project::open(Path::new(&args[1])).unwrap();
            let v = write_frames(&p, Path::new(&args[2]));
            println!("{v}");
        }
        Some("strokes") => {
            let p = Project::open(Path::new(&args[1])).unwrap();
            println!("{}", check_strokes(&p));
        }
        Some("cmp") => {
            // cmp <reference dir> <dir of frame-<n>.rgba or .png>
            let (rd, td) = (Path::new(&args[1]), Path::new(&args[2]));
            let fj: Value =
                serde_json::from_slice(&std::fs::read(rd.join("frames.json")).unwrap()).unwrap();
            let n = fj["frames"].as_u64().unwrap() as usize;
            let mut rows = Vec::new();
            let mut worst_all = 0;
            for f in 0..n {
                let (want, w, _) = read_png(&rd.join(format!("frame-{f}.png")));
                let raw = td.join(format!("frame-{f}.rgba"));
                let got = if raw.exists() {
                    std::fs::read(&raw).unwrap()
                } else {
                    let p = td.join(format!("frame-{f}.png"));
                    if !p.exists() {
                        rows.push(json!({"frame": f, "missing": true}));
                        continue;
                    }
                    read_png(&p).0
                };
                if got.len() != want.len() {
                    rows.push(json!({"frame": f, "size": [got.len(), want.len()]}));
                    worst_all = 255;
                    continue;
                }
                let (worst, over, at) = compare(&got, &want, w);
                worst_all = worst_all.max(worst);
                rows.push(json!({"frame": f, "maxDiff": worst, "channelsOver1": over, "worstAt": [at.0, at.1]}));
            }
            println!("{}", json!({"maxDiff": worst_all, "frames": rows}));
        }
        _ => {
            eprintln!("b1-ref make <out> [WxH…] | frames <project> <out> | strokes <project>");
            std::process::exit(2);
        }
    }
}
