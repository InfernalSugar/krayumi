//! Composition guides of one's own (the current app's `composition-elements.ts` and
//! `custom-compositions.ts`): a list of elements (a grid, a line at a ratio, a line between
//! two points, diagonals, a spiral, a frame inset, a circle or an ellipse), each solid or
//! dashed, with one colour and opacity for the whole guide. Here: the shapes they make for a
//! frame of a size, the built-in guides as elements (to start from one), and reading them
//! back (from Settings, a project or a `.ppcomp.json` file) defensively. Positions inside a
//! guide are fractions of its frame (0–1).

use serde_json::{Value, json};

use super::guides::{PHI_CUT, Pt, quarter};

/// An element of a guide (`on`: drawn; `dashed`: its lines dashed).
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    pub on: bool,
    pub dashed: bool,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Grid {
        cols: u32,
        rows: u32,
    },
    /// a line at a ratio of the frame ("golden", "third", "root2", "custom": `at`), from
    /// the start (left / top) or the end, across the width (vertical) or down
    Ratio {
        ratio: String,
        at: f32,
        from_end: bool,
        vertical: bool,
    },
    Line {
        a: Pt,
        b: Pt,
    },
    Diagonals {
        corners: bool,
        angled: bool,
    },
    Spiral {
        ratio: f32,
        flip_x: bool,
        flip_y: bool,
    },
    /// a frame inset from the edges by `inset` %
    Frame {
        inset: f32,
    },
    /// a circle (radius `rx` of the frame's short side) or an ellipse (`rx`, `ry` of its sides)
    Ellipse {
        c: Pt,
        rx: f32,
        ry: f32,
        circle: bool,
    },
}

/// The kinds an element can be, as the creator offers them: id, name.
pub const KINDS: [(&str, &str); 7] = [
    ("grid", "Grid"),
    ("ratio", "Ratio line"),
    ("line", "Line"),
    ("diagonals", "Diagonals"),
    ("spiral", "Spiral"),
    ("frame", "Frame"),
    ("ellipse", "Circle"),
];

pub const RATIOS: [(&str, &str); 4] = [
    ("golden", "Golden"),
    ("third", "1/3"),
    ("root2", "√2"),
    ("custom", "Own"),
];

/// A composition guide of one's own.
#[derive(Debug, Clone, PartialEq)]
pub struct Def {
    pub id: String,
    pub name: String,
    /// "#rrggbb"
    pub color: String,
    /// 0.05–1
    pub opacity: f32,
    pub elements: Vec<Element>,
}

pub const MAX_ELEMENTS: usize = 64;
pub const DEFAULT_COLOR: &str = "#e8492f";
pub const DEFAULT_OPACITY: f32 = 0.6;
/// the most guides one file brings in, the biggest file read
pub const MAX_IN_FILE: usize = 50;
pub const MAX_FILE: u64 = 1 << 20;
pub const FILE_EXT: &str = ".ppcomp.json";

impl Element {
    /// A new element of a kind (by its id), as the creator adds it.
    pub fn new(kind: &str) -> Element {
        let k = match kind {
            "grid" => Kind::Grid { cols: 3, rows: 3 },
            "ratio" => Kind::Ratio {
                ratio: "golden".into(),
                at: 0.5,
                from_end: false,
                vertical: true,
            },
            "line" => Kind::Line {
                a: [0.2, 0.8],
                b: [0.8, 0.2],
            },
            "diagonals" => Kind::Diagonals {
                corners: true,
                angled: false,
            },
            "spiral" => Kind::Spiral {
                ratio: PHI_CUT,
                flip_x: false,
                flip_y: false,
            },
            "frame" => Kind::Frame { inset: 10.0 },
            _ => Kind::Ellipse {
                c: [0.5, 0.5],
                rx: 0.3,
                ry: 0.3,
                circle: true,
            },
        };
        Element {
            on: true,
            dashed: false,
            kind: k,
        }
    }

    pub fn kind_id(&self) -> &'static str {
        match self.kind {
            Kind::Grid { .. } => "grid",
            Kind::Ratio { .. } => "ratio",
            Kind::Line { .. } => "line",
            Kind::Diagonals { .. } => "diagonals",
            Kind::Spiral { .. } => "spiral",
            Kind::Frame { .. } => "frame",
            Kind::Ellipse { .. } => "ellipse",
        }
    }

    /// A short name, as the creator's list shows it.
    pub fn label(&self) -> String {
        let pct = |v: f32| format!("{}%", (v * 100.0).round());
        match &self.kind {
            Kind::Grid { cols, rows } => format!("Grid {cols} × {rows}"),
            Kind::Ratio {
                ratio,
                at,
                from_end,
                vertical,
            } => {
                let name = match ratio.as_str() {
                    "golden" => "Golden".to_string(),
                    "third" => "1/3".into(),
                    "root2" => "√2".into(),
                    _ => pct(*at),
                };
                let side = match (vertical, from_end) {
                    (true, false) => "from the left",
                    (true, true) => "from the right",
                    (false, false) => "from the top",
                    (false, true) => "from the bottom",
                };
                format!("{name} line, {side}")
            }
            Kind::Line { .. } => "Line".into(),
            Kind::Diagonals { corners, angled } => match (corners, angled) {
                (true, true) => "Diagonals and 45°".into(),
                (false, true) => "45° from corners".into(),
                _ => "Diagonals".into(),
            },
            Kind::Spiral { ratio, .. } => {
                if (ratio - PHI_CUT).abs() < 0.002 {
                    "Golden spiral".into()
                } else {
                    format!("Spiral {ratio:.2}")
                }
            }
            Kind::Frame { inset } => format!("Frame inset {}%", inset.round()),
            Kind::Ellipse { circle, .. } => if *circle { "Circle" } else { "Ellipse" }.into(),
        }
    }
}

