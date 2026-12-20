//! How the document sits in the canvas card: zoom, pan, rotation and flip.
//!
//! A document point `d` shows at
//!   `card centre + pan + R(angle) · F · (d − doc centre) · zoom`
//! where F mirrors x when flipped. Screen positions are the interface's logical pixels;
//! document positions are the document's pixels.

use crate::shell::engine::tools::geom::H;
use krayumi_ui::ui::Rect;

/// The document's size when none is open (an HD cut).
pub const DOC_W: u32 = 1920;
pub const DOC_H: u32 = 1080;
pub const ZOOM_MIN: f32 = 0.02;
pub const ZOOM_MAX: f32 = 64.0;
/// Room left around the document when it's fitted to the card.
const FIT_MARGIN: f32 = 24.0;

// More room round a fitted document (logical px, left, top, right, bottom): the
// canvas-first interface's corners and the mode's strip stand over the canvas card's edges,
// so a fitted page sits in the room between them (none otherwise). Per thread: the shell's,
// set each pass.
thread_local! {
    static FIT_INSET: std::cell::Cell<[f32; 4]> = const { std::cell::Cell::new([0.0; 4]) };
}

/// Sets the room the corners take round a fitted page, each side (each pass, from the shell).
pub fn set_fit_inset(sides: [f32; 4]) {
    FIT_INSET.with(|c| c.set(sides.map(|v| v.max(0.0))));
}

fn fit_inset() -> [f32; 4] {
    FIT_INSET.with(|c| c.get())
}

/// The fitted room's width and height in `card`, and its centre's offset from the card's.
fn fit_room(card: Rect) -> (f32, f32, (f32, f32)) {
    let [l, t, r, b] = fit_inset();
    // (a window too small for the room: the plain card)
    let (l, t, r, b) = if card.w - l - r < 200.0 || card.h - t - b < 160.0 {
        (0.0, 0.0, 0.0, 0.0)
    } else {
        (l, t, r, b)
    };
    (
        (card.w - l - r - 2.0 * FIT_MARGIN).max(1.0),
        (card.h - t - b - 2.0 * FIT_MARGIN).max(1.0),
        ((l - r) / 2.0, (t - b) / 2.0),
    )
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub doc_w: u32,
    pub doc_h: u32,
    /// logical pixels per document pixel
    pub zoom: f32,
    /// radians, clockwise on screen
    pub angle: f32,
    pub flip: bool,
    /// the document centre's offset from the card's centre, logical pixels
    pub pan: (f32, f32),
    /// follows the card's size (until the view is zoomed, panned or turned by hand)
    pub fitted: bool,
    /// the zoom that shows the whole document (as the card last measured it)
    pub fit: f32,
    /// smooth zoom: the zoom it glides to, about this point (logical pixels)
    pub glide: Option<(f32, (f32, f32))>,
}

impl Default for View {
    fn default() -> View {
        View {
            doc_w: DOC_W,
            doc_h: DOC_H,
            zoom: 1.0,
            angle: 0.0,
            flip: false,
            pan: (0.0, 0.0),
            fitted: true,
            fit: 1.0,
            glide: None,
        }
    }
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

impl View {
    /// The zoom that shows the whole document in `card`.
    pub fn fit_zoom(&self, card: Rect) -> f32 {
        let (w, h, _) = fit_room(card);
        (w / self.doc_w as f32).min(h / self.doc_h as f32)
    }

    /// Back to the whole document, upright, unflipped, centred.
    pub fn reset(&mut self, card: Rect) {
        self.glide = None;
        self.zoom = self.fit_zoom(card);
        self.angle = 0.0;
        self.flip = false;
        self.pan = fit_room(card).2;
        self.fitted = true;
    }

