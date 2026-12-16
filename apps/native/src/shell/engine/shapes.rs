//! Shape layers in the app: a rectangle (corners rounded or not), an ellipse, a line, a
//! regular polygon or a pen path (curves, open or closed),
//! kept editable with its fill and outline. The Shape tool makes one when "Shape layer" is
//! on; Layers menu → Change the shape… changes it (live, one undo step); its pixels are
//! drawn here, smooth-edged, from the shape's description (FORMAT.md, "Shape layers"); the
//! shape layers export as one SVG.

use serde_json::{Value, json};

use super::Engine;
use super::files::load::{colour_hex, hex_colour};
use super::tools::pen::{Anchor, PenPath, Pt, sample_path};
use crate::state::State;

/// What a shape is, as the window's tabs show them (a pen path is the fifth kind: made
/// from the Pen's path, never picked).
pub const KINDS: [&str; 4] = ["Rectangle", "Ellipse", "Line", "Polygon"];
/// The name of every kind, a pen path's too.
pub const NAMES: [&str; 5] = ["Rectangle", "Ellipse", "Line", "Polygon", "Path"];
/// A pen path's kind.
pub const PATH: usize = 4;
/// A polygon's kind.
pub const POLYGON: usize = 3;

/// A shape: its kind, the box it was dragged out as (a line: its ends; a path: the box
/// around its points), its fill and outline.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeSpec {
    /// 0 rectangle, 1 ellipse, 2 line, 3 polygon, 4 path ([`NAMES`])
    pub kind: usize,
    pub a: (f32, f32),
    pub b: (f32, f32),
    /// None: not filled (a line or an open path never is)
    pub fill: Option<[f32; 3]>,
    /// None: no outline
    pub stroke: Option<[f32; 3]>,
    /// the outline's width, px
    pub width: f32,
    /// a rectangle's corners' radius, px
    pub radius: f32,
    /// a polygon's sides (3–64): its corners on the ellipse in its box, the first at the top
    pub sides: u32,
    /// a path's points (canvas px)
    pub path: Vec<Anchor>,
    /// whether a path goes back to its first point
    pub closed: bool,
}

impl Default for ShapeSpec {
    fn default() -> Self {
        ShapeSpec {
            kind: 0,
            a: (0.0, 0.0),
            b: (100.0, 100.0),
            fill: Some([0.0; 3]),
            stroke: None,
            width: 4.0,
            radius: 0.0,
            sides: 6,
            path: Vec::new(),
            closed: false,
        }
    }
}

fn hex3(c: [f32; 3]) -> String {
    colour_hex([c[0], c[1], c[2], 1.0])
}

fn colour_of(v: &Value, key: &str) -> Option<[f32; 3]> {
    let c = hex_colour(v.get(key)?.as_str()?)?;
    Some([c[0], c[1], c[2]])
}

/// The most points a path keeps.
const MAX_POINTS: usize = 4096;

/// A regular polygon's corners in the box `a`–`b`, the first at the top.
pub fn polygon_corners(a: (f32, f32), b: (f32, f32), sides: u32) -> Vec<Pt> {
    let (cx, cy) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let (rx, ry) = (((b.0 - a.0) / 2.0).abs(), ((b.1 - a.1) / 2.0).abs());
    let n = sides.clamp(3, 64);
    (0..n)
        .map(|i| {
            let t = i as f32 / n as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            (cx + rx * t.cos(), cy + ry * t.sin())
        })
        .collect()
}