/// Where a ratio line falls, 0–1 across (or down) its frame.
pub fn ratio_at(ratio: &str, at: f32, from_end: bool) -> f32 {
    let k = match ratio {
        "golden" => PHI_CUT,
        "third" => 1.0 / 3.0,
        "root2" => std::f32::consts::FRAC_1_SQRT_2,
        _ => at,
    };
    if from_end { 1.0 - k } else { k }
}

/// A spiral stretched to the rectangle: a cut of `s` taken off one side after another
/// (going round clockwise), a quarter ellipse across each piece; the cuts drawn too.
pub fn spiral(w: f32, h: f32, s: f32) -> (Vec<[f32; 4]>, Vec<Vec<Pt>>) {
    let (mut lines, mut arcs) = (Vec::new(), Vec::new());
    let (mut x, mut y, mut rw, mut rh) = (0.0f32, 0.0f32, w, h);
    let mut side = if w >= h { 0 } else { 1 };
    for _ in 0..24 {
        if rw <= 1.0 || rh <= 1.0 {
            break;
        }
        match side {
            0 => {
                let pw = rw * s;
                arcs.push(quarter([x, y + rh], [x + pw, y], pw, rh));
                lines.push([x + pw, y, x + pw, y + rh]);
                x += pw;
                rw -= pw;
            }
            1 => {
                let ph = rh * s;
                arcs.push(quarter([x, y], [x + rw, y + ph], rw, ph));
                lines.push([x, y + ph, x + rw, y + ph]);
                y += ph;
                rh -= ph;
            }
            2 => {
                let pw = rw * s;
                arcs.push(quarter([x + rw, y], [x + rw - pw, y + rh], pw, rh));
                lines.push([x + rw - pw, y, x + rw - pw, y + rh]);
                rw -= pw;
            }
            _ => {
                let ph = rh * s;
                arcs.push(quarter([x + rw, y + rh], [x, y + rh - ph], rw, ph));
                lines.push([x, y + rh - ph, x + rw, y + rh - ph]);
                rh -= ph;
            }
        }
        side = (side + 1) % 4;
    }
    (lines, arcs)
}

/// What one element draws in a w × h frame (at 0, 0), as polylines. Off: nothing.
pub fn element_lines(e: &Element, w: f32, h: f32) -> Vec<Vec<Pt>> {
    let mut out: Vec<Vec<Pt>> = Vec::new();
    if !e.on {
        return out;
    }
    let seg = |out: &mut Vec<Vec<Pt>>, l: [f32; 4]| out.push(vec![[l[0], l[1]], [l[2], l[3]]]);
    match &e.kind {
        Kind::Grid { cols, rows } => {
            for i in 1..*cols {
                let x = w * i as f32 / *cols as f32;
                seg(&mut out, [x, 0.0, x, h]);
            }
            for j in 1..*rows {
                let y = h * j as f32 / *rows as f32;
                seg(&mut out, [0.0, y, w, y]);
            }
        }
        Kind::Ratio {
            ratio,
            at,
            from_end,
            vertical,
        } => {
            let k = ratio_at(ratio, *at, *from_end);
            seg(
                &mut out,
                if *vertical {
                    [w * k, 0.0, w * k, h]
                } else {
                    [0.0, h * k, w, h * k]
                },
            );
        }
        Kind::Line { a, b } => seg(&mut out, [a[0] * w, a[1] * h, b[0] * w, b[1] * h]),
        Kind::Diagonals { corners, angled } => {
            if *corners {
                seg(&mut out, [0.0, 0.0, w, h]);
                seg(&mut out, [w, 0.0, 0.0, h]);
            }
            if *angled {
                let m = w.min(h);
                for l in [
                    [0.0, 0.0, m, m],
                    [w, 0.0, w - m, m],
                    [0.0, h, m, h - m],
                    [w, h, w - m, h - m],
                ] {
                    seg(&mut out, l);
                }
            }
        }
        Kind::Spiral {
            ratio,
            flip_x,
            flip_y,
        } => {
            let (lines, arcs) = spiral(w, h, *ratio);
            let f = |p: Pt| -> Pt {
                [
                    if *flip_x { w - p[0] } else { p[0] },
                    if *flip_y { h - p[1] } else { p[1] },
                ]
            };
            for l in lines {
                out.push(vec![f([l[0], l[1]]), f([l[2], l[3]])]);
            }
            for a in arcs {
                out.push(a.into_iter().map(f).collect());
            }
        }
        Kind::Frame { inset } => {
            let k = inset / 100.0;
            let (x0, y0, x1, y1) = (w * k, h * k, w * (1.0 - k), h * (1.0 - k));
            out.push(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]);
        }
        Kind::Ellipse { c, rx, ry, circle } => {
            let r = w.min(h);
            let (ex, ey) = if *circle {
                (rx * r, rx * r)
            } else {
                (rx * w, ry * h)
            };
            let (cx, cy) = (c[0] * w, c[1] * h);
            out.push(
                (0..=72)
                    .map(|i| {
                        let a = i as f32 / 72.0 * std::f32::consts::TAU;
                        [cx + ex * a.cos(), cy + ey * a.sin()]
                    })
                    .collect(),
            );
        }
    }
    out
}