    /// The part (`x`, `y`, `w`, `h`, document px) fitted to `card`, upright and unflipped.
    pub fn show_part(&mut self, card: Rect, x: f32, y: f32, w: f32, h: f32) {
        self.glide = None;
        let (fw, fh, off) = fit_room(card);
        self.zoom = (fw / w.max(1.0))
            .min(fh / h.max(1.0))
            .clamp(ZOOM_MIN, ZOOM_MAX);
        self.angle = 0.0;
        self.flip = false;
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        self.pan = (
            off.0 - (cx - self.doc_w as f32 / 2.0) * self.zoom,
            off.1 - (cy - self.doc_h as f32 / 2.0) * self.zoom,
        );
        self.fitted = false;
    }

    /// Keeps a fitted view fitted when the card changes size.
    pub fn follow(&mut self, card: Rect) {
        self.fit = self.fit_zoom(card);
        if self.fitted {
            self.zoom = self.fit_zoom(card);
            self.pan = fit_room(card).2;
        }
    }

    /// Smooth zoom: the zoom goes `factor` further (from where it's gliding to), about `at`;
    /// [`View::glide_step`] takes it there a little at a time.
    pub fn zoom_glide(&mut self, card: Rect, at: (f32, f32), factor: f32) {
        let from = self.glide.map_or(self.zoom, |g| g.0);
        let goal = (from * factor).clamp(ZOOM_MIN, ZOOM_MAX);
        self.glide = Some((goal, at));
        self.glide_step(card);
    }

    /// A step of a smooth zoom (a fifth of the way, as the current app's): whether there's
    /// more to come.
    pub fn glide_step(&mut self, card: Rect) -> bool {
        let Some((goal, at)) = self.glide else {
            return false;
        };
        let left = goal.ln() - self.zoom.ln();
        let done = left.abs() < 0.004;
        self.zoom_at(card, at, (if done { left } else { left * 0.2 }).exp());
        if done {
            self.glide = None;
        } else {
            // (zoom_at may stop at a limit: the goal goes with it)
            self.glide = Some((goal, at));
        }
        !done
    }

    fn rot(&self) -> (f32, f32) {
        (self.angle.cos(), self.angle.sin())
    }

    /// Where a document point shows (logical pixels).
    pub fn to_screen(&self, card: Rect, dx: f32, dy: f32) -> (f32, f32) {
        let (cx, cy) = centre(card);
        let mut vx = (dx - self.doc_w as f32 / 2.0) * self.zoom;
        let vy = (dy - self.doc_h as f32 / 2.0) * self.zoom;
        if self.flip {
            vx = -vx;
        }
        let (c, s) = self.rot();
        (
            cx + self.pan.0 + c * vx - s * vy,
            cy + self.pan.1 + s * vx + c * vy,
        )
    }

    /// The document point under a screen point (logical pixels).
    pub fn to_doc(&self, card: Rect, sx: f32, sy: f32) -> (f32, f32) {
        let (cx, cy) = centre(card);
        let (ox, oy) = (sx - cx - self.pan.0, sy - cy - self.pan.1);
        let (c, s) = self.rot();
        let mut vx = (c * ox + s * oy) / self.zoom;
        let vy = (-s * ox + c * oy) / self.zoom;
        if self.flip {
            vx = -vx;
        }
        (vx + self.doc_w as f32 / 2.0, vy + self.doc_h as f32 / 2.0)
    }

    /// The document's size on screen of one document pixel (for brush previews etc.).
    pub fn screen_len(&self, doc_len: f32) -> f32 {
        doc_len * self.zoom
    }

    /// Moves the view so document point `d` shows at screen point `at`.
    fn pin(&mut self, card: Rect, d: (f32, f32), at: (f32, f32)) {
        let now = self.to_screen(card, d.0, d.1);
        self.pan.0 += at.0 - now.0;
        self.pan.1 += at.1 - now.1;
    }