/// The box around points.
fn box_of(pts: &[Pt]) -> (f32, f32, f32, f32) {
    pts.iter().fold(
        (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
        |(x0, y0, x1, y1), p| (x0.min(p.0), y0.min(p.1), x1.max(p.0), y1.max(p.1)),
    )
}

impl ShapeSpec {
    /// A shape layer's description of a pen path (its box from its points).
    pub fn from_path(path: &PenPath) -> ShapeSpec {
        let mut sh = ShapeSpec {
            kind: PATH,
            path: path.anchors.iter().take(MAX_POINTS).copied().collect(),
            closed: path.closed && path.anchors.len() > 2,
            ..Default::default()
        };
        sh.fit_box();
        sh
    }

    /// A path's box set from its points.
    fn fit_box(&mut self) {
        if self.path.is_empty() {
            return;
        }
        let pts: Vec<Pt> = self.path.iter().map(|a| a.p).collect();
        let (x0, y0, x1, y1) = box_of(&pts);
        self.a = (x0, y0);
        self.b = (x1, y1);
    }

    /// The box changed to `a`–`b`: a path's points (and handles) go with it.
    pub fn set_box(&mut self, a: (f32, f32), b: (f32, f32)) {
        if self.kind == PATH {
            let (sx, sy) = (self.b.0 - self.a.0, self.b.1 - self.a.1);
            let (nx, ny) = (b.0 - a.0, b.1 - a.1);
            let (o, na) = (self.a, a);
            let map = |p: Pt| {
                (
                    na.0 + if sx.abs() > 1e-6 {
                        (p.0 - o.0) / sx * nx
                    } else {
                        p.0 - o.0
                    },
                    na.1 + if sy.abs() > 1e-6 {
                        (p.1 - o.1) / sy * ny
                    } else {
                        p.1 - o.1
                    },
                )
            };
            for an in &mut self.path {
                an.p = map(an.p);
                an.hin = map(an.hin);
                an.hout = map(an.hout);
            }
        }
        self.a = a;
        self.b = b;
    }

    /// Whether it's drawn as a line: a line, or a path that isn't closed (never filled).
    fn open(&self) -> bool {
        self.kind == 2 || (self.kind == PATH && !self.closed)
    }

    /// The file's description.
    pub fn spec(&self) -> String {
        let kind = ["rectangle", "ellipse", "line", "polygon", "path"][self.kind.min(PATH)];
        let mut v = json!({
            "kind": kind,
            "x0": self.a.0, "y0": self.a.1, "x1": self.b.0, "y1": self.b.1,
            "fill": self.fill.map(hex3),
            "stroke": self.stroke.map(hex3),
            "width": self.width,
            "radius": self.radius,
        });
        if self.kind == POLYGON {
            v["sides"] = json!(self.sides);
        }
        if self.kind == PATH {
            v["points"] = Value::Array(
                self.path
                    .iter()
                    .map(|a| json!([a.p.0, a.p.1, a.hin.0, a.hin.1, a.hout.0, a.hout.1]))
                    .collect(),
            );
            v["closed"] = json!(self.closed);
        }
        v.to_string()
    }

    pub fn parse(spec: &str) -> Option<ShapeSpec> {
        let v: Value = serde_json::from_str(spec).ok()?;
        let kind = match v.get("kind")?.as_str()? {
            "rectangle" => 0,
            "ellipse" => 1,
            "line" => 2,
            "polygon" => POLYGON,
            "path" => PATH,
            _ => return None,
        };
        let num = |k: &str| {
            v.get(k)
                .and_then(Value::as_f64)
                .map(|n| n as f32)
                .filter(|n| n.is_finite())
        };
        let span = |n: f32| n.clamp(-1e5, 1e5);
        let mut path = Vec::new();
        if kind == PATH {
            for p in v.get("points")?.as_array()?.iter().take(MAX_POINTS) {
                let n: Vec<f32> = p
                    .as_array()?
                    .iter()
                    .map(|x| x.as_f64().map(|x| span(x as f32)).filter(|x| x.is_finite()))
                    .collect::<Option<_>>()?;
                if n.len() != 6 {
                    return None;
                }
                path.push(Anchor {
                    p: (n[0], n[1]),
                    hin: (n[2], n[3]),
                    hout: (n[4], n[5]),
                });
            }
            if path.len() < 2 {
                return None;
            }
        }
        let closed = kind == PATH && path.len() > 2 && v["closed"].as_bool() == Some(true);
        let open = kind == 2 || (kind == PATH && !closed);
        let mut sh = ShapeSpec {
            kind,
            a: (span(num("x0")?), span(num("y0")?)),
            b: (span(num("x1")?), span(num("y1")?)),
            fill: if open { None } else { colour_of(&v, "fill") },
            stroke: colour_of(&v, "stroke"),
            width: num("width").unwrap_or(4.0).clamp(0.5, 400.0),
            radius: num("radius").unwrap_or(0.0).clamp(0.0, 1e5),
            sides: v["sides"].as_u64().unwrap_or(6).clamp(3, 64) as u32,
            path,
            closed,
        };
        if kind == PATH {
            sh.fit_box();
        }
        Some(sh)
    }

    /// The shape's box, (x0, y0, x1, y1), ordered.
    fn bounds(&self) -> (f32, f32, f32, f32) {
        (
            self.a.0.min(self.b.0),
            self.a.1.min(self.b.1),
            self.a.0.max(self.b.0),
            self.a.1.max(self.b.1),
        )
    }

    /// A polygon's or path's outline as points (a path's curves about every px).
    fn outline(&self) -> Vec<Pt> {
        match self.kind {
            POLYGON => polygon_corners(self.a, self.b, self.sides),
            _ => {
                let mut pts = sample_path(
                    &PenPath {
                        anchors: self.path.clone(),
                        closed: self.closed,
                    },
                    1.0,
                );
                pts.dedup();
                pts
            }
        }
    }

    /// The line text stands on along the shape (#403): an ellipse from its left round over
    /// its top, a rectangle along its top then round, a line from end to end, a polygon or
    /// path along its outline (closed ones back to their start).
    pub fn baseline(&self) -> Vec<Pt> {
        let (x0, y0, x1, y1) = self.bounds();
        let mut pts = match self.kind {
            0 => vec![(x0, y1), (x0, y0), (x1, y0), (x1, y1), (x0, y1)],
            1 => {
                let (cx, cy, rx, ry) = (
                    (x0 + x1) / 2.0,
                    (y0 + y1) / 2.0,
                    (x1 - x0) / 2.0,
                    (y1 - y0) / 2.0,
                );
                let n = 180;
                (0..=n)
                    .map(|i| {
                        let t = std::f32::consts::TAU * i as f32 / n as f32;
                        (cx - rx * t.cos(), cy - ry * t.sin())
                    })
                    .collect()
            }
            2 => vec![self.a, self.b],
            _ => self.outline(),
        };
        if (self.kind == POLYGON || (self.kind == PATH && self.closed))
            && let Some(&first) = pts.first()
        {
            pts.push(first);
        }
        pts
    }

    /// How far (px) point (x, y) is from the shape's edge: negative inside.
    fn edge(&self, x: f32, y: f32) -> f32 {
        let (x0, y0, x1, y1) = self.bounds();
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let (hw, hh) = (((x1 - x0) / 2.0).max(0.5), ((y1 - y0) / 2.0).max(0.5));
        match self.kind {
            0 => {
                let r = self.radius.min(hw).min(hh);
                let qx = (x - cx).abs() - (hw - r);
                let qy = (y - cy).abs() - (hh - r);
                qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
            }
            1 => {
                let (u, v) = ((x - cx) / hw, (y - cy) / hh);
                // (scaled by the nearer radius: near enough for an edge a pixel wide)
                (u.hypot(v) - 1.0) * hw.min(hh)
            }
            _ => seg_dist((x, y), self.a, self.b),
        }
    }

    /// The shape's pixels: straight-alpha sRGB RGBA8 `w`×`h` from (`x`, `y`) on a
    /// `cw`×`ch` canvas (cut to it; None when nothing of it is on the canvas).
    pub fn pixels(&self, cw: u32, ch: u32) -> Option<(i32, i32, u32, u32, Vec<u8>)> {
        let pad = self.stroke.map_or(0.0, |_| self.width / 2.0) + 2.0;
        let poly = (self.kind >= POLYGON).then(|| self.outline());
        let (x0, y0, x1, y1) = match &poly {
            Some(p) if !p.is_empty() => box_of(p),
            Some(_) => return None,
            None => self.bounds(),
        };
        let gx0 = ((x0 - pad).floor() as i32).max(0);
        let gy0 = ((y0 - pad).floor() as i32).max(0);
        let gx1 = ((x1 + pad).ceil() as i32).min(cw as i32);
        let gy1 = ((y1 + pad).ceil() as i32).min(ch as i32);
        if gx1 <= gx0 || gy1 <= gy0 {
            return None;
        }
        let (w, h) = ((gx1 - gx0) as u32, (gy1 - gy0) as u32);
        let mut out = vec![0u8; (w * h * 4) as usize];
        let half = self.width / 2.0;
        let line = self.open();
        let closed = !line;
        // a polygon's or path's edges, found near each pixel through a grid
        let near = poly.as_ref().map(|p| {
            let reach = self.stroke.map_or(0.0, |_| half) + 1.5;
            Near::new(p, closed, (gx0, gy0, w, h), reach)
        });
        let mut crossings: Vec<f32> = Vec::new();
        for py in 0..h {
            let y = (gy0 + py as i32) as f32 + 0.5;
            if let (Some(n), true) = (&near, closed) {
                n.crossings(y, &mut crossings);
            }
            let mut c = 0;
            for px in 0..w {
                let x = (gx0 + px as i32) as f32 + 0.5;
                let d = match &near {
                    Some(n) => {
                        let dist = n.dist(px, py, (x, y));
                        if closed {
                            while c < crossings.len() && crossings[c] < x {
                                c += 1;
                            }
                            if c % 2 == 1 { -dist } else { dist }
                        } else {
                            dist
                        }
                    }
                    None => self.edge(x, y),
                };
                // the fill under the outline, each smooth over a pixel
                let mut col = [0.0f32; 3];
                let mut a = 0.0f32;
                if let Some(f) = self.fill.filter(|_| !line) {
                    let k = (0.5 - d).clamp(0.0, 1.0);
                    col = f;
                    a = k;
                }
                if let Some(st) = self.stroke {
                    let k = (half + 0.5 - if line { d } else { d.abs() }).clamp(0.0, 1.0);
                    if k > 0.0 {
                        let na = k + a * (1.0 - k);
                        col =
                            [0, 1, 2].map(|i| (st[i] * k + col[i] * a * (1.0 - k)) / na.max(1e-6));
                        a = na;
                    }
                }
                if a > 0.0 {
                    let i = ((py * w + px) * 4) as usize;
                    for c in 0..3 {
                        out[i + c] = (col[c].clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                    out[i + 3] = (a * 255.0).round() as u8;
                }
            }
        }
        Some((gx0, gy0, w, h, out))
    }

    /// The shape as an SVG element.
    pub fn svg(&self) -> String {
        let paint = |c: Option<[f32; 3]>| c.map_or_else(|| "none".to_string(), hex3);
        let stroke = match self.stroke {
            Some(c) => format!(
                r#" stroke="{}" stroke-width="{}" stroke-linejoin="round""#,
                hex3(c),
                self.width
            ),
            None => String::new(),
        };
        let (x0, y0, x1, y1) = self.bounds();
        match self.kind {
            0 => format!(
                r#"<rect x="{x0}" y="{y0}" width="{}" height="{}" rx="{}" fill="{}"{stroke}/>"#,
                x1 - x0,
                y1 - y0,
                self.radius,
                paint(self.fill)
            ),
            1 => format!(
                r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}" fill="{}"{stroke}/>"#,
                (x0 + x1) / 2.0,
                (y0 + y1) / 2.0,
                (x1 - x0) / 2.0,
                (y1 - y0) / 2.0,
                paint(self.fill)
            ),
            POLYGON => {
                let pts: Vec<String> = polygon_corners(self.a, self.b, self.sides)
                    .iter()
                    .map(|p| format!("{},{}", p.0, p.1))
                    .collect();
                format!(
                    r#"<polygon points="{}" fill="{}"{stroke}/>"#,
                    pts.join(" "),
                    paint(self.fill)
                )
            }
            PATH => {
                let mut d = String::new();
                if let Some(f) = self.path.first() {
                    d.push_str(&format!("M{} {}", f.p.0, f.p.1));
                }
                let n = self.path.len();
                let segs = if self.closed { n } else { n.saturating_sub(1) };
                for i in 0..segs {
                    let (a, b) = (self.path[i], self.path[(i + 1) % n]);
                    d.push_str(&format!(
                        " C{} {} {} {} {} {}",
                        a.hout.0, a.hout.1, b.hin.0, b.hin.1, b.p.0, b.p.1
                    ));
                }
                if self.closed {
                    d.push_str(" Z");
                }
                let fill = if self.closed {
                    paint(self.fill)
                } else {
                    "none".into()
                };
                format!(r#"<path d="{d}" fill="{fill}" stroke-linecap="round"{stroke}/>"#)
            }
            _ => format!(
                r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke-linecap="round"{stroke}/>"#,
                self.a.0, self.a.1, self.b.0, self.b.1
            ),
        }
    }
}

/// How far `p` is from the segment `a`–`b`.
fn seg_dist(p: Pt, a: Pt, b: Pt) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = (dx * dx + dy * dy).max(1e-6);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0);
    (p.0 - (a.0 + t * dx)).hypot(p.1 - (a.1 + t * dy))
}

/// A polygon's edges in a grid of cells, each cell knowing the edges within `reach` px of
/// it: a pixel's distance to the outline looks at its cell's edges only.
struct Near {
    segs: Vec<(Pt, Pt)>,
    cells: Vec<Vec<u32>>,
    cols: u32,
    reach: f32,
}

const CELL: u32 = 16;

impl Near {
    fn new(pts: &[Pt], closed: bool, (gx, gy, w, h): (i32, i32, u32, u32), reach: f32) -> Near {
        let mut segs: Vec<(Pt, Pt)> = pts.windows(2).map(|w| (w[0], w[1])).collect();
        if closed && pts.len() > 2 {
            segs.push((pts[pts.len() - 1], pts[0]));
        }
        if segs.is_empty()
            && let Some(p) = pts.first()
        {
            segs.push((*p, *p));
        }
        let (cols, rows) = (w.div_ceil(CELL), h.div_ceil(CELL));
        let mut cells = vec![Vec::new(); (cols * rows) as usize];
        let cell_of = |v: f32, o: i32, n: u32| -> u32 {
            (((v - o as f32) / CELL as f32).floor().max(0.0) as u32).min(n - 1)
        };
        for (i, (a, b)) in segs.iter().enumerate() {
            let (c0, c1) = (
                cell_of(a.0.min(b.0) - reach, gx, cols),
                cell_of(a.0.max(b.0) + reach, gx, cols),
            );
            let (r0, r1) = (
                cell_of(a.1.min(b.1) - reach, gy, rows),
                cell_of(a.1.max(b.1) + reach, gy, rows),
            );
            for r in r0..=r1 {
                for c in c0..=c1 {
                    cells[(r * cols + c) as usize].push(i as u32);
                }
            }
        }
        Near {
            segs,
            cells,
            cols,
            reach,
        }
    }

    /// How far a pixel (`px`, `py` in the grid, centre `p`) is from the outline, or a
    /// little past `reach` when no edge is within it.
    fn dist(&self, px: u32, py: u32, p: Pt) -> f32 {
        let cell = &self.cells[((py / CELL) * self.cols + px / CELL) as usize];
        cell.iter()
            .map(|&i| {
                let (a, b) = self.segs[i as usize];
                seg_dist(p, a, b)
            })
            .fold(self.reach + 1.0, f32::min)
    }

    /// Where a row at `y` crosses the outline, left to right (even-odd: inside between
    /// the 1st and 2nd, 3rd and 4th…).
    fn crossings(&self, y: f32, out: &mut Vec<f32>) {
        out.clear();
        for (a, b) in &self.segs {
            if (a.1 <= y) != (b.1 <= y) {
                out.push(a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0));
            }
        }
        out.sort_by(f32::total_cmp);
    }
}