/// A guide's lines in a w × h frame: the solid ones and the dashed ones.
pub fn def_lines(d: &Def, w: f32, h: f32) -> (Vec<Vec<Pt>>, Vec<Vec<Pt>>) {
    let (mut solid, mut dashed) = (Vec::new(), Vec::new());
    for e in &d.elements {
        let l = element_lines(e, w, h);
        if e.dashed {
            dashed.extend(l);
        } else {
            solid.extend(l);
        }
    }
    (solid, dashed)
}

/// The built-in guides, and their names (to start a guide of one's own from one).
pub const PRESETS: [(&str, &str); 8] = [
    ("thirds", "Thirds"),
    ("phi", "Golden grid"),
    ("spiral", "Golden spiral"),
    ("triangles", "Golden triangles"),
    ("diagonals", "Diagonals"),
    ("cross", "Centre lines"),
    ("armature", "Armature"),
    ("safe", "Safe areas"),
];

/// A built-in guide as elements that draw the same lines (`aspect`: the frame's width ÷
/// height; the golden triangles' lines meet the diagonal square on only for that shape).
pub fn preset_elements(p: &str, aspect: f32, flip_x: bool, flip_y: bool) -> Vec<Element> {
    let el = |kind: Kind| Element {
        on: true,
        dashed: false,
        kind,
    };
    let line = |a: Pt, b: Pt| {
        let f = |q: Pt| -> Pt {
            [
                if flip_x { 1.0 - q[0] } else { q[0] },
                if flip_y { 1.0 - q[1] } else { q[1] },
            ]
        };
        el(Kind::Line { a: f(a), b: f(b) })
    };
    let ratio = |vertical: bool, from_end: bool| {
        el(Kind::Ratio {
            ratio: "golden".into(),
            at: 0.5,
            from_end,
            vertical,
        })
    };
    match p {
        "thirds" => vec![el(Kind::Grid { cols: 3, rows: 3 })],
        "phi" => vec![
            ratio(true, true),
            ratio(true, false),
            ratio(false, true),
            ratio(false, false),
        ],
        "spiral" => vec![el(Kind::Spiral {
            ratio: PHI_CUT,
            flip_x,
            flip_y,
        })],
        "triangles" => {
            let (w, h) = (1.0, 1.0 / aspect.max(0.01));
            let foot = |q: Pt| -> Pt {
                let t = (q[0] * w + q[1] * h) / (w * w + h * h);
                [t, t]
            };
            vec![
                line([0.0, 0.0], [1.0, 1.0]),
                line([1.0, 0.0], foot([w, 0.0])),
                line([0.0, 1.0], foot([0.0, h])),
            ]
        }
        "diagonals" => vec![el(Kind::Diagonals {
            corners: false,
            angled: true,
        })],
        "cross" => vec![
            el(Kind::Grid { cols: 2, rows: 2 }),
            el(Kind::Diagonals {
                corners: true,
                angled: false,
            }),
        ],
        "armature" => {
            let mut v = vec![el(Kind::Diagonals {
                corners: true,
                angled: false,
            })];
            for (a, b) in [
                ([0.5, 0.0], [1.0, 0.5]),
                ([1.0, 0.5], [0.5, 1.0]),
                ([0.5, 1.0], [0.0, 0.5]),
                ([0.0, 0.5], [0.5, 0.0]),
                ([0.0, 0.0], [1.0, 0.5]),
                ([0.0, 0.0], [0.5, 1.0]),
                ([1.0, 0.0], [0.0, 0.5]),
                ([1.0, 0.0], [0.5, 1.0]),
                ([0.0, 1.0], [1.0, 0.5]),
                ([0.0, 1.0], [0.5, 0.0]),
                ([1.0, 1.0], [0.0, 0.5]),
                ([1.0, 1.0], [0.5, 0.0]),
            ] {
                v.push(line(a, b));
            }
            v
        }
        "safe" => vec![
            el(Kind::Frame { inset: 5.0 }),
            el(Kind::Frame { inset: 10.0 }),
        ],
        _ => Vec::new(),
    }
}