    /// Zooms by `factor`, keeping what's under `at` (logical pixels) in place.
    pub fn zoom_at(&mut self, card: Rect, at: (f32, f32), factor: f32) {
        let d = self.to_doc(card, at.0, at.1);
        self.zoom = (self.zoom * factor).clamp(ZOOM_MIN, ZOOM_MAX);
        self.pin(card, d, at);
        self.fitted = false;
    }

    /// Drag to zoom (#1112, as Photoshop's scrubby zoom): the zoom for a drag of (dx, dy)
    /// screen px from where it began at `from`: right or up zooms in, left or down out,
    /// doubling every 160 px.
    pub fn zoom_dragged(from: f32, dx: f32, dy: f32) -> f32 {
        (from * ((dx - dy) / 160.0).exp2()).clamp(ZOOM_MIN, ZOOM_MAX)
    }

    /// Sets the zoom (1.0 = 100 %), about the card's centre.
    pub fn set_zoom(&mut self, card: Rect, zoom: f32) {
        let c = centre(card);
        self.zoom_at(card, c, zoom / self.zoom);
    }

    /// Turns by `radians` about screen point `at`.
    pub fn rotate_about(&mut self, card: Rect, at: (f32, f32), radians: f32) {
        let d = self.to_doc(card, at.0, at.1);
        self.angle = (self.angle + radians).rem_euclid(std::f32::consts::TAU);
        self.pin(card, d, at);
        self.fitted = false;
    }

    /// Mirrors the view left to right about the card's centre.
    pub fn flip_view(&mut self, card: Rect) {
        let c = centre(card);
        let d = self.to_doc(card, c.0, c.1);
        self.flip = !self.flip;
        // a mirrored view turns the other way
        self.angle = (-self.angle).rem_euclid(std::f32::consts::TAU);
        self.pin(card, d, c);
    }

    /// Moves the view so document point `d` shows at the card's centre (the zoom, turn and
    /// flip kept): the navigator's click and drag.
    pub fn centre_on(&mut self, card: Rect, d: (f32, f32)) {
        self.glide = None;
        self.pin(card, d, centre(card));
        self.fitted = false;
    }

    /// Moves the view by (dx, dy) logical pixels.
    pub fn pan_by(&mut self, dx: f32, dy: f32) {
        self.pan.0 += dx;
        self.pan.1 += dy;
        self.fitted = false;
    }

    /// For the GPU: the frame pixel → document pixel map, as `[a, b, c, d, tx, ty]` with
    /// `doc = (a·x + b·y + tx, c·x + d·y + ty)`; `scale` is frame pixels per logical pixel.
    pub fn inverse_affine(&self, card: Rect, scale: f32) -> [f32; 6] {
        let (c, s) = self.rot();
        let k = 1.0 / (self.zoom * scale);
        let f = if self.flip { -1.0 } else { 1.0 };
        // logical offset o = p/scale − centre − pan; v = R⁻¹ o / zoom; v.x *= f
        let (a, b) = (f * c * k, f * s * k);
        let (cc, d) = (-s * k, c * k);
        let (cx, cy) = centre(card);
        let (ox, oy) = ((cx + self.pan.0) * scale, (cy + self.pan.1) * scale);
        let tx = self.doc_w as f32 / 2.0 - (a * ox + b * oy);
        let ty = self.doc_h as f32 / 2.0 - (cc * ox + d * oy);
        [a, b, cc, d, tx, ty]
    }
}

/// Pixels being moved (a transform's lifted pixels), as the view shows them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moving {
    /// where its top-left was lifted from, document pixels
    pub at: (f32, f32),
    pub w: u32,
    pub h: u32,
    /// document → document: `dest = (a·x + c·y + e, b·x + d·y + f)` as `[a, b, c, d, e, f]`
    pub m: [f32; 6],
    /// distorted or warped instead (then `m` isn't used)
    pub shape: MoveShape,
}

