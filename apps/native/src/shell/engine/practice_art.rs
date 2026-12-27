//! The line drawing the cel-shading practice gives (S20-T05, #652): a character's head and
//! shoulders in clean, closed lines (face, hair, eyes, neck, top), made as strokes on a new
//! vector layer that fits the canvas, so Set up colour layers, Fill all regions, the shading
//! layers and Colour lines from flats all have something to work on. Undo takes the
//! strokes away, then the layer.

use krayumi_together::lines::LineStroke;

use super::Engine;
use super::tools::{colour, lines_tool};
use crate::state::State;

pub const OPEN: &str = "Practice: cel-shading drawing";
/// The layer it makes.
pub const NAME: &str = "Practice lines";
/// An inking pen whose width follows pressure (so Line correction and tapers work on it).
const PEN: &str = "pencilpilot-mapping-pen";

/// An ellipse (centre, radii), closed: it runs a little past where it began, so fills
/// never leak through its seam.
fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32, from: f32, to: f32, n: usize) -> Vec<(f32, f32)> {
    (0..=n)
        .map(|i| {
            let a = (from + (to - from) * i as f32 / n as f32).to_radians();
            (cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

/// The drawing's lines in a 0–1 square (y down).
pub fn shapes() -> Vec<Vec<(f32, f32)>> {
    let (hx, hy) = (0.5, 0.42);
    let mut out = Vec::new();
    // the face: the top of a circle, then the cheeks narrowing to a soft chin; it runs on
    // past where it began, so fills never leak through its seam
    let mut face = ellipse(hx, hy, 0.2, 0.2, 180.0, 360.0, 50);
    face.extend([
        (0.695, 0.48),
        (0.665, 0.545),
        (0.6, 0.6),
        (0.5, 0.64),
        (0.4, 0.6),
        (0.335, 0.545),
        (0.305, 0.48),
        (0.3, 0.42),
        (0.302, 0.39),
    ]);
    out.push(face);
    // the hair: from inside one cheek, down a side lock, up over the head and down the
    // other lock, ending inside the other cheek (the face's line closes it)
    let mut hair = vec![
        (0.322, 0.5),
        (0.31, 0.6),
        (0.285, 0.69),
        (0.255, 0.56),
        (0.245, 0.45),
    ];
    hair.extend(ellipse(hx, hy + 0.01, 0.26, 0.27, 175.0, 365.0, 60));
    hair.extend([
        (0.755, 0.45),
        (0.745, 0.56),
        (0.715, 0.69),
        (0.69, 0.6),
        (0.678, 0.5),
    ]);
    out.push(hair);
    // the fringe: a zigzag across the forehead, its ends past the face's line
    out.push(vec![
        (0.29, 0.40),
        (0.35, 0.33),
        (0.39, 0.41),
        (0.45, 0.31),
        (0.5, 0.42),
        (0.55, 0.31),
        (0.61, 0.41),
        (0.65, 0.33),
        (0.71, 0.40),
    ]);
    // the eyes: tall ovals, a pupil in each
    for x in [0.42, 0.58] {
        out.push(ellipse(x, 0.475, 0.04, 0.056, -90.0, 280.0, 40));
        out.push(ellipse(x, 0.47, 0.017, 0.027, -90.0, 280.0, 24));
    }
    // the mouth (a line: not a region)
    out.push(vec![(0.475, 0.575), (0.5, 0.585), (0.525, 0.575)]);
    // the neck: from inside the chin's line down into the top
    out.push(vec![(0.455, 0.6), (0.455, 0.715)]);
    out.push(vec![(0.545, 0.6), (0.545, 0.715)]);
    // the top: shoulders and collar, closed along the bottom (the last stretch runs back
    // up the first line, so it closes without a stray tail)
    out.push(vec![
        (0.22, 0.96),
        (0.26, 0.79),
        (0.36, 0.735),
        (0.44, 0.705),
        (0.5, 0.74),
        (0.56, 0.705),
        (0.64, 0.735),
        (0.74, 0.79),
        (0.78, 0.96),
        (0.22, 0.96),
        (0.2247, 0.94),
    ]);
    out
}

/// More points along a line (at most `step` apart), so the pen draws it smoothly.
fn dense(p: &[(f32, f32)], step: f32) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    for w in p.windows(2) {
        let (a, b) = (w[0], w[1]);
        let k = ((b.0 - a.0).hypot(b.1 - a.1) / step).ceil().max(1.0) as usize;
        for j in 0..k {
            let t = j as f32 / k as f32;
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
    }
    if let Some(l) = p.last() {
        out.push(*l);
    }
    out
}

/// The strokes for a `w` × `h` canvas: the drawing as big as fits, in the middle, lines
/// about 1/150 of its size wide, near black.
pub fn strokes(w: f32, h: f32) -> Vec<LineStroke> {
    let side = w.min(h) * 0.92;
    let (ox, oy) = ((w - side) / 2.0, (h - side) / 2.0);
    let px = (side / 150.0).clamp(2.0, 14.0);
    let natural = super::brushes::natural_radius(PEN).unwrap_or(0.0);
    let curve = super::line_weight::curve_of(PEN);
    let mid = 0.6;
    let at_mid = curve.as_ref().map_or(0.0, |c| c(mid));
    let scale = 2f32.powf((px / at_mid.exp() / 2.0).ln() - natural);
    shapes()
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let mut st = super::lines::new_stroke(
                format!("cel-practice-{i}"),
                PEN,
                [0x1c, 0x1a, 0x22],
                scale,
                1.0,
                px,
                i as u32 + 1,
            );
            let pts = dense(
                &line
                    .iter()
                    .map(|&(x, y)| (ox + x * side, oy + y * side))
                    .collect::<Vec<_>>(),
                2.0,
            );
            st.pts = pts
                .iter()
                .flat_map(|&(x, y)| [x, y, mid, 0.0, 0.0, 0.05])
                .collect();
            st
        })
        .collect()
}

/// A new vector layer with the drawing, picked: the start of the cel-shading practice.
pub fn open(e: &mut Engine, s: &mut State) {
    super::frames::catch_up(e, s);
    e.painter.flush();
    let layer = e.painter.add_line_layer(NAME);
    if layer == 0 {
        s.project.note = "There's no room for another layer.".into();
        return;
    }
    super::frames::sync(e, s);
    if e.painter.layer_drawing(layer) == 0 {
        e.apply(s, &crate::state::Action::NewDrawing);
        super::frames::sync(e, s);
    }
    let list = strokes(e.painter.width() as f32, e.painter.height() as f32);
    if !lines_tool::edit(e, layer, list) {
        s.project.note = "The practice drawing couldn't be drawn.".into();
        return;
    }
    colour::activate(e, s, layer);
    s.project.note = "Your drawing is on the layer Practice lines. Next: Fill tool › settings ⚙ › Set up colour layers.".into();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drawing_fits_the_canvas_and_its_shapes_close() {
        for (w, h) in [(1920.0, 1080.0), (400.0, 300.0), (800.0, 1200.0)] {
            let list = strokes(w, h);
            assert!(list.len() >= 9);
            for st in &list {
                for p in st.pts.chunks(6) {
                    assert!(p[0] >= 0.0 && p[0] <= w && p[1] >= 0.0 && p[1] <= h);
                }
            }
        }
        // the closed shapes end on (or past) where they began
        for (i, sh) in shapes().iter().enumerate() {
            if [0, 3, 4, 5, 6, 10].contains(&i) {
                let (a, b) = (sh[0], *sh.last().unwrap());
                let near = sh[1..sh.len() - 1]
                    .iter()
                    .any(|p| (p.0 - b.0).hypot(p.1 - b.1) < 0.03);
                assert!(
                    (a.0 - b.0).hypot(a.1 - b.1) < 0.03 || near,
                    "shape {i} closes"
                );
            }
        }
    }
}
