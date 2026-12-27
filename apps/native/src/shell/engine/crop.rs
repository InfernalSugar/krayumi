//! Crop on the canvas, and Flip canvas (S18-T44). Crop puts a frame over the drawing:
//! drag inside it to move it, its edges and corners to size it, the round handle above it
//! to turn it (15° steps pull it in); it snaps to the canvas's edges and middle. Its bar
//! (`overlay::crop_bar`) has the angle, the shape (free, the canvas's own, square, 4:3,
//! 16:9, 3:2), Resample (a pixel size for the new canvas, the drawing stretched to it)
//! and Crop / Cancel. Crop is one undo step: every drawing, mask, stroke, guide, camera,
//! text and shape goes through the same map (`canvas_size::apply`).
//! Flip canvas mirrors all of it the same way, left to right or top to bottom.

use brush::canvas_map::CanvasMap;

use super::Engine;
use super::canvas_size::{self, Plan};
use crate::state::State;

/// The crop frame: its middle and size (canvas px), how far it's turned (degrees), its
/// shape, and the new canvas's pixel size when resampling.
#[derive(Debug, Clone, PartialEq)]
pub struct CropFrame {
    pub c: (f32, f32),
    pub size: (f32, f32),
    pub angle: f32,
    /// [`ASPECTS`]' index
    pub aspect: usize,
    pub resample: Option<(u32, u32)>,
    pub drag: Option<CropDrag>,
    /// the bar's fields as typed: the angle, Resample's width and height
    pub typed: [String; 3],
}

/// What a drag on the frame does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CropDrag {
    Move {
        from: (f32, f32),
        c0: (f32, f32),
    },
    /// an edge or corner: which sides (−1, 0, +1 across and down)
    Side {
        sx: i8,
        sy: i8,
        c0: (f32, f32),
        size0: (f32, f32),
    },
    Turn {
        a0: f32,
        from: f32,
    },
}

/// The frame's shapes: (name, width ÷ height; 0 = free, −1 = the canvas's own).
pub const ASPECTS: [(&str, f32); 6] = [
    ("Free", 0.0),
    ("Canvas", -1.0),
    ("Square", 1.0),
    ("4:3", 4.0 / 3.0),
    ("16:9", 16.0 / 9.0),
    ("3:2", 1.5),
];

/// The actions.
pub const START: &str = "Crop…";
pub const APPLY: &str = "Crop: apply";
pub const CANCEL: &str = "Crop: cancel";
pub const FLIP_H: &str = "Flip canvas horizontally";
pub const FLIP_V: &str = "Flip canvas vertically";
/// the angle typed (degrees): this, then the number
pub const ANGLE: &str = "Crop: angle ";
/// the shape picked: this, then its index
pub const ASPECT: &str = "Crop: shape ";
/// Resample on (this, then "w h") or off (this alone)
pub const RESAMPLE: &str = "Crop: resample";

/// Snapping reach (screen px) and the angles that pull the frame in.
const SNAP_PX: f32 = 10.0;
const ANGLE_STEP: f32 = 15.0;
const ANGLE_PULL: f32 = 2.0;

impl CropFrame {
    /// The whole canvas, upright.
    pub fn whole(w: u32, h: u32) -> CropFrame {
        CropFrame {
            c: (w as f32 / 2.0, h as f32 / 2.0),
            size: (w as f32, h as f32),
            angle: 0.0,
            aspect: 0,
            resample: None,
            drag: None,
            typed: Default::default(),
        }
    }

    /// A canvas point in the frame's own axes (from its middle, unturned).
    pub fn local(&self, p: (f32, f32)) -> (f32, f32) {
        let (s, c) = (-self.angle).to_radians().sin_cos();
        let (dx, dy) = (p.0 - self.c.0, p.1 - self.c.1);
        (dx * c - dy * s, dx * s + dy * c)
    }

    /// A point in the frame's axes, on the canvas.
    pub fn world(&self, l: (f32, f32)) -> (f32, f32) {
        let (s, c) = self.angle.to_radians().sin_cos();
        (self.c.0 + l.0 * c - l.1 * s, self.c.1 + l.0 * s + l.1 * c)
    }