// ---- reading and writing (anything odd clamped, unknown things left off) ----

fn num(v: &Value, k: &str, a: f32, b: f32, d: f32) -> f32 {
    v.get(k)
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite())
        .map_or(d, |x| (x as f32).clamp(a, b))
}

fn flag(v: &Value, k: &str) -> bool {
    v.get(k) == Some(&Value::Bool(true))
}

fn pt(v: &Value, k: &str, d: Pt) -> Pt {
    match v.get(k).and_then(Value::as_array) {
        Some(a) => [
            a.first()
                .and_then(Value::as_f64)
                .filter(|x| x.is_finite())
                .map_or(d[0], |x| (x as f32).clamp(0.0, 1.0)),
            a.get(1)
                .and_then(Value::as_f64)
                .filter(|x| x.is_finite())
                .map_or(d[1], |x| (x as f32).clamp(0.0, 1.0)),
        ],
        None => d,
    }
}

/// One element, checked (None: not an element this version knows).
pub fn read_element(v: &Value) -> Option<Element> {
    let kind = v.get("kind")?.as_str()?;
    if !KINDS.iter().any(|(k, _)| *k == kind) {
        return None;
    }
    let d = Element::new(kind);
    let k = match d.kind {
        Kind::Grid { cols, rows } => Kind::Grid {
            cols: num(v, "cols", 1.0, 24.0, cols as f32).round() as u32,
            rows: num(v, "rows", 1.0, 24.0, rows as f32).round() as u32,
        },
        Kind::Ratio { at, .. } => Kind::Ratio {
            ratio: v
                .get("ratio")
                .and_then(Value::as_str)
                .filter(|r| RATIOS.iter().any(|(k, _)| k == r))
                .unwrap_or("golden")
                .into(),
            at: num(v, "at", 0.0, 1.0, at),
            from_end: v.get("from").and_then(Value::as_str) == Some("end"),
            vertical: v.get("dir").and_then(Value::as_str) != Some("horizontal"),
        },
        Kind::Line { a, b } => Kind::Line {
            a: pt(v, "a", a),
            b: pt(v, "b", b),
        },
        Kind::Diagonals { .. } => Kind::Diagonals {
            corners: flag(v, "corners"),
            angled: flag(v, "angled"),
        },
        Kind::Spiral { ratio, .. } => Kind::Spiral {
            ratio: num(v, "ratio", 0.3, 0.8, ratio),
            flip_x: flag(v, "flipX"),
            flip_y: flag(v, "flipY"),
        },
        Kind::Frame { inset } => Kind::Frame {
            inset: num(v, "inset", 0.0, 45.0, inset),
        },
        Kind::Ellipse { c, rx, ry, .. } => Kind::Ellipse {
            c: pt(v, "c", c),
            rx: num(v, "rx", 0.01, 1.0, rx),
            ry: num(v, "ry", 0.01, 1.0, ry),
            circle: flag(v, "circle"),
        },
    };
    Some(Element {
        on: flag(v, "on"),
        dashed: v.get("style").and_then(Value::as_str) == Some("dashed"),
        kind: k,
    })
}

/// An element as the current app writes it.
pub fn write_element(e: &Element) -> Value {
    let mut v = match &e.kind {
        Kind::Grid { cols, rows } => json!({ "kind": "grid", "cols": cols, "rows": rows }),
        Kind::Ratio {
            ratio,
            at,
            from_end,
            vertical,
        } => json!({
            "kind": "ratio",
            "ratio": ratio,
            "at": at,
            "from": if *from_end { "end" } else { "start" },
            "dir": if *vertical { "vertical" } else { "horizontal" },
        }),
        Kind::Line { a, b } => json!({ "kind": "line", "a": a, "b": b }),
        Kind::Diagonals { corners, angled } => {
            json!({ "kind": "diagonals", "corners": corners, "angled": angled })
        }
        Kind::Spiral {
            ratio,
            flip_x,
            flip_y,
        } => json!({ "kind": "spiral", "ratio": ratio, "flipX": flip_x, "flipY": flip_y }),
        Kind::Frame { inset } => json!({ "kind": "frame", "inset": inset }),
        Kind::Ellipse { c, rx, ry, circle } => {
            json!({ "kind": "ellipse", "c": c, "rx": rx, "ry": ry, "circle": circle })
        }
    };
    v["on"] = json!(e.on);
    v["style"] = json!(if e.dashed { "dashed" } else { "solid" });
    v
}

fn id_ok(id: &str) -> bool {
    id.strip_prefix("mc-").is_some_and(|r| {
        (1..=24).contains(&r.len())
            && r.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    })
}

