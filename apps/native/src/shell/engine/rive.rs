//! Rive export (S15-T10b): the open cut as a `.riv` file for the Rive runtimes (web, iOS,
//! Android, games).
//!
//! The format is Rive's binary runtime file (major version 7): the "RIVE" mark, the
//! version, a file id, an empty table of contents (every property written here is one the
//! runtimes know), then objects, each its type key, its properties (key and value) and a
//! 0. The type and property keys are Rive's own (`rive-runtime`'s generated headers).
//!
//! - a **Backboard**, one **Artboard** the canvas's size;
//! - each visible **vector layer** a **Node** at the canvas's middle (motion keys turn and
//!   size it about there, as Krayumi's motion does), its drawings **Shapes** under it, each
//!   stroke a **PointsPath** of **StraightVertex** points with a **Stroke** (its width,
//!   round caps and joins) and a **SolidColor**;
//! - one **LinearAnimation** at the cut's rate: each drawing's opacity held at 1 on its
//!   frames and 0 off them, and each layer's motion keys as its node's x, y, rotation,
//!   scale and opacity keys (eased linearly, or held).
//!
//! What can't be a vector (plain paint, fills, pictures, erased marks) is left out, and
//! the export says which layers those were.

use krayumi_together::lines::STRIDE;

use super::Engine;
use super::frames;
use super::tools::lines_tool;
use crate::state::State;

// type keys
const BACKBOARD: u64 = 23;
const ARTBOARD: u64 = 1;
const NODE: u64 = 2;
const SHAPE: u64 = 3;
const POINTS_PATH: u64 = 16;
const STRAIGHT_VERTEX: u64 = 5;
const STROKE: u64 = 24;
const SOLID_COLOR: u64 = 18;
const LINEAR_ANIMATION: u64 = 31;
const KEYED_OBJECT: u64 = 25;
const KEYED_PROPERTY: u64 = 26;
const KEYFRAME_DOUBLE: u64 = 30;

// property keys
const NAME: u64 = 4;
const PARENT_ID: u64 = 5;
const WIDTH: u64 = 7;
const HEIGHT: u64 = 8;
const NODE_X: u64 = 13;
const NODE_Y: u64 = 14;
const ROTATION: u64 = 15;
const SCALE_X: u64 = 16;
const SCALE_Y: u64 = 17;
const OPACITY: u64 = 18;
const VERTEX_X: u64 = 24;
const VERTEX_Y: u64 = 25;
const IS_CLOSED: u64 = 32;
const COLOR_VALUE: u64 = 37;
const THICKNESS: u64 = 47;
const CAP: u64 = 48;
const JOIN: u64 = 49;
const OBJECT_ID: u64 = 51;
const PROPERTY_KEY: u64 = 53;
const ANIMATION_NAME: u64 = 55;
const FPS: u64 = 56;
const DURATION: u64 = 57;
const LOOP_VALUE: u64 = 59;
const FRAME: u64 = 67;
const INTERPOLATION: u64 = 68;
const VALUE: u64 = 70;

/// Rive's runtime format, major and minor.
const MAJOR: u64 = 7;
const MINOR: u64 = 0;

/// A `.riv` being written.
#[derive(Default)]
pub struct Riv {
    pub bytes: Vec<u8>,
}

impl Riv {
    fn uint(&mut self, mut v: u64) {
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                self.bytes.push(b);
                break;
            }
            self.bytes.push(b | 0x80);
        }
    }

    fn header(&mut self) {
        self.bytes.extend_from_slice(b"RIVE");
        self.uint(MAJOR);
        self.uint(MINOR);
        // (a file id)
        self.uint(0);
        // the table of contents: none needed (every property here is a known one)
        self.uint(0);
    }

    fn begin(&mut self, type_key: u64) {
        self.uint(type_key);
    }

    fn end(&mut self) {
        self.uint(0);
    }

    fn u(&mut self, key: u64, v: u64) {
        self.uint(key);
        self.uint(v);
    }

    fn f(&mut self, key: u64, v: f32) {
        self.uint(key);
        self.bytes.extend_from_slice(&v.to_le_bytes());
    }

    fn b(&mut self, key: u64, v: bool) {
        self.uint(key);
        self.bytes.push(v as u8);
    }

    fn s(&mut self, key: u64, v: &str) {
        self.uint(key);
        self.uint(v.len() as u64);
        self.bytes.extend_from_slice(v.as_bytes());
    }

    fn color(&mut self, key: u64, argb: u32) {
        self.uint(key);
        self.bytes.extend_from_slice(&argb.to_le_bytes());
    }
}