    /// The frame's corners on the canvas (top left, top right, bottom right, bottom left).
    pub fn corners(&self) -> [(f32, f32); 4] {
        let (hw, hh) = (self.size.0 / 2.0, self.size.1 / 2.0);
        [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)].map(|l| self.world(l))
    }

    /// Where the turn handle is (canvas px), `zoom` being the view's.
    pub fn turn_handle(&self, zoom: f32) -> (f32, f32) {
        self.world((0.0, -self.size.1 / 2.0 - 32.0 / zoom))
    }

    /// Width ÷ height the shape keeps (none: free).
    fn ratio(&self, canvas: (u32, u32)) -> Option<f32> {
        match ASPECTS.get(self.aspect).map(|a| a.1) {
            Some(r) if r > 0.0 => Some(r),
            Some(r) if r < 0.0 => Some(canvas.0 as f32 / canvas.1.max(1) as f32),
            _ => None,
        }
    }

    /// The frame kept to its shape (its height follows its width).
    pub fn keep_shape(&mut self, canvas: (u32, u32)) {
        if let Some(r) = self.ratio(canvas) {
            self.size.1 = (self.size.0 / r).max(1.0);
        }
    }

    /// The new canvas's size: the frame's, or Resample's.
    pub fn out_size(&self) -> (u32, u32) {
        self.resample.unwrap_or((
            self.size.0.round().max(1.0) as u32,
            self.size.1.round().max(1.0) as u32,
        ))
    }

    /// The plan that crops the canvas `from` to this frame.
    pub fn plan(&self, from: (u32, u32)) -> Plan {
        let to = self.out_size();
        Plan {
            from,
            to,
            scale: false,
            dx: 0,
            dy: 0,
            map: Some(CanvasMap::crop(
                (self.c.0 as f64, self.c.1 as f64),
                (self.size.0 as f64, self.size.1 as f64),
                (self.angle as f64).to_radians(),
                to,
            )),
        }
    }
}

/// The angle pulled to the nearest 15° step when it's within 2° of it.
pub fn pull_angle(a: f32) -> f32 {
    let near = (a / ANGLE_STEP).round() * ANGLE_STEP;
    if (a - near).abs() <= ANGLE_PULL {
        near
    } else {
        a
    }
}