/// A new shape layer for a shape dragged out with the Shape tool (`kind` 0–3), in the
/// colour painted with: filled (a line: outlined) at the brush's size.
pub fn make(e: &mut Engine, s: &mut State, kind: usize, a: (f32, f32), b: (f32, f32)) -> u32 {
    let c = [s.colour[0], s.colour[1], s.colour[2]];
    let sh = ShapeSpec {
        kind,
        a,
        b,
        fill: (kind != 2).then_some(c),
        stroke: (kind == 2).then_some(c),
        width: s.brush_px().clamp(1.0, 400.0),
        sides: s.tooling.shape_sides.clamp(3, 64),
        ..Default::default()
    };
    add(e, s, &sh)
}

/// A new shape layer from the Pen's path: a closed path filled with the colour painted
/// with, an open one outlined at the brush's size. 0: too few points.
pub fn make_path(e: &mut Engine, s: &mut State, path: &PenPath) -> u32 {
    if path.anchors.len() < 2 {
        return 0;
    }
    let c = [s.colour[0], s.colour[1], s.colour[2]];
    let mut sh = ShapeSpec::from_path(path);
    sh.fill = sh.closed.then_some(c);
    sh.stroke = (!sh.closed).then_some(c);
    sh.width = s.brush_px().clamp(1.0, 400.0);
    add(e, s, &sh)
}