/// A vector stroke: its points, colour (ARGB), width.
pub struct VStroke {
    pub pts: Vec<(f32, f32)>,
    pub argb: u32,
    pub width: f32,
}

/// A layer: its name, its drawings on their frames (from, to, strokes), its motion keys.
pub struct VLayer {
    pub name: String,
    pub drawings: Vec<(u32, u32, Vec<VStroke>)>,
    pub motion: Vec<ppstudio::MotionKey>,
}

/// The `.riv` bytes for `layers` on a `w` × `h` artboard, `frames` long at `fps`.
pub fn encode(name: &str, (w, h): (u32, u32), fps: u32, frames: u32, layers: &[VLayer]) -> Vec<u8> {
    let mut r = Riv::default();
    r.header();
    r.begin(BACKBOARD);
    r.end();
    r.begin(ARTBOARD);
    r.s(NAME, name);
    r.f(WIDTH, w as f32);
    r.f(HEIGHT, h as f32);
    r.end();
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    // the artboard is object 0; each object after it the next number
    let mut next = 1u64;
    let mut nodes: Vec<u64> = Vec::new();
    let mut shapes: Vec<(u64, u32, u32)> = Vec::new();
    for l in layers {
        let node = next;
        next += 1;
        r.begin(NODE);
        r.s(NAME, &l.name);
        r.u(PARENT_ID, 0);
        r.f(NODE_X, cx);
        r.f(NODE_Y, cy);
        r.end();
        nodes.push(node);
        for (di, (from, to, strokes)) in l.drawings.iter().enumerate() {
            let shape = next;
            next += 1;
            r.begin(SHAPE);
            r.s(NAME, &format!("{} {}", l.name, di + 1));
            r.u(PARENT_ID, node);
            // (the drawing's points are canvas pixels: back by the node's place)
            r.f(NODE_X, -cx);
            r.f(NODE_Y, -cy);
            r.f(OPACITY, if *from == 0 { 1.0 } else { 0.0 });
            r.end();
            shapes.push((shape, *from, *to));
            for st in strokes.iter().filter(|st| st.pts.len() >= 2) {
                let stroke = next;
                next += 1;
                r.begin(STROKE);
                r.u(PARENT_ID, shape);
                r.f(THICKNESS, st.width.max(0.1));
                // round caps and joins
                r.u(CAP, 1);
                r.u(JOIN, 1);
                r.end();
                next += 1;
                r.begin(SOLID_COLOR);
                r.u(PARENT_ID, stroke);
                r.color(COLOR_VALUE, st.argb);
                r.end();
                let path = next;
                next += 1;
                r.begin(POINTS_PATH);
                r.u(PARENT_ID, shape);
                r.b(IS_CLOSED, false);
                r.end();
                for &(x, y) in &st.pts {
                    next += 1;
                    r.begin(STRAIGHT_VERTEX);
                    r.u(PARENT_ID, path);
                    r.f(VERTEX_X, x);
                    r.f(VERTEX_Y, y);
                    r.end();
                }
            }
        }
    }
    // the animation: drawings on their frames, layers moved as their keys say
    r.begin(LINEAR_ANIMATION);
    r.s(ANIMATION_NAME, name);
    r.u(FPS, fps.max(1) as u64);
    r.u(DURATION, frames.max(1) as u64);
    // (1: loop)
    r.u(LOOP_VALUE, 1);
    r.end();
    let key = |r: &mut Riv, frame: u32, value: f32, hold: bool| {
        r.begin(KEYFRAME_DOUBLE);
        r.u(FRAME, frame as u64);
        // (0: hold, 1: linear)
        r.u(INTERPOLATION, if hold { 0 } else { 1 });
        r.f(VALUE, value);
        r.end();
    };
    for &(shape, from, to) in &shapes {
        r.begin(KEYED_OBJECT);
        r.u(OBJECT_ID, shape);
        r.end();
        r.begin(KEYED_PROPERTY);
        r.u(PROPERTY_KEY, OPACITY);
        r.end();
        if from > 0 {
            key(&mut r, 0, 0.0, true);
        }
        key(&mut r, from, 1.0, true);
        if to < frames {
            key(&mut r, to, 0.0, true);
        }
    }
    for (l, &node) in layers.iter().zip(&nodes) {
        if l.motion.is_empty() {
            continue;
        }
        r.begin(KEYED_OBJECT);
        r.u(OBJECT_ID, node);
        r.end();
        // (Rive keys its values one by one, evenly or held: a stretch eased or bent goes
        // in as a key on each frame, so it plays as Krayumi plays it)
        let mut steps: Vec<(u32, brush::style::Motion, bool)> = Vec::new();
        for (i, k) in l.motion.iter().enumerate() {
            let hold = k.ease == "hold";
            steps.push((k.frame, super::motion::motion_at(&l.motion, k.frame), hold));
            if let Some(b) = l.motion.get(i + 1)
                && !hold
                && (k.ease != "linear" || super::motion::bend(k, b).is_some())
            {
                for f in k.frame + 1..b.frame {
                    steps.push((f, super::motion::motion_at(&l.motion, f), false));
                }
            }
        }
        type Get = fn(&brush::style::Motion, f32, f32) -> f32;
        let props: [(u64, Get); 6] = [
            (NODE_X, |m, cx, _| cx + m.dx),
            (NODE_Y, |m, _, cy| cy + m.dy),
            // (a motion turns anticlockwise in degrees; Rive turns clockwise in radians)
            (ROTATION, |m, _, _| -m.angle.to_radians()),
            (SCALE_X, |m, _, _| m.scale),
            (OPACITY, |m, _, _| m.opacity),
            (SCALE_Y, |m, _, _| m.scale),
        ];
        for (pk, get) in props {
            r.begin(KEYED_PROPERTY);
            r.u(PROPERTY_KEY, pk);
            r.end();
            for (f, m, hold) in &steps {
                key(&mut r, *f, get(m, cx, cy), *hold);
            }
        }
    }
    r.bytes
}