/// A guide, checked (None: not one). Its id is "" when it had none (or a bad one).
pub fn read_def(v: &Value) -> Option<Def> {
    let elements = v.get("elements")?.as_array()?;
    let name: String = v
        .get("name")
        .and_then(Value::as_str)
        .map(|n| n.trim().chars().take(40).collect())
        .unwrap_or_default();
    let color = v
        .get("color")
        .and_then(Value::as_str)
        .filter(|c| {
            c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
        })
        .map_or(DEFAULT_COLOR.to_string(), |c| c.to_lowercase());
    Some(Def {
        id: v
            .get("id")
            .and_then(Value::as_str)
            .filter(|i| id_ok(i))
            .unwrap_or("")
            .into(),
        name: if name.is_empty() {
            "My composition".into()
        } else {
            name
        },
        color,
        opacity: num(v, "opacity", 0.05, 1.0, DEFAULT_OPACITY),
        elements: elements
            .iter()
            .take(MAX_ELEMENTS)
            .filter_map(read_element)
            .collect(),
    })
}

/// A guide as the current app writes it (in a project's guides, Settings, a file).
pub fn write_def(d: &Def, with_id: bool) -> Value {
    let mut v = json!({
        "name": d.name,
        "color": d.color,
        "opacity": d.opacity,
        "elements": d.elements.iter().map(write_element).collect::<Vec<_>>(),
    });
    if with_id && !d.id.is_empty() {
        v["id"] = json!(d.id);
    }
    v
}

/// Guides as a file's text (without their ids: each import gets new ones).
pub fn file_text(defs: &[Def]) -> String {
    serde_json::to_string_pretty(&json!({
        "kind": "krayumi-composition",
        "version": 1,
        "compositions": defs.iter().map(|d| write_def(d, false)).collect::<Vec<_>>(),
    }))
    .unwrap_or_default()
}

/// The guides in a file's text (a file of several, or a single one); none if none can be
/// read. Their ids are dropped.
pub fn read_file(text: &str) -> Vec<Def> {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let list: Vec<Value> = match (&v.get("compositions"), &v) {
        (Some(Value::Array(a)), _) => a.clone(),
        (_, Value::Array(a)) => a.clone(),
        _ => vec![v.clone()],
    };
    list.iter()
        .take(MAX_IN_FILE)
        .filter_map(read_def)
        .map(|d| Def {
            id: String::new(),
            ..d
        })
        .collect()
}

/// A file name for a guide: its name made safe, with the extension.
pub fn file_name(name: &str) -> String {
    let safe: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '_' || *c == '-')
        .collect();
    let safe = safe.split_whitespace().collect::<Vec<_>>().join(" ");
    format!(
        "{}{FILE_EXT}",
        if safe.is_empty() {
            "composition"
        } else {
            &safe
        }
    )
}

/// A new id, not one of `taken`.
pub fn new_id(taken: &[String]) -> String {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let mut n = 0u64;
    loop {
        let id = format!("mc-{}", base36(t + n));
        if !taken.contains(&id) {
            return id;
        }
        n += 1;
    }
}