/// A new shape layer drawn from `sh`, picked and given its track.
fn add(e: &mut Engine, s: &mut State, sh: &ShapeSpec) -> u32 {
    let n = e.painter.layers().len() + 1;
    add_spec(e, s, sh, &format!("{} {n}", NAMES[sh.kind.min(PATH)]))
}

/// A new shape layer named `name` drawn from `sh` above the picked layer, picked and given
/// its track. 0: none made.
pub fn add_spec(e: &mut Engine, s: &mut State, sh: &ShapeSpec, name: &str) -> u32 {
    let Some((x, y, w, h, rgba)) = sh.pixels(e.painter.width(), e.painter.height()) else {
        return 0;
    };
    let id = e
        .painter
        .add_shape_layer(name, &sh.spec(), x, y, w, h, &rgba);
    if id != 0 {
        super::tools::colour::activate(e, s, id);
        super::frames::adopt(e, s, id);
    }
    id
}

/// The shape after the canvas changed as `p` plans: it stays on the drawing (stretched
/// with it when the drawing is).
pub fn moved(sh: &ShapeSpec, p: &super::canvas_size::Plan) -> ShapeSpec {
    let (kx, ky) = p.stretch();
    let (kx, ky) = (kx as f32, ky as f32);
    let at = |q: Pt| {
        let (x, y) = p.point(q.0 as f64, q.1 as f64);
        (x as f32, y as f32)
    };
    let _ = (kx, ky);
    let mut out = sh.clone();
    out.a = at(sh.a);
    out.b = at(sh.b);
    for an in &mut out.path {
        an.p = at(an.p);
        an.hin = at(an.hin);
        an.hout = at(an.hout);
    }
    let k = (kx * ky).sqrt();
    out.width = (sh.width * k).clamp(0.5, 400.0);
    out.radius *= k;
    out
}