/// The open cut's vector layers as vectors (and the other visible layers' names: left out).
pub fn layers(e: &mut Engine, s: &State) -> (Vec<VLayer>, Vec<String>) {
    frames::catch_up(e, s);
    let len = s.frames.max(1);
    let mut out = Vec::new();
    let mut left = Vec::new();
    // bottom first: Rive draws later objects on top
    for (i, t) in s.sheet.tracks.iter().enumerate().rev() {
        let Some(l) = s.layers.get(i) else { continue };
        if !l.visible || l.adjust {
            continue;
        }
        let vector = e
            .painter
            .layers()
            .iter()
            .any(|p| p.id == t.layer && p.props.lines);
        if !vector {
            left.push(l.name.clone());
            continue;
        }
        let spans: Vec<(u32, u32, u32)> = if t.kind == 'S' {
            vec![(0, len, t.drawing_at(0))]
        } else {
            t.spans()
                .into_iter()
                .filter(|(at, c)| c.drawing != 0 && *at < len)
                .map(|(at, c)| (at, (at + c.hold).min(len), c.drawing))
                .collect()
        };
        let mut drawings = Vec::new();
        let mut erased = false;
        for (from, to, d) in spans {
            frames::load_drawings(e, &[d]);
            let strokes = lines_tool::strokes_of_drawing(e, d);
            erased |= strokes.iter().any(|st| st.erase || !st.clip.is_empty());
            let vs: Vec<VStroke> = strokes
                .iter()
                .filter(|st| !st.erase)
                .map(|st| {
                    let n = u32::from_str_radix(st.color.trim_start_matches('#'), 16).unwrap_or(0);
                    let a = (st.opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
                    VStroke {
                        pts: st.pts.chunks(STRIDE).map(|p| (p[0], p[1])).collect(),
                        argb: (a << 24) | (n & 0xff_ffff),
                        width: (st.radius * 2.0) as f32,
                    }
                })
                .collect();
            drawings.push((from, to, vs));
        }
        if erased {
            left.push(format!("{} (its erased marks)", l.name));
        }
        out.push(VLayer {
            name: l.name.clone(),
            drawings,
            // (parents and pivots baked into its own keys: S23-T08)
            motion: super::motion::effective_keys(s, t.layer),
        });
    }
    (out, left)
}

/// Writes `<stem>.riv` into `dir`.
pub fn write(
    e: &mut Engine,
    s: &mut State,
    dir: &std::path::Path,
    stem: &str,
) -> Result<Vec<std::path::PathBuf>, String> {
    let (layers, left) = layers(e, s);
    if layers.is_empty() {
        return Err("Rive takes vector layers: this cut has none showing".into());
    }
    let bytes = encode(
        &s.project.name,
        (e.painter.width(), e.painter.height()),
        s.fps,
        s.frames,
        &layers,
    );
    let p = dir.join(format!("{stem}.riv"));
    std::fs::write(&p, bytes).map_err(|x| x.to_string())?;
    s.game_export.note = if left.is_empty() {
        "Everything went in as vectors.".into()
    } else {
        format!("Left out (not vector layers): {}.", left.join(", "))
    };
    Ok(vec![p])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<VLayer> {
        vec![VLayer {
            name: "Ink".into(),
            drawings: vec![
                (
                    0,
                    12,
                    vec![VStroke {
                        pts: vec![(10.0, 10.0), (90.0, 40.0), (150.0, 30.0)],
                        argb: 0xff20_3040,
                        width: 6.0,
                    }],
                ),
                (
                    12,
                    24,
                    vec![VStroke {
                        pts: vec![(20.0, 80.0), (120.0, 90.0)],
                        argb: 0xffe0_4030,
                        width: 4.0,
                    }],
                ),
            ],
            motion: vec![
                ppstudio::MotionKey {
                    frame: 0,
                    opacity: 1.0,
                    x: 0.0,
                    y: 0.0,
                    scale: 1.0,
                    angle: 0.0,
                    ease: "linear".into(),
                    curve: None,
                    path_in: None,
                    path_out: None,
                    blur: 0.0,
                },
                ppstudio::MotionKey {
                    frame: 23,
                    opacity: 1.0,
                    x: 40.0,
                    y: -10.0,
                    scale: 1.5,
                    angle: 90.0,
                    ease: "linear".into(),
                    curve: None,
                    path_in: None,
                    path_out: None,
                    blur: 0.0,
                },
            ],
        }]
    }

    #[test]
    fn the_file_starts_as_rive_files_do() {
        let b = encode("Fox", (200, 120), 24, 24, &sample());
        assert_eq!(&b[..4], b"RIVE");
        assert_eq!(b[4], 7, "major version");
        // minor, file id, an empty table of contents, then the backboard and its end
        assert_eq!(&b[5..10], &[0, 0, 0, 23, 0]);
        // the artboard, named
        assert_eq!(b[10], 1);
        assert_eq!(&b[11..13], &[4, 3]);
        assert_eq!(&b[13..16], b"Fox");
    }

    #[test]
    fn var_uints_as_rive_reads_them() {
        let mut r = Riv::default();
        r.uint(300);
        r.uint(1148);
        assert_eq!(r.bytes, [0xac, 0x02, 0xfc, 0x08]);
    }

    /// Opens the file in Rive's own web runtime (needs node and
    /// `npm install @rive-app/canvas-advanced` in `KRAYUMI_RIVE_CHECK`): the artboard, its
    /// animation, and the layer's node moved by the last key.
    #[test]
    #[ignore]
    fn rives_runtime_reads_it() {
        let dir = std::env::var("KRAYUMI_RIVE_CHECK").expect("KRAYUMI_RIVE_CHECK");
        let b = encode("Fox", (200, 120), 24, 24, &sample());
        let path = std::path::Path::new(&dir).join("fox.riv");
        std::fs::write(&path, b).unwrap();
        let out = std::process::Command::new("node")
            .arg(std::path::Path::new(&dir).join("check.mjs"))
            .arg(&path)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        eprintln!("{text}{}", String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success());
        assert!(text.contains("artboard Fox 200x120"), "{text}");
        assert!(text.contains("animation Fox 24 fps 24 frames"), "{text}");
        assert!(text.contains("node Ink at 140.0,50.0"), "{text}");
    }

    #[test]
    fn a_line_layer_is_written_and_other_layers_are_listed() {
        use crate::shell::engine::{Phase, Sample};
        use crate::state::{Action, Tool};
        use std::time::Instant;
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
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
        e.apply(&mut s, &Action::Other("Layer: new vector layer".into()));
        e.tick(&mut s, Instant::now());
        for (i, x) in [20.0f32, 60.0, 100.0].iter().enumerate() {
            let phase = match i {
                0 => Phase::Down,
                2 => Phase::Up,
                _ => Phase::Move,
            };
            e.pointer(
                &mut s,
                phase,
                Sample {
                    x: *x,
                    y: 40.0,
                    pressure: 0.7,
                    tilt: (0.0, 0.0),
                    ms: i as u32 * 10,
                },
            );
        }
        e.tick(&mut s, Instant::now());
        let (layers, left) = layers(&mut e, &s);
        assert_eq!(layers.len(), 1);
        assert!(
            layers[0]
                .drawings
                .iter()
                .any(|d| d.2.iter().any(|st| st.pts.len() >= 2))
        );
        assert!(!left.is_empty(), "the demo's plain layers are listed");
        let dir = crate::paths::test_root().join("rive");
        let _ = std::fs::create_dir_all(&dir);
        let files = write(&mut e, &mut s, &dir, "ink").unwrap();
        let b = std::fs::read(&files[0]).unwrap();
        assert_eq!(&b[..4], b"RIVE");
        assert!(s.game_export.note.contains("Left out"));
    }
}