/// A press, a drag and a let-go on the canvas while the frame's up (`at`: canvas px).
pub fn pointer(s: &mut State, phase: super::Phase, at: (f32, f32)) {
    let zoom = s.view.zoom.max(0.01);
    let canvas = (s.view.doc_w, s.view.doc_h);
    let tol = SNAP_PX / zoom;
    // (Shift: the turn in 15° steps, as every tool's)
    let shift = s.tooling.shift;
    let Some(fr) = s.tooling.crop.as_mut() else {
        return;
    };
    match phase {
        super::Phase::Down => {
            let th = fr.turn_handle(zoom);
            let l = fr.local(at);
            let (hw, hh) = (fr.size.0 / 2.0, fr.size.1 / 2.0);
            let side = |v: f32, half: f32| {
                if (v - half).abs() <= tol * 1.5 {
                    1
                } else if (v + half).abs() <= tol * 1.5 {
                    -1
                } else {
                    0
                }
            };
            let (sx, sy) = (side(l.0, hw), side(l.1, hh));
            let inside_x = l.0.abs() <= hw + tol * 1.5;
            let inside_y = l.1.abs() <= hh + tol * 1.5;
            fr.drag = if (at.0 - th.0).hypot(at.1 - th.1) <= tol * 2.0 {
                Some(CropDrag::Turn {
                    a0: fr.angle,
                    from: (at.1 - fr.c.1).atan2(at.0 - fr.c.0).to_degrees(),
                })
            } else if (sx != 0 || sy != 0) && inside_x && inside_y {
                Some(CropDrag::Side {
                    sx,
                    sy,
                    c0: fr.c,
                    size0: fr.size,
                })
            } else if l.0.abs() <= hw && l.1.abs() <= hh {
                Some(CropDrag::Move { from: at, c0: fr.c })
            } else {
                None
            };
        }
        super::Phase::Move => match fr.drag {
            Some(CropDrag::Move { from, c0 }) => {
                let mut c = (c0.0 + at.0 - from.0, c0.1 + at.1 - from.1);
                // the canvas's middle pulls it in
                let mid = (canvas.0 as f32 / 2.0, canvas.1 as f32 / 2.0);
                if (c.0 - mid.0).abs() <= tol {
                    c.0 = mid.0;
                }
                if (c.1 - mid.1).abs() <= tol {
                    c.1 = mid.1;
                }
                // upright: its edges onto the canvas's edges
                if fr.angle == 0.0 {
                    let (hw, hh) = (fr.size.0 / 2.0, fr.size.1 / 2.0);
                    for edge in [0.0, canvas.0 as f32] {
                        for k in [-hw, hw] {
                            if (c.0 + k - edge).abs() <= tol {
                                c.0 = edge - k;
                            }
                        }
                    }
                    for edge in [0.0, canvas.1 as f32] {
                        for k in [-hh, hh] {
                            if (c.1 + k - edge).abs() <= tol {
                                c.1 = edge - k;
                            }
                        }
                    }
                }
                fr.c = c;
            }
            Some(CropDrag::Side { sx, sy, c0, size0 }) => {
                // in the frame's axes, from where it was: the dragged sides move, the others stay
                let probe = CropFrame {
                    c: c0,
                    size: size0,
                    ..fr.clone()
                };
                let l = probe.local(at);
                let (hw, hh) = (size0.0 / 2.0, size0.1 / 2.0);
                let (mut x0, mut x1, mut y0, mut y1) = (-hw, hw, -hh, hh);
                if sx < 0 {
                    x0 = l.0.min(x1 - 1.0);
                } else if sx > 0 {
                    x1 = l.0.max(x0 + 1.0);
                }
                if sy < 0 {
                    y0 = l.1.min(y1 - 1.0);
                } else if sy > 0 {
                    y1 = l.1.max(y0 + 1.0);
                }
                // (upright: the canvas's edges pull the dragged sides in)
                if fr.angle == 0.0 {
                    let snap = |v: f32, lo: f32, hi: f32| {
                        if (v - lo).abs() <= tol {
                            lo
                        } else if (v - hi).abs() <= tol {
                            hi
                        } else {
                            v
                        }
                    };
                    let (lx, hx) = (-c0.0, canvas.0 as f32 - c0.0);
                    let (ly, hy) = (-c0.1, canvas.1 as f32 - c0.1);
                    if sx < 0 {
                        x0 = snap(x0, lx, hx);
                    } else if sx > 0 {
                        x1 = snap(x1, lx, hx);
                    }
                    if sy < 0 {
                        y0 = snap(y0, ly, hy);
                    } else if sy > 0 {
                        y1 = snap(y1, ly, hy);
                    }
                }
                let mut size = (x1 - x0, y1 - y0);
                // a shape: the side dragged decides, the other follows
                if let Some(r) = probe.ratio(canvas) {
                    if sx != 0 {
                        size.1 = size.0 / r;
                    } else {
                        size.0 = size.1 * r;
                    }
                    if sy < 0 {
                        y0 = y1 - size.1;
                    } else {
                        y1 = y0 + size.1;
                    }
                    if sx < 0 {
                        x0 = x1 - size.0;
                    } else {
                        x1 = x0 + size.0;
                    }
                }
                let mid = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
                fr.c = probe.world(mid);
                fr.size = (size.0.max(1.0), size.1.max(1.0));
                fr.resample = None;
            }
            Some(CropDrag::Turn { a0, from }) => {
                let now = (at.1 - fr.c.1).atan2(at.0 - fr.c.0).to_degrees();
                let a = (a0 + now - from + 180.0).rem_euclid(360.0) - 180.0;
                fr.angle = if shift {
                    let k = super::tools::SNAP_DEG;
                    ((a / k).round() * k + 180.0).rem_euclid(360.0) - 180.0
                } else {
                    pull_angle(a)
                };
            }
            None => {}
        },
        super::Phase::Up => fr.drag = None,
    }
}