/// Shape layer `id` drawn again as `sh` (one undo step). False if nothing changed.
pub fn redraw(e: &mut Engine, id: u32, sh: &ShapeSpec) -> bool {
    let (x, y, w, h, rgba) =
        sh.pixels(e.painter.width(), e.painter.height())
            .unwrap_or((0, 0, 0, 0, Vec::new()));
    e.painter.shape_preview(id, &sh.spec(), x, y, w, h, &rgba) && e.painter.shape_commit()
}

/// The shape layers that show, bottom first, as one SVG the canvas's size.
pub fn svg(e: &Engine) -> String {
    let (w, h) = (e.painter.width(), e.painter.height());
    let mut out = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#
    );
    out.push('\n');
    for l in e.painter.layers() {
        if !l.props.visible {
            continue;
        }
        if let Some(sh) = ShapeSpec::parse(&l.props.shape) {
            let op = if l.props.opacity < 1.0 {
                format!(r#" opacity="{}""#, l.props.opacity)
            } else {
                String::new()
            };
            out.push_str(&format!("  <g{op}>{}</g>\n", sh.svg()));
        }
    }
    out.push_str("</svg>\n");
    out
}

/// The shape window, each tick: the layer's shape read into it when it opens, the layer
/// redrawn as the settings change, kept when it closes (one undo step) or put back.
pub fn tick(e: &mut Engine, s: &mut State) {
    let w = &mut s.dialogs.shape;
    if w.open {
        let Some(spec) = e
            .painter
            .layers()
            .iter()
            .find(|l| l.id == w.layer)
            .map(|l| l.props.shape.clone())
            .filter(|sp| !sp.is_empty())
        else {
            w.open = false;
            return;
        };
        if !w.loaded {
            w.set = ShapeSpec::parse(&spec).unwrap_or_default();
            w.loaded = true;
            return;
        }
        let now = w.set.spec();
        if now != spec
            && let Some((x, y, pw, ph, rgba)) = w.set.pixels(e.painter.width(), e.painter.height())
        {
            e.painter.shape_preview(w.layer, &now, x, y, pw, ph, &rgba);
        }
        return;
    }
    if w.layer == 0 {
        return;
    }
    w.layer = 0;
    w.loaded = false;
    if std::mem::take(&mut w.cancelled) {
        e.painter.shape_cancel();
    } else {
        e.painter.shape_commit();
    }
    super::frames::sync(e, s);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(px: &(i32, i32, u32, u32, Vec<u8>), x: i32, y: i32) -> [u8; 4] {
        let (x0, y0, w, _, rgba) = px;
        let i = (((y - y0) as u32 * w + (x - x0) as u32) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    }

    #[test]
    fn shapes_go_through_their_description_and_draw_where_they_are() {
        let rect = ShapeSpec {
            kind: 0,
            a: (20.0, 20.0),
            b: (60.0, 40.0),
            fill: Some([1.0, 0.0, 0.0]),
            stroke: Some([0.0, 0.0, 1.0]),
            width: 4.0,
            radius: 6.0,
            ..Default::default()
        };
        assert_eq!(ShapeSpec::parse(&rect.spec()), Some(rect.clone()));
        let px = rect.pixels(100, 100).unwrap();
        assert_eq!(at(&px, 40, 30), [255, 0, 0, 255], "filled inside");
        assert_eq!(at(&px, 40, 20)[2], 255, "outlined on its edge");
        assert_eq!(at(&px, 40, 20)[3], 255);
        let plain = ShapeSpec {
            stroke: None,
            ..rect.clone()
        };
        let pp = plain.pixels(100, 100).unwrap();
        assert_eq!(at(&pp, 20, 20)[3], 0, "the rounded corner left out");
        assert_eq!(at(&pp, 30, 30)[3], 255);
        let el = ShapeSpec {
            kind: 1,
            stroke: None,
            ..rect.clone()
        };
        let px = el.pixels(100, 100).unwrap();
        assert_eq!(at(&px, 40, 30)[3], 255);
        assert_eq!(at(&px, 22, 22)[3], 0, "outside the ellipse");
        let line = ShapeSpec {
            kind: 2,
            fill: None,
            ..rect.clone()
        };
        let px = line.pixels(100, 100).unwrap();
        assert_eq!(at(&px, 40, 30)[3], 255, "on the line");
        assert_eq!(at(&px, 40, 20)[3], 0);
        // off the canvas: nothing
        let off = ShapeSpec {
            a: (200.0, 200.0),
            b: (300.0, 300.0),
            ..rect.clone()
        };
        assert!(off.pixels(100, 100).is_none());
        assert!(ShapeSpec::parse(r#"{"kind":"star"}"#).is_none());
        assert!(rect.svg().starts_with("<rect x=\"20\""));
        assert!(line.svg().contains("<line"));
    }

    #[test]
    fn polygons_and_paths_draw_and_go_through_their_description() {
        use crate::shell::engine::tools::pen::corner;
        let hex = ShapeSpec {
            kind: POLYGON,
            a: (10.0, 10.0),
            b: (90.0, 90.0),
            fill: Some([0.0, 1.0, 0.0]),
            sides: 6,
            ..Default::default()
        };
        assert_eq!(ShapeSpec::parse(&hex.spec()), Some(hex.clone()));
        let px = hex.pixels(100, 100).unwrap();
        assert_eq!(at(&px, 50, 50), [0, 255, 0, 255], "filled inside");
        assert_eq!(at(&px, 50, 11)[3], 255, "its top corner");
        assert_eq!(at(&px, 14, 12)[3], 0, "outside, by the box's corner");
        assert!(hex.svg().starts_with("<polygon points=\"50,10 "));
        // a closed path: a triangle with one side bent outwards
        let mut tri = PenPath {
            anchors: vec![
                corner((20.0, 80.0)),
                corner((50.0, 20.0)),
                corner((80.0, 80.0)),
            ],
            closed: true,
        };
        tri.anchors[2].hout = (80.0, 100.0);
        tri.anchors[0].hin = (20.0, 100.0);
        let mut sh = ShapeSpec::from_path(&tri);
        sh.fill = Some([1.0, 0.0, 0.0]);
        let back = ShapeSpec::parse(&sh.spec()).unwrap();
        assert_eq!(back, sh);
        let px = sh.pixels(100, 100).unwrap();
        assert_eq!(at(&px, 50, 60)[3], 255, "inside the triangle");
        assert_eq!(at(&px, 50, 88)[3], 255, "inside its bent side");
        assert_eq!(at(&px, 25, 30)[3], 0, "outside");
        assert!(sh.svg().contains(" Z\""));
        // open: outlined only, the same points
        let mut open = sh.clone();
        open.closed = false;
        open.fill = Some([1.0, 0.0, 0.0]);
        open.stroke = Some([0.0, 0.0, 1.0]);
        open.width = 4.0;
        let p2 = ShapeSpec::parse(&open.spec()).unwrap();
        assert_eq!(p2.fill, None, "an open path is never filled");
        let px = p2.pixels(100, 100).unwrap();
        assert_eq!(at(&px, 50, 60)[3], 0);
        assert_eq!(at(&px, 35, 50)[3], 255, "on its line");
        // resized: the points go with the box
        let mut big = sh.clone();
        big.set_box(big.a, (big.a.0 + (big.b.0 - big.a.0) / 2.0, big.b.1));
        assert_eq!(big.path[2].p.0, 50.0);
        assert_eq!(big.path[1].p.0, 35.0);
        // too few points, or broken: not a shape
        assert!(
            ShapeSpec::parse(
                r#"{"kind":"path","x0":0,"y0":0,"x1":1,"y1":1,"points":[[0,0,0,0,0,0]]}"#
            )
            .is_none()
        );
        assert!(
            ShapeSpec::parse(
                r#"{"kind":"path","x0":0,"y0":0,"x1":1,"y1":1,"points":[[0,0],[1,1]]}"#
            )
            .is_none()
        );
    }

    #[test]
    fn a_large_path_draws_fast_enough() {
        // a 2000 px wavy closed path: the grid keeps each pixel to its nearby edges
        let anchors: Vec<Anchor> = (0..400)
            .map(|i| {
                let t = i as f32 / 400.0 * std::f32::consts::TAU;
                let r = 900.0 + 60.0 * (t * 12.0).sin();
                crate::shell::engine::tools::pen::corner((
                    1000.0 + r * t.cos(),
                    1000.0 + r * t.sin(),
                ))
            })
            .collect();
        let mut sh = ShapeSpec::from_path(&PenPath {
            anchors,
            closed: true,
        });
        sh.fill = Some([1.0; 3]);
        sh.stroke = Some([0.0; 3]);
        let t = std::time::Instant::now();
        let px = sh.pixels(2000, 2000).unwrap();
        assert_eq!(at(&px, 1000, 1000)[3], 255);
        assert!(t.elapsed().as_secs_f32() < 3.0, "{:?}", t.elapsed());
    }
}