/// How lifted pixels are taken, beyond moving, scaling and turning them.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum MoveShape {
    #[default]
    Plain,
    /// the box's corners anywhere (top left, top right, bottom right, bottom left; document
    /// pixels): perspective, skew
    Distort([(f32, f32); 4]),
    /// a 4×4 grid of points (row by row, document pixels) bending the box smoothly
    Warp([(f32, f32); 16]),
    /// a mesh, puppet or perspective warp: its fine grid (`ToolsUi::warp`), changed each
    /// time this number does
    Grid(u32),
}

impl View {
    /// For the GPU: a distorted or warped move as pieces, each its rectangle on screen
    /// (inside `card`, frame pixels), frame pixel → its own pixel (projective), and its part
    /// of the moving pixels. Empty for a plain move.
    pub fn moving_pieces(
        &self,
        card: Rect,
        clip: Rect,
        mv: &Moving,
        grid: Option<&brush::warp::Grid>,
    ) -> Vec<([f32; 4], H, [f32; 4])> {
        use crate::shell::engine::tools::geom as g;
        let (w, h) = (mv.w as f32, mv.h as f32);
        // the moving pixels' own pixels, and where (document) each piece's corners land
        let cells: Vec<g::Cell> = match mv.shape {
            MoveShape::Plain => return Vec::new(),
            MoveShape::Distort(q) => vec![([0.0, 0.0, w, h], q)],
            MoveShape::Warp(ctrl) => g::warp_cells(
                [0.0, 0.0, w, h],
                &g::mesh_nodes(&ctrl, g::WARP_N),
                g::WARP_N,
            ),
            // (the grid's cells are in document pixels: the moving pixels' own from where
            // they were lifted; drawn back to front, the one in front last)
            MoveShape::Grid(_) => {
                let Some(gr) = grid else {
                    return Vec::new();
                };
                let mut order = gr.cells_in_order();
                order.reverse();
                order
                    .into_iter()
                    .map(|i| {
                        let (r, q) = gr.cell(i);
                        (
                            [
                                r[0] - mv.at.0,
                                r[1] - mv.at.1,
                                r[2] - mv.at.0,
                                r[3] - mv.at.1,
                            ],
                            q,
                        )
                    })
                    .collect()
            }
        };
        let [a, b, c, d, tx, ty] = self.inverse_affine(card, 1.0);
        // frame → document, and back
        let view = [a, b, tx, c, d, ty, 0.0, 0.0, 1.0];
        let Some(to_frame) = g::h_invert(view) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(cells.len());
        for (src, q) in cells {
            let piece = g::box_to_quad(src, q);
            let Some(back) = g::h_invert(piece) else {
                continue;
            };
            // its corners on screen: the rectangle drawn (inside the card)
            let pts: Vec<(f32, f32)> = q
                .iter()
                .filter_map(|p| g::h_apply(to_frame, p.0, p.1))
                .collect();
            if pts.len() < 4 {
                continue;
            }
            let x0 = pts.iter().map(|p| p.0).fold(f32::MAX, f32::min).floor() - 1.0;
            let y0 = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min).floor() - 1.0;
            let x1 = pts.iter().map(|p| p.0).fold(f32::MIN, f32::max).ceil() + 1.0;
            let y1 = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max).ceil() + 1.0;
            let (x0, y0) = (x0.max(clip.x), y0.max(clip.y));
            let (x1, y1) = (x1.min(clip.right()), y1.min(clip.bottom()));
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            out.push(([x0, y0, x1 - x0, y1 - y0], g::h_mul(back, view), src));
        }
        out
    }

    /// For the GPU: frame pixel → the moving pixels' own pixel (as [`View::inverse_affine`]);
    /// None when the move can't be undone (squashed flat).
    pub fn moving_affine(&self, card: Rect, scale: f32, mv: &Moving) -> Option<[f32; 6]> {
        let [va, vb, vc, vd, vtx, vty] = self.inverse_affine(card, scale);
        let [a, b, c, d, e, f] = mv.m;
        // m as x' = a·x + c·y + e, y' = b·x + d·y + f; its inverse
        let det = a * d - c * b;
        if det.abs() < 1e-8 {
            return None;
        }
        let (ia, ic, ib, id) = (d / det, -c / det, -b / det, a / det);
        let (ie, if_) = (-(ia * e + ic * f), -(ib * e + id * f));
        // source = inv(m) · (view⁻¹ · p) − at
        Some([
            ia * va + ic * vc,
            ia * vb + ic * vd,
            ib * va + id * vc,
            ib * vb + id * vd,
            ia * vtx + ic * vty + ie - mv.at.0,
            ib * vtx + id * vty + if_ - mv.at.1,
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1112: drag to zoom: right or up zooms in, left or down out, doubling every 160 px,
    /// and a drag back to where it began comes back to the zoom it started at.
    #[test]
    fn a_zoom_drag_goes_in_right_and_up_and_out_left_and_down() {
        let z = 1.0;
        assert!((View::zoom_dragged(z, 160.0, 0.0) - 2.0).abs() < 1e-4);
        assert!((View::zoom_dragged(z, 0.0, -160.0) - 2.0).abs() < 1e-4);
        assert!((View::zoom_dragged(z, -160.0, 0.0) - 0.5).abs() < 1e-4);
        assert!((View::zoom_dragged(z, 0.0, 160.0) - 0.5).abs() < 1e-4);
        assert_eq!(View::zoom_dragged(z, 0.0, 0.0), z);
        assert!(View::zoom_dragged(z, 1e6, 0.0) <= ZOOM_MAX);
    }

    const CARD: Rect = Rect {
        x: 100.0,
        y: 80.0,
        w: 1000.0,
        h: 600.0,
    };

    fn near(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-2 && (a.1 - b.1).abs() < 1e-2
    }

    fn views() -> Vec<View> {
        let mut v = View::default();
        v.reset(CARD);
        let mut out = vec![v];
        v.zoom_at(CARD, (300.0, 200.0), 3.0);
        out.push(v);
        v.rotate_about(CARD, (700.0, 400.0), 0.7);
        out.push(v);
        v.flip_view(CARD);
        out.push(v);
        v.pan_by(-40.0, 25.0);
        out.push(v);
        out
    }

    #[test]
    fn screen_and_document_are_inverses() {
        for v in views() {
            for d in [(0.0, 0.0), (1920.0, 1080.0), (333.0, 777.0)] {
                let s = v.to_screen(CARD, d.0, d.1);
                assert!(near(v.to_doc(CARD, s.0, s.1), d), "{v:?} {d:?}");
            }
        }
    }

    #[test]
    fn the_gpu_map_matches_to_doc() {
        for v in views() {
            for scale in [1.0, 1.5, 2.0] {
                let m = v.inverse_affine(CARD, scale);
                for p in [(150.0, 90.0), (640.0, 380.0), (1050.0, 650.0)] {
                    let (x, y) = (p.0 * scale, p.1 * scale);
                    let got = (m[0] * x + m[1] * y + m[4], m[2] * x + m[3] * y + m[5]);
                    assert!(near(got, v.to_doc(CARD, p.0, p.1)), "{v:?} {scale}");
                }
            }
        }
    }

    #[test]
    fn zoom_keeps_the_point_under_the_pointer() {
        let mut v = View::default();
        v.reset(CARD);
        let at = (321.0, 456.0);
        let before = v.to_doc(CARD, at.0, at.1);
        v.zoom_at(CARD, at, 4.0);
        assert!(near(v.to_doc(CARD, at.0, at.1), before));
        v.rotate_about(CARD, at, 1.1);
        assert!(near(v.to_doc(CARD, at.0, at.1), before));
        assert!(!v.fitted);
    }

    #[test]
    fn a_part_shown_fills_the_card_centred() {
        let card = Rect::new(0.0, 0.0, 1048.0, 548.0);
        let mut v = View {
            doc_w: 2000,
            doc_h: 1000,
            ..Default::default()
        };
        v.show_part(card, 1000.0, 0.0, 500.0, 250.0);
        assert!((v.zoom - 2.0).abs() < 1e-4);
        let (sx, sy) = v.to_screen(card, 1250.0, 125.0);
        assert!((sx - 524.0).abs() < 0.01 && (sy - 274.0).abs() < 0.01);
    }

    #[test]
    fn fitted_shows_the_whole_document_centred() {
        let mut v = View::default();
        v.reset(CARD);
        let tl = v.to_screen(CARD, 0.0, 0.0);
        let br = v.to_screen(CARD, 1920.0, 1080.0);
        assert!(tl.0 >= CARD.x && tl.1 >= CARD.y && br.0 <= CARD.right() && br.1 <= CARD.bottom());
        assert!(near(
            ((tl.0 + br.0) / 2.0, (tl.1 + br.1) / 2.0),
            (600.0, 380.0)
        ));
        // flipped, the left edge shows on the right
        v.flip_view(CARD);
        assert!(v.to_screen(CARD, 0.0, 540.0).0 > 600.0);
    }

    #[test]
    fn moving_pixels_follow_their_matrix_through_the_view() {
        let mut v = View::default();
        v.reset(CARD);
        v.rotate_about(CARD, (500.0, 300.0), 0.4);
        v.flip_view(CARD);
        // lifted from (100, 50), moved by (30, −20) and turned a little
        let (c, s) = (0.3f32.cos(), 0.3f32.sin());
        let mv = Moving {
            at: (100.0, 50.0),
            w: 200,
            h: 100,
            m: [c, s, -s, c, 30.0, -20.0],
            shape: MoveShape::Plain,
        };
        let scale = 1.5;
        let map = v.moving_affine(CARD, scale, &mv).unwrap();
        // the source pixel (120, 70) — local (20, 20) — lands at m·(120, 70) in the document
        let (sx, sy) = (120.0, 70.0);
        let dest = (c * sx - s * sy + 30.0, s * sx + c * sy - 20.0);
        let p = v.to_screen(CARD, dest.0, dest.1);
        let (x, y) = (p.0 * scale, p.1 * scale);
        let got = (
            map[0] * x + map[1] * y + map[4],
            map[2] * x + map[3] * y + map[5],
        );
        assert!(near(got, (20.0, 20.0)), "{got:?}");
    }

    /// A distort whose corners are where a plain move puts them shows the same pixels: the
    /// GPU's projective pieces agree with its plain map.
    #[test]
    fn a_distort_of_a_plain_move_is_the_plain_move() {
        let mut v = View {
            doc_w: 800,
            doc_h: 600,
            ..View::default()
        };
        let card = Rect::new(10.0, 20.0, 1000.0, 700.0);
        v.reset(card);
        let (c, s) = (0.3f32.cos(), 0.3f32.sin());
        let m = [c, s, -s, c, 30.0, -20.0];
        let plain = Moving {
            at: (100.0, 50.0),
            w: 200,
            h: 100,
            m,
            shape: MoveShape::Plain,
        };
        let ap = |x: f32, y: f32| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
        let q = [
            ap(100.0, 50.0),
            ap(300.0, 50.0),
            ap(300.0, 150.0),
            ap(100.0, 150.0),
        ];
        // (the pieces' own pixels are the moving pixels', from 0)
        let distorted = Moving {
            shape: MoveShape::Distort(q),
            ..plain
        };
        let map = v.moving_affine(card, 1.0, &plain).unwrap();
        let pieces = v.moving_pieces(card, card, &distorted, None);
        assert_eq!(pieces.len(), 1);
        let (rect, h, src) = pieces[0];
        assert_eq!(src, [0.0, 0.0, 200.0, 100.0]);
        let mut checked = 0;
        for (fx, fy) in [(0.3, 0.4), (0.5, 0.5), (0.7, 0.6), (0.45, 0.35)] {
            let (x, y) = (rect[0] + rect[2] * fx, rect[1] + rect[3] * fy);
            let a = (
                map[0] * x + map[1] * y + map[4],
                map[2] * x + map[3] * y + map[5],
            );
            let w = h[6] * x + h[7] * y + h[8];
            let b = (
                (h[0] * x + h[1] * y + h[2]) / w,
                (h[3] * x + h[4] * y + h[5]) / w,
            );
            assert!(
                (a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05,
                "{a:?} vs {b:?}"
            );
            checked += 1;
        }
        assert_eq!(checked, 4);
        // a warp of an even grid: 144 pieces, together the same picture
        let grid = crate::shell::engine::tools::geom::even_grid([100.0, 50.0, 300.0, 150.0], m);
        let warped = Moving {
            shape: MoveShape::Warp(grid),
            ..plain
        };
        assert_eq!(v.moving_pieces(card, card, &warped, None).len(), 144);
    }
}

/// How the canvas looks for checking light and dark, as the current app's view buttons:
/// grey, notan (just 2 or 3 flat tones) and squint (blurred); and how colour-blind eyes see
/// it (S14-T05). Only on screen: never the drawing, never an export, never an undo step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Look {
    pub grey: bool,
    /// 0 off, or 2 or 3 tones
    pub notan: u8,
    pub squint: bool,
    /// a colour-blindness preview (Normal: off)
    pub vision: colour::vision::Vision,
}

impl Look {
    /// The canvas quad's look: notan over grey (it's grey already), as the current app's.
    pub fn shader(&self) -> u8 {
        match self.notan {
            2 => 2,
            3 => 3,
            _ => u8::from(self.grey),
        }
    }

    /// Notan's next: off, 2 tones, 3 tones, off.
    pub fn next_notan(&mut self) {
        self.notan = match self.notan {
            0 => 2,
            2 => 3,
            _ => 0,
        };
    }
}

#[cfg(test)]
mod glide_tests {
    use super::*;

    #[test]
    fn smooth_zoom_glides_there_and_adds_up() {
        let card = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let mut v = View::default();
        v.reset(card);
        let z0 = v.zoom;
        v.zoom_glide(card, (500.0, 400.0), 2.0);
        assert!(v.zoom > z0 && v.zoom < z0 * 2.0, "a step of the way");
        // a second step before it's there: from where it's going
        v.zoom_glide(card, (500.0, 400.0), 2.0);
        let mut n = 0;
        while v.glide_step(card) {
            n += 1;
            assert!(n < 200, "it gets there");
        }
        assert!(
            (v.zoom - z0 * 4.0).abs() < z0 * 0.01,
            "{} vs {}",
            v.zoom,
            z0 * 4.0
        );
        // the limit: it stops there
        v.zoom_glide(card, (500.0, 400.0), 1e9);
        while v.glide_step(card) {}
        assert!((v.zoom - ZOOM_MAX).abs() < 1e-3);
        v.reset(card);
        assert!(v.glide.is_none());
        // the card's fitting zoom is kept (brush follows zoom measures from it)
        v.follow(card);
        assert_eq!(v.fit, v.fit_zoom(card));
    }
}

#[cfg(test)]
mod look_tests {
    use super::Look;

    #[test]
    fn notan_goes_round_and_wins_over_grey() {
        let mut l = Look {
            grey: true,
            ..Look::default()
        };
        assert_eq!(l.shader(), 1);
        l.next_notan();
        assert_eq!((l.notan, l.shader()), (2, 2));
        l.next_notan();
        assert_eq!((l.notan, l.shader()), (3, 3));
        l.next_notan();
        assert_eq!((l.notan, l.shader()), (0, 1));
        assert_eq!(Look::default().shader(), 0);
    }
}