/// The crop actions; whether `name` was one. How it went is the project's note.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let from = (e.painter.width(), e.painter.height());
    match name {
        START => {
            let mut fr = CropFrame::whole(from.0, from.1);
            fr.aspect = 0;
            s.tooling.crop = Some(fr);
            crate::shell::tour::did(s, "act:Crop…");
        }
        CANCEL => s.tooling.crop = None,
        APPLY => {
            let Some(fr) = s.tooling.crop.clone() else {
                return true;
            };
            let p = fr.plan(from);
            match canvas_size::apply(e, s, &p) {
                Ok(()) => {
                    s.tooling.crop = None;
                    let (w, h) = p.to;
                    s.project.note = format!("Cropped: {w} × {h}");
                }
                Err(why) => s.project.note = why,
            }
        }
        FLIP_H | FLIP_V => {
            let p = Plan {
                from,
                to: from,
                scale: false,
                dx: 0,
                dy: 0,
                map: Some(CanvasMap::flip(from.0, from.1, name == FLIP_H)),
            };
            match canvas_size::apply(e, s, &p) {
                Ok(()) => s.project.note = "Flipped".into(),
                Err(why) => s.project.note = why,
            }
        }
        n if n.starts_with(ANGLE) => {
            if let (Some(fr), Ok(a)) = (
                s.tooling.crop.as_mut(),
                n[ANGLE.len()..].trim().parse::<f32>(),
            ) && a.is_finite()
            {
                fr.angle = (a + 180.0).rem_euclid(360.0) - 180.0;
            }
        }
        n if n.starts_with(ASPECT) => {
            if let (Some(fr), Ok(i)) = (
                s.tooling.crop.as_mut(),
                n[ASPECT.len()..].trim().parse::<usize>(),
            ) && i < ASPECTS.len()
            {
                fr.aspect = i;
                fr.keep_shape(from);
            }
        }
        n if n.starts_with(RESAMPLE) => {
            if let Some(fr) = s.tooling.crop.as_mut() {
                let v: Vec<u32> = n[RESAMPLE.len()..]
                    .split_whitespace()
                    .filter_map(|x| x.parse().ok())
                    .collect();
                fr.resample = match v[..] {
                    [w, h] if w > 0 && h > 0 => {
                        let most = canvas_size::most();
                        Some((w.min(most), h.min(most)))
                    }
                    _ => None,
                };
            }
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::Phase;

    #[test]
    fn the_frame_moves_sizes_turns_and_snaps() {
        let mut s = State::demo();
        s.view.doc_w = 400;
        s.view.doc_h = 300;
        s.view.zoom = 1.0;
        s.tooling.crop = Some(CropFrame::whole(400, 300));
        // the right edge dragged in: narrower, the left edge where it was
        pointer(&mut s, Phase::Down, (400.0, 150.0));
        pointer(&mut s, Phase::Move, (300.0, 150.0));
        pointer(&mut s, Phase::Up, (300.0, 150.0));
        let f = s.tooling.crop.clone().unwrap();
        assert!(
            (f.size.0 - 300.0).abs() < 0.01 && (f.c.0 - 150.0).abs() < 0.01,
            "{f:?}"
        );
        // moved near the middle: pulled onto it
        pointer(&mut s, Phase::Down, (150.0, 150.0));
        pointer(&mut s, Phase::Move, (197.0, 154.0));
        let f = s.tooling.crop.clone().unwrap();
        assert_eq!(f.c, (200.0, 150.0), "the canvas's middle");
        pointer(&mut s, Phase::Up, (197.0, 154.0));
        // turned: by the handle above it; 14° is pulled to 15°
        let th = f.turn_handle(1.0);
        pointer(&mut s, Phase::Down, th);
        let r = (th.1 - f.c.1).hypot(th.0 - f.c.0);
        let a = (-90f32 + 14.0).to_radians();
        pointer(
            &mut s,
            Phase::Move,
            (f.c.0 + r * a.cos(), f.c.1 + r * a.sin()),
        );
        assert_eq!(s.tooling.crop.as_ref().unwrap().angle, 15.0);
        pointer(&mut s, Phase::Up, (0.0, 0.0));
        assert_eq!(pull_angle(5.0), 5.0, "not near a step: as it is");
    }

    #[test]
    fn a_turned_crop_and_flip_are_one_step_each() {
        let mut s = State::demo();
        let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
        e.tick(&mut s, std::time::Instant::now());
        let (w, h) = (e.painter.width(), e.painter.height());
        let steps = e.painter.history_steps().0.len();
        assert!(apply(&mut e, &mut s, START));
        {
            let fr = s.tooling.crop.as_mut().unwrap();
            fr.size = (w as f32 / 2.0, h as f32 / 2.0);
            fr.angle = 5.0;
        }
        assert!(apply(&mut e, &mut s, APPLY), "{}", s.project.note);
        assert!(s.tooling.crop.is_none(), "{}", s.project.note);
        assert_eq!(
            (e.painter.width(), e.painter.height()),
            (
                (w as f32 / 2.0).round() as u32,
                (h as f32 / 2.0).round() as u32
            )
        );
        assert_eq!(e.painter.history_steps().0.len(), steps + 1, "one step");
        assert!(e.painter.undo());
        assert_eq!((e.painter.width(), e.painter.height()), (w, h));
        // flip: the same size, one step
        assert!(apply(&mut e, &mut s, FLIP_H));
        assert_eq!((e.painter.width(), e.painter.height()), (w, h));
        assert_eq!(e.painter.history_steps().0.len(), steps + 1);
    }
}
