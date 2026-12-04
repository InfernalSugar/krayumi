//! Shape layers in the app: a rectangle (corners rounded or not), an ellipse or a line,
//! kept editable with its fill and outline. The Shape tool makes one when "Shape layer" is
//! on; Layers menu → Change the shape… changes it (live, one undo step); its pixels are
//! drawn here, smooth-edged, from the shape's description (FORMAT.md, "Shape layers"); the
//! shape layers export as one SVG.

use serde_json::{Value, json};

use super::Engine;
use super::files::load::{colour_hex, hex_colour};
use crate::state::State;

/// What a shape is, as the window's tabs show them.
pub const KINDS: [&str; 3] = ["Rectangle", "Ellipse", "Line"];

/// A shape: its kind, the box it was dragged out as (a line: its ends), its fill and
/// outline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeSpec {
    /// 0 rectangle, 1 ellipse, 2 line ([`KINDS`])
    pub kind: usize,
    pub a: (f32, f32),
    pub b: (f32, f32),
    /// None: not filled (a line never is)
    pub fill: Option<[f32; 3]>,
    /// None: no outline
    pub stroke: Option<[f32; 3]>,
    /// the outline's width, px
    pub width: f32,
    /// a rectangle's corners' radius, px
    pub radius: f32,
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

impl ShapeSpec {
    /// The file's description.
    pub fn spec(&self) -> String {
        let kind = ["rectangle", "ellipse", "line"][self.kind.min(2)];
        json!({
            "kind": kind,
            "x0": self.a.0, "y0": self.a.1, "x1": self.b.0, "y1": self.b.1,
            "fill": self.fill.map(hex3),
            "stroke": self.stroke.map(hex3),
            "width": self.width,
            "radius": self.radius,
        })
        .to_string()
    }

    pub fn parse(spec: &str) -> Option<ShapeSpec> {
        let v: Value = serde_json::from_str(spec).ok()?;
        let kind = match v.get("kind")?.as_str()? {
            "rectangle" => 0,
            "ellipse" => 1,
            "line" => 2,
            _ => return None,
        };
        let num = |k: &str| {
            v.get(k)
                .and_then(Value::as_f64)
                .map(|n| n as f32)
                .filter(|n| n.is_finite())
        };
        let span = |n: f32| n.clamp(-1e5, 1e5);
        Some(ShapeSpec {
            kind,
            a: (span(num("x0")?), span(num("y0")?)),
            b: (span(num("x1")?), span(num("y1")?)),
            fill: if kind == 2 {
                None
            } else {
                colour_of(&v, "fill")
            },
            stroke: colour_of(&v, "stroke"),
            width: num("width").unwrap_or(4.0).clamp(0.5, 400.0),
            radius: num("radius").unwrap_or(0.0).clamp(0.0, 1e5),
        })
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
            _ => {
                let (ax, ay, bx, by) = (self.a.0, self.a.1, self.b.0, self.b.1);
                let (dx, dy) = (bx - ax, by - ay);
                let l2 = (dx * dx + dy * dy).max(1e-6);
                let t = (((x - ax) * dx + (y - ay) * dy) / l2).clamp(0.0, 1.0);
                (x - (ax + t * dx)).hypot(y - (ay + t * dy))
            }
        }
    }

    /// The shape's pixels: straight-alpha sRGB RGBA8 `w`×`h` from (`x`, `y`) on a
    /// `cw`×`ch` canvas (cut to it; None when nothing of it is on the canvas).
    pub fn pixels(&self, cw: u32, ch: u32) -> Option<(i32, i32, u32, u32, Vec<u8>)> {
        let pad = self.stroke.map_or(0.0, |_| self.width / 2.0) + 2.0;
        let (x0, y0, x1, y1) = self.bounds();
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
        for py in 0..h {
            for px in 0..w {
                let (x, y) = (
                    (gx0 + px as i32) as f32 + 0.5,
                    (gy0 + py as i32) as f32 + 0.5,
                );
                let d = self.edge(x, y);
                let line = self.kind == 2;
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
            Some(c) => format!(r#" stroke="{}" stroke-width="{}""#, hex3(c), self.width),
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
            _ => format!(
                r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke-linecap="round"{stroke}/>"#,
                self.a.0, self.a.1, self.b.0, self.b.1
            ),
        }
    }
}

/// A new shape layer for a shape dragged out with the Shape tool (`kind` 0–2), in the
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
        radius: 0.0,
    };
    let Some((x, y, w, h, rgba)) = sh.pixels(e.painter.width(), e.painter.height()) else {
        return 0;
    };
    let n = e.painter.layers().len() + 1;
    let id = e.painter.add_shape_layer(
        &format!("{} {n}", KINDS[kind]),
        &sh.spec(),
        x,
        y,
        w,
        h,
        &rgba,
    );
    if id != 0 {
        super::tools::colour::activate(e, s, id);
        super::frames::adopt(e, s, id);
    }
    id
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
        };
        assert_eq!(ShapeSpec::parse(&rect.spec()), Some(rect));
        let px = rect.pixels(100, 100).unwrap();
        assert_eq!(at(&px, 40, 30), [255, 0, 0, 255], "filled inside");
        assert_eq!(at(&px, 40, 20)[2], 255, "outlined on its edge");
        assert_eq!(at(&px, 40, 20)[3], 255);
        let plain = ShapeSpec {
            stroke: None,
            ..rect
        };
        let pp = plain.pixels(100, 100).unwrap();
        assert_eq!(at(&pp, 20, 20)[3], 0, "the rounded corner left out");
        assert_eq!(at(&pp, 30, 30)[3], 255);
        let el = ShapeSpec {
            kind: 1,
            stroke: None,
            ..rect
        };
        let px = el.pixels(100, 100).unwrap();
        assert_eq!(at(&px, 40, 30)[3], 255);
        assert_eq!(at(&px, 22, 22)[3], 0, "outside the ellipse");
        let line = ShapeSpec {
            kind: 2,
            fill: None,
            ..rect
        };
        let px = line.pixels(100, 100).unwrap();
        assert_eq!(at(&px, 40, 30)[3], 255, "on the line");
        assert_eq!(at(&px, 40, 20)[3], 0);
        // off the canvas: nothing
        let off = ShapeSpec {
            a: (200.0, 200.0),
            b: (300.0, 300.0),
            ..rect
        };
        assert!(off.pixels(100, 100).is_none());
        assert!(ShapeSpec::parse(r#"{"kind":"star"}"#).is_none());
        assert!(rect.svg().starts_with("<rect x=\"20\""));
        assert!(line.svg().contains("<line"));
    }
}