fn base36(mut n: u64) -> String {
    let mut s = Vec::new();
    loop {
        s.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guide_goes_out_and_comes_back_the_same() {
        let d = Def {
            id: "mc-abc".into(),
            name: "Mine".into(),
            color: "#3d6bff".into(),
            opacity: 0.5,
            elements: KINDS.iter().map(|(k, _)| Element::new(k)).collect(),
        };
        let back = read_def(&write_def(&d, true)).unwrap();
        assert_eq!(back, d);
        let file = read_file(&file_text(&[d.clone(), d.clone()]));
        assert_eq!(file.len(), 2);
        assert_eq!(file[0].id, "", "a file's guides get new ids");
        assert_eq!(file[0].elements, d.elements);
    }

    #[test]
    fn odd_guides_are_cleaned() {
        let v = serde_json::json!({
            "id": "BAD",
            "name": "   ",
            "color": "red",
            "opacity": 9,
            "elements": [{"kind": "grid", "cols": 99, "on": true}, {"kind": "teapot"}, 3]
        });
        let d = read_def(&v).unwrap();
        assert_eq!(
            (d.id.as_str(), d.name.as_str(), d.color.as_str()),
            ("", "My composition", DEFAULT_COLOR)
        );
        assert_eq!(d.opacity, 1.0);
        assert_eq!(d.elements.len(), 1);
        assert_eq!(d.elements[0].kind, Kind::Grid { cols: 24, rows: 3 });
        assert!(read_file("not json").is_empty());
        assert_eq!(file_name("A/B: c?"), "AB c.ppcomp.json");
    }

    #[test]
    fn elements_draw_their_lines() {
        let g = element_lines(&Element::new("grid"), 300.0, 300.0);
        assert_eq!(g.len(), 4, "a 3 × 3 grid: 2 across, 2 down");
        assert_eq!(g[0], vec![[100.0, 0.0], [100.0, 300.0]]);
        let r = element_lines(&Element::new("ratio"), 1000.0, 100.0);
        assert!((r[0][0][0] - 618.034).abs() < 0.1, "the golden cut");
        let mut off = Element::new("frame");
        off.on = false;
        assert!(element_lines(&off, 10.0, 10.0).is_empty());
        // the built-in thirds as elements: the same lines as the guide
        let els = preset_elements("thirds", 1.5, false, false);
        let d = Def {
            id: String::new(),
            name: String::new(),
            color: DEFAULT_COLOR.into(),
            opacity: 0.6,
            elements: els,
        };
        let (solid, dashed) = def_lines(&d, 300.0, 200.0);
        assert_eq!((solid.len(), dashed.len()), (4, 0));
        assert!(new_id(&[]).starts_with("mc-"));
    }

    // ---- the current app's checks (`composition-elements.test.ts`), the same numbers ----

    const W: f32 = 1200.0;
    const H: f32 = 800.0;

    fn segs(lines: &[Vec<Pt>]) -> Vec<[f32; 4]> {
        lines
            .iter()
            .flat_map(|l| l.windows(2).map(|w| [w[0][0], w[0][1], w[1][0], w[1][1]]))
            .collect()
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn grids_ratio_lines_and_lines_as_the_current_app_makes_them() {
        let grid = Element {
            kind: Kind::Grid { cols: 4, rows: 2 },
            ..Element::new("grid")
        };
        assert_eq!(
            segs(&element_lines(&grid, W, H)),
            vec![
                [300.0, 0.0, 300.0, 800.0],
                [600.0, 0.0, 600.0, 800.0],
                [900.0, 0.0, 900.0, 800.0],
                [0.0, 400.0, 1200.0, 400.0],
            ]
        );
        let ratio = |r: &str, at: f32, from_end: bool, vertical: bool| Element {
            kind: Kind::Ratio {
                ratio: r.into(),
                at,
                from_end,
                vertical,
            },
            ..Element::new("ratio")
        };
        let first = |e: &Element| segs(&element_lines(e, W, H))[0];
        assert!(close(first(&Element::new("ratio"))[0], W * PHI_CUT));
        assert!(close(
            first(&ratio("golden", 0.5, true, false))[1],
            H * (1.0 - PHI_CUT)
        ));
        assert!(close(first(&ratio("third", 0.5, false, true))[0], 400.0));
        assert!(close(
            first(&ratio("root2", 0.5, false, true))[0],
            W / 2f32.sqrt()
        ));
        assert!(close(first(&ratio("custom", 0.25, true, true))[0], 900.0));
        let line = Element {
            kind: Kind::Line {
                a: [0.0, 0.5],
                b: [1.0, 0.25],
            },
            ..Element::new("line")
        };
        assert_eq!(
            segs(&element_lines(&line, W, H)),
            vec![[0.0, 400.0, 1200.0, 200.0]]
        );
    }

    #[test]
    fn diagonals_frames_circles_and_ellipses_as_the_current_app_makes_them() {
        let both = Element {
            kind: Kind::Diagonals {
                corners: true,
                angled: true,
            },
            ..Element::new("diagonals")
        };
        assert_eq!(element_lines(&both, W, H).len(), 6);
        let frame = segs(&element_lines(&Element::new("frame"), W, H));
        assert_eq!(frame[0], [120.0, 80.0, 1080.0, 80.0]);
        assert_eq!(frame.len(), 4);
        // a circle: radius a quarter of the short side; an ellipse: of each side
        let ell = |rx: f32, ry: f32, circle: bool| {
            let e = Element {
                kind: Kind::Ellipse {
                    c: [0.5, 0.5],
                    rx,
                    ry,
                    circle,
                },
                ..Element::new("ellipse")
            };
            let l = &element_lines(&e, W, H)[0];
            // (the points at 0° and 90°: the radii)
            (l[0][0] - 600.0, l[18][1] - 400.0)
        };
        let (rx, ry) = ell(0.25, 0.3, true);
        assert!(close(rx, 200.0) && close(ry, 200.0));
        let (rx, ry) = ell(0.25, 0.5, false);
        assert!(close(rx, 300.0) && close(ry, 400.0));
        let off = Element { on: false, ..both };
        assert!(element_lines(&off, W, H).is_empty());
    }

    #[test]
    fn a_spiral_at_any_ratio_four_ways_round() {
        let s = Element::new("spiral");
        let arcs = |e: &Element| {
            let Kind::Spiral { ratio, .. } = e.kind else {
                unreachable!()
            };
            spiral(W, H, ratio).1
        };
        assert!(close(
            *arcs(&s)[0].last().map(|p| &p[0]).unwrap(),
            W * PHI_CUT
        ));
        let half = Element {
            kind: Kind::Spiral {
                ratio: 0.5,
                flip_x: false,
                flip_y: false,
            },
            ..s.clone()
        };
        assert!(close(arcs(&half)[0].last().unwrap()[0], W / 2.0));
        // where each ends: a corner of its own for each way round
        let ends: std::collections::HashSet<(i32, i32)> =
            [(false, false), (true, false), (false, true), (true, true)]
                .iter()
                .map(|&(flip_x, flip_y)| {
                    let e = Element {
                        kind: Kind::Spiral {
                            ratio: PHI_CUT,
                            flip_x,
                            flip_y,
                        },
                        ..s.clone()
                    };
                    let l = element_lines(&e, W, H);
                    let end = *l.last().unwrap().last().unwrap();
                    (
                        (end[0] - W / 2.0).signum() as i32,
                        (end[1] - H / 2.0).signum() as i32,
                    )
                })
                .collect();
        assert_eq!(ends.len(), 4);
    }

    #[test]
    fn every_built_in_guide_made_of_elements_draws_the_same_lines() {
        use super::super::guides::{Composition, composition_lines, custom_lines};
        let key = |l: &[f32; 4]| {
            let r = |v: f32| (v * 10.0).round() as i64;
            let (a, b) = ((r(l[0]), r(l[1])), (r(l[2]), r(l[3])));
            if a <= b { (a, b) } else { (b, a) }
        };
        for (p, _) in PRESETS {
            for (fx, fy) in [(false, false), (true, false), (false, true)] {
                let built = Composition {
                    preset: p.into(),
                    flip_x: fx,
                    flip_y: fy,
                    offset: None,
                    scale: None,
                    custom: None,
                };
                let made = Composition {
                    preset: "custom".into(),
                    flip_x: false,
                    flip_y: false,
                    custom: Some(write_def(
                        &Def {
                            id: "mc-test".into(),
                            name: "Test".into(),
                            color: "#3d6bff".into(),
                            opacity: 0.5,
                            elements: preset_elements(p, W / H, fx, fy),
                        },
                        true,
                    )),
                    ..built.clone()
                };
                let mut a: Vec<_> = segs(&composition_lines(&built, W, H))
                    .iter()
                    .map(key)
                    .collect();
                let (_, solid, dashed) = custom_lines(&made, W, H).unwrap();
                assert!(dashed.is_empty());
                let mut b: Vec<_> = segs(&solid).iter().map(key).collect();
                a.sort();
                a.dedup();
                b.sort();
                b.dedup();
                assert_eq!(a, b, "{p} flipped {fx} {fy}");
            }
        }
    }

    #[test]
    fn placed_and_flipped_inside_its_own_frame_as_the_current_app_places_it() {
        use super::super::guides::{Composition, custom_lines};
        let def = |e: Element| {
            write_def(
                &Def {
                    id: "mc-test".into(),
                    name: "Test".into(),
                    color: "#3d6bff".into(),
                    opacity: 0.5,
                    elements: vec![e],
                },
                true,
            )
        };
        let c = Composition {
            preset: "custom".into(),
            flip_x: true,
            flip_y: false,
            offset: Some([0.25, 0.0]),
            scale: Some(0.5),
            custom: Some(def(Element {
                kind: Kind::Line {
                    a: [0.0, 0.0],
                    b: [0.5, 1.0],
                },
                ..Element::new("line")
            })),
        };
        // in its frame (600, 200)–(1200, 600), mirrored: from the top right to the bottom middle
        let (colour, solid, _) = custom_lines(&c, W, H).unwrap();
        assert_eq!(segs(&solid), vec![[1200.0, 200.0, 900.0, 600.0]]);
        assert!(
            close(colour[2], 1.0) && close(colour[3], 0.5),
            "its colour and opacity"
        );
        let circle = Composition {
            custom: Some(def(Element::new("ellipse"))),
            ..c
        };
        let (_, solid, _) = custom_lines(&circle, W, H).unwrap();
        let l = &solid[0];
        let (cx, cy) = (
            l.iter().map(|p| p[0]).sum::<f32>() / l.len() as f32,
            l.iter().map(|p| p[1]).sum::<f32>() / l.len() as f32,
        );
        // (the closing point counts twice: the middle within a pixel or two)
        assert!(
            (cx - 900.0).abs() < 3.0 && (cy - 400.0).abs() < 1.0,
            "{cx} {cy}"
        );
        let r = l
            .iter()
            .map(|p| (p[0] - 900.0).hypot(p[1] - 400.0))
            .fold(0.0, f32::max);
        assert!((r - 120.0).abs() < 0.5, "{r}");
    }

    #[test]
    fn odd_guides_are_cleaned_as_the_current_app_cleans_them() {
        let d = read_def(&serde_json::json!({
            "id": "not an id",
            "name": "  A very long name that goes on and on and on past forty letters  ",
            "color": "red",
            "opacity": 7,
            "elements": [
                { "kind": "grid", "on": true, "style": "wavy", "cols": 400, "rows": -3 },
                { "kind": "line", "on": "yes", "a": [5, -2], "b": ["x", 0.5] },
                { "kind": "teapot", "on": true },
                { "kind": "spiral", "on": true, "ratio": 99, "flipX": 1 },
                { "kind": "ratio", "on": true, "ratio": "silver", "at": null, "from": "middle", "dir": "up" },
                { "kind": "ellipse", "on": true, "c": [0.5], "rx": 0, "ry": 1e9 },
                null,
                "grid"
            ]
        }))
        .unwrap();
        assert_eq!(d.id, "");
        assert_eq!(d.name.chars().count(), 40);
        assert_eq!(d.color, DEFAULT_COLOR);
        assert_eq!(d.opacity, 1.0);
        let kinds: Vec<&str> = d.elements.iter().map(|e| e.kind_id()).collect();
        assert_eq!(kinds, ["grid", "line", "spiral", "ratio", "ellipse"]);
        assert!(d.elements[0].on && !d.elements[0].dashed);
        assert_eq!(d.elements[0].kind, Kind::Grid { cols: 24, rows: 1 });
        assert!(!d.elements[1].on);
        assert_eq!(
            d.elements[1].kind,
            Kind::Line {
                a: [1.0, 0.0],
                b: [0.8, 0.5]
            }
        );
        assert_eq!(
            d.elements[2].kind,
            Kind::Spiral {
                ratio: 0.8,
                flip_x: false,
                flip_y: false
            }
        );
        assert_eq!(
            d.elements[3].kind,
            Kind::Ratio {
                ratio: "golden".into(),
                at: 0.5,
                from_end: false,
                vertical: true
            }
        );
        assert_eq!(
            d.elements[4].kind,
            Kind::Ellipse {
                c: [0.5, 0.5],
                rx: 0.01,
                ry: 1.0,
                circle: false
            }
        );
        let many = read_def(&serde_json::json!({
            "elements": vec![serde_json::json!({ "kind": "frame", "on": true }); 500]
        }))
        .unwrap();
        assert_eq!(many.elements.len(), MAX_ELEMENTS);
        assert!(read_def(&serde_json::json!({ "name": "no elements" })).is_none());
        assert!(read_def(&serde_json::json!("grid")).is_none());
        assert!(
            !read_element(&serde_json::json!({ "kind": "grid" }))
                .unwrap()
                .on
        );
    }

    #[test]
    fn the_current_apps_files_read_and_ours_read_there() {
        // as `compositionFile` writes it (JSON.stringify, a space of indent)
        let theirs = r##"{
 "kind": "krayumi-composition",
 "version": 1,
 "compositions": [
  {
   "name": "Test",
   "color": "#3D6BFF",
   "opacity": 0.5,
   "elements": [
    { "on": true, "style": "solid", "kind": "grid", "cols": 3, "rows": 3 },
    { "on": true, "style": "dashed", "kind": "line", "a": [0.2, 0.8], "b": [0.8, 0.2] }
   ]
  },
  {
   "name": "Two",
   "color": "#3d6bff",
   "opacity": 0.5,
   "elements": [
    { "on": true, "style": "solid", "kind": "ellipse", "c": [0.5, 0.5], "rx": 0.3, "ry": 0.3, "circle": true },
    { "on": false, "style": "solid", "kind": "ratio", "ratio": "third", "at": 0.5, "from": "end", "dir": "horizontal" },
    { "on": true, "style": "solid", "kind": "spiral", "ratio": 0.6180339887498949, "flipX": true, "flipY": false }
   ]
  }
 ]
}"##;
        let back = read_file(theirs);
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].color, "#3d6bff");
        assert!(back[0].elements[1].dashed);
        assert_eq!(back[0].elements[1].kind, Element::new("line").kind);
        assert_eq!(
            back[1].elements[1],
            Element {
                on: false,
                dashed: false,
                kind: Kind::Ratio {
                    ratio: "third".into(),
                    at: 0.5,
                    from_end: true,
                    vertical: false
                }
            }
        );
        assert!(matches!(
            back[1].elements[2].kind,
            Kind::Spiral {
                flip_x: true,
                flip_y: false,
                ..
            }
        ));
        // ours, read as the current app reads it: the keys and values it looks for
        let ours: serde_json::Value = serde_json::from_str(&file_text(&back)).unwrap();
        assert_eq!(ours["kind"], "krayumi-composition");
        assert_eq!(ours["version"], 1);
        let el = &ours["compositions"][1]["elements"];
        assert_eq!(el[1]["from"], "end");
        assert_eq!(el[1]["dir"], "horizontal");
        assert_eq!(el[1]["style"], "solid");
        assert_eq!(el[1]["on"], false);
        assert_eq!(el[2]["flipX"], true);
        assert!(
            ours["compositions"][0].get("id").is_none(),
            "no ids in a file"
        );
        assert_eq!(read_file(&file_text(&back)), back);
        // a single guide on its own reads too; odd files bring nothing
        assert_eq!(
            read_file(&write_def(&back[0], false).to_string()),
            vec![back[0].clone()]
        );
        assert!(read_file(r#"{"compositions": [1, 2]}"#).is_empty());
        assert_eq!(file_name("Hero / shot?"), "Hero shot.ppcomp.json");
    }
}
