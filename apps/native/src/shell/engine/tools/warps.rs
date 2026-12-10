//! The Transform tool's warps (S19-T01): a mesh warp (a grid from 2×2 to 10×10, Bézier
//! handles on every point), a puppet warp (pins; drag one and the rest bends as rigidly as
//! it can; each pin turned and given a depth) and a perspective warp (planes laid over the
//! picture, then pulled to a new perspective). The math is `brush::warp`'s; here, starting
//! one, dragging its points, and keeping it.
//!
//! A warp is shown live: one layer's lifted pixels are drawn by the GPU in the warp's fine
//! grid of pieces (`MoveShape::Grid`); picked layers (several) are drawn by the painter.
//! Done keeps every layer as one undo step; Cancel puts them back.

use brush::warp::{FINE, Grid, MESH_MAX, MESH_MIN, MeshWarp, PerspectiveWarp, Puppet};

use super::{Drag, Engine, HANDLE_REACH, Phase, State, geom, xf_begin, xf_commit};
use crate::shell::view::MoveShape;

/// The actions that start each, and the one the settings send when they change it.
pub const MESH: &str = "Transform: mesh warp";
pub const PUPPET: &str = "Transform: puppet warp";
pub const PERSPECTIVE: &str = "Transform: perspective warp";
pub const CHANGED: &str = "Warp: changed";
/// The puppet's picked pin taken away.
pub const REMOVE_PIN: &str = "Warp: remove pin";
/// A perspective warp's planes pulled (or laid out again).
pub const PULL: &str = "Warp: pull";
pub const LAY_OUT: &str = "Warp: lay out";

/// Which warp, with its own state.
#[derive(Debug, Clone, PartialEq)]
pub enum WarpKind {
    Mesh(MeshWarp),
    Puppet(Puppet),
    /// the planes, and whether they're being laid out (else pulled)
    Perspective(PerspectiveWarp, bool),
}

/// What a press took hold of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hold {
    /// a mesh point (index), or one of its handles (point, 0–3: left, right, up, down)
    Point(usize),
    Handle(usize, usize),
    /// a pin, from (where it was put, where the press was); turning it (its turn and the
    /// angle the press started at round it)
    Pin(usize, (f32, f32), (f32, f32)),
    Turn(usize, f32, f32),
    /// a plane's corner (plane, corner)
    Corner(usize, usize),
}

/// A warp being made.
#[derive(Debug, Clone, PartialEq)]
pub struct WarpEdit {
    pub kind: WarpKind,
    /// the fine grid it's drawn in now
    pub grid: Grid,
    /// a new number each time the grid changes (the GPU's pieces follow it)
    pub stamp: u32,
    /// the mesh point or pin picked
    pub sel: Option<usize>,
    pub hold: Option<Hold>,
    /// it's been changed (untouched, Done or another warp puts it back with no step)
    pub touched: bool,
    /// a mesh's bend before its grid was resized, finely (resizing again samples this,
    /// so going down and back up doesn't lose the shape); dropped when a point moves
    pub mesh_source: Option<Grid>,
}

impl WarpEdit {
    /// The fine grid for its state now.
    pub fn grid_now(&self) -> Grid {
        match &self.kind {
            WarpKind::Mesh(m) => m.grid(FINE),
            WarpKind::Puppet(p) => p.grid(),
            WarpKind::Perspective(p, _) => p.grid(FINE),
        }
    }

    /// The name shown on the pill.
    pub fn name(&self) -> &'static str {
        match self.kind {
            WarpKind::Mesh(_) => "Mesh warp",
            WarpKind::Puppet(_) => "Puppet warp",
            WarpKind::Perspective(..) => "Perspective warp",
        }
    }
}

/// Starts a warp (`name`: [`MESH`], [`PUPPET`] or [`PERSPECTIVE`]) on what Transform
/// lifts. A transform already moved or shaped is kept first, so the warp starts from the
/// paint as it is now.
pub fn start(e: &mut Engine, s: &mut State, name: &str) {
    // (a warp not changed yet: put back, no step)
    if s.tooling.warp.as_ref().is_some_and(|w| !w.touched) {
        super::xf_cancel(e, s);
    }
    // (a paste, or a transform already moved or shaped: kept first)
    if e.tools.pasting
        || s.tooling.transform.is_some_and(|b| {
            b.shape != MoveShape::Plain || b.m != geom::IDENTITY || s.tooling.warp.is_some()
        })
    {
        xf_commit(e, s);
    }
    s.tooling.warp = None;
    if !xf_begin(e, s) {
        return;
    }
    let Some(b) = s.tooling.transform else {
        return;
    };
    let rect = b.rect;
    if rect[2] - rect[0] < 2.0 || rect[3] - rect[1] < 2.0 {
        return;
    }
    let kind = match name {
        MESH => WarpKind::Mesh(MeshWarp::new(rect, 4, 4)),
        PUPPET => WarpKind::Puppet(Puppet::new(rect)),
        _ => WarpKind::Perspective(PerspectiveWarp::new(rect), true),
    };
    let mut w = WarpEdit {
        grid: Grid::even(rect, 1, 1),
        kind,
        stamp: 0,
        sel: None,
        hold: None,
        touched: false,
        mesh_source: None,
    };
    w.grid = w.grid_now();
    s.tooling.warp = Some(w);
    show(e, s);
}

/// Shows the warp as it is now: the GPU's pieces (one layer) or the painter's (several).
pub fn show(e: &mut Engine, s: &mut State) {
    let Some(w) = s.tooling.warp.as_mut() else {
        return;
    };
    w.grid = w.grid_now();
    w.stamp = w.stamp.wrapping_add(1);
    let stamp = w.stamp;
    if !s.tooling.transform_layers.is_empty() {
        let g = w.grid.clone();
        e.painter.set_nearest(s.pixel.on || s.tooling.xf_nearest);
        e.painter.transform_preview_grid(&g);
        e.painter.set_nearest(s.pixel.on);
        if let Some(b) = s.tooling.transform.as_mut() {
            b.shape = MoveShape::Grid(stamp);
        }
        return;
    }
    super::xf_set_shape(e, s, MoveShape::Grid(stamp));
}

/// Keeps the warp: every layer it carries drawn through its grid, one undo step.
pub fn commit(e: &mut Engine, s: &mut State) {
    // (unchanged: put back, no step)
    if s.tooling.warp.as_ref().is_some_and(|w| !w.touched) {
        super::xf_cancel(e, s);
        return;
    }
    let Some(w) = s.tooling.warp.take() else {
        return;
    };
    let g = w.grid;
    s.tooling.transform = None;
    e.painter.set_nearest(s.pixel.on || s.tooling.xf_nearest);
    let multi = !std::mem::take(&mut s.tooling.transform_layers).is_empty();
    if !multi {
        // (the GPU showed it: the painter draws it now)
        e.float = None;
    }
    if e.painter.transform_preview_grid(&g) {
        e.painter.transform_commit();
    } else {
        e.painter.transform_cancel();
    }
    e.painter.set_nearest(s.pixel.on);
    e.tools.drag = Drag::None;
    super::refresh_selection(e, s);
}

/// A press, drag or let-go on the canvas while warping (document point `at`).
pub fn pointer(e: &mut Engine, s: &mut State, phase: Phase, at: (f32, f32)) {
    let reach = HANDLE_REACH / s.view.zoom.max(1e-3);
    let alt = s.tooling.alt;
    let Some(w) = s.tooling.warp.as_mut() else {
        return;
    };
    let near = |q: (f32, f32)| (q.0 - at.0).hypot(q.1 - at.1);
    let nearest = |pts: &[(f32, f32)]| {
        (0..pts.len())
            .min_by(|a, b| near(pts[*a]).total_cmp(&near(pts[*b])))
            .filter(|k| near(pts[*k]) <= reach)
    };
    match phase {
        Phase::Down => {
            w.hold = match &mut w.kind {
                WarpKind::Mesh(m) => {
                    // the picked point's handles first, then any point
                    let handle = w.sel.and_then(|i| {
                        let p = m.points[i];
                        let ends: Vec<(f32, f32)> = m.handles[i]
                            .iter()
                            .map(|h| (p.0 + h.0, p.1 + h.1))
                            .collect();
                        nearest(&ends).map(|k| Hold::Handle(i, k))
                    });
                    handle.or_else(|| nearest(&m.points).map(Hold::Point))
                }
                WarpKind::Puppet(p) => {
                    let pins: Vec<(f32, f32)> = p.pins.iter().map(|q| q.at).collect();
                    match nearest(&pins) {
                        Some(i) if alt => {
                            let c = p.pins[i].at;
                            Some(Hold::Turn(
                                i,
                                p.pins[i].turn,
                                (at.1 - c.1).atan2(at.0 - c.0),
                            ))
                        }
                        Some(i) => Some(Hold::Pin(i, p.pins[i].at, at)),
                        // (an empty place on the picture: a new pin there; far off it, none)
                        None if p.near_mesh(at, reach) => {
                            let i = p.add_pin(at);
                            Some(Hold::Pin(i, p.pins[i].at, at))
                        }
                        None => None,
                    }
                }
                WarpKind::Perspective(p, laying) => {
                    let list = if *laying { &p.planes } else { &p.moved };
                    let corners: Vec<(usize, usize, (f32, f32))> = list
                        .iter()
                        .enumerate()
                        .flat_map(|(i, q)| q.iter().enumerate().map(move |(k, c)| (i, k, *c)))
                        .collect();
                    let pts: Vec<(f32, f32)> = corners.iter().map(|c| c.2).collect();
                    nearest(&pts).map(|j| Hold::Corner(corners[j].0, corners[j].1))
                }
            };
            w.sel = match w.hold {
                Some(
                    Hold::Point(i) | Hold::Handle(i, _) | Hold::Pin(i, ..) | Hold::Turn(i, ..),
                ) => Some(i),
                Some(Hold::Corner(..)) => w.sel,
                None => None,
            };
            if matches!(w.kind, WarpKind::Puppet(_)) {
                w.touched |= w.hold.is_some();
                show(e, s);
            }
        }
        Phase::Move | Phase::Up => {
            let Some(hold) = w.hold else {
                return;
            };
            w.touched = true;
            // (a mesh point or handle moved: the bend is the mesh's own again)
            if matches!(hold, Hold::Point(_) | Hold::Handle(..)) {
                w.mesh_source = None;
            }
            match (&mut w.kind, hold) {
                (WarpKind::Mesh(m), Hold::Point(i)) => m.points[i] = at,
                (WarpKind::Mesh(m), Hold::Handle(i, k)) => {
                    let p = m.points[i];
                    m.handles[i][k] = (at.0 - p.0, at.1 - p.1);
                }
                (WarpKind::Puppet(p), Hold::Pin(i, from, press)) => {
                    if let Some(q) = p.pins.get_mut(i) {
                        q.at = (from.0 + at.0 - press.0, from.1 + at.1 - press.1);
                    }
                    p.solve(if phase == Phase::Up { 8 } else { 3 });
                }
                (WarpKind::Puppet(p), Hold::Turn(i, turn0, a0)) => {
                    if let Some(q) = p.pins.get_mut(i) {
                        let c = q.at;
                        q.turn = turn0 + (at.1 - c.1).atan2(at.0 - c.0) - a0;
                    }
                    p.solve(if phase == Phase::Up { 8 } else { 3 });
                }
                (WarpKind::Perspective(p, laying), Hold::Corner(i, k)) => {
                    p.move_corner(*laying, i, k, at);
                }
                _ => {}
            }
            if phase == Phase::Up {
                w.hold = None;
            }
            show(e, s);
        }
    }
}

/// The warps' actions (the settings' changes, a pin taken away, starting one). Whether
/// `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    match name {
        MESH | PUPPET | PERSPECTIVE => start(e, s, name),
        CHANGED => {
            if let Some(w) = s.tooling.warp.as_mut() {
                w.touched = true;
                if let WarpKind::Puppet(p) = &mut w.kind {
                    p.solve(8);
                }
            }
            show(e, s);
        }
        PULL | LAY_OUT => {
            if let Some(w) = s.tooling.warp.as_mut()
                && let WarpKind::Perspective(_, laying) = &mut w.kind
            {
                *laying = name == LAY_OUT;
            }
            show(e, s);
        }
        REMOVE_PIN => {
            if let Some(w) = s.tooling.warp.as_mut()
                && let (WarpKind::Puppet(p), Some(i)) = (&mut w.kind, w.sel)
            {
                p.remove_pin(i);
                w.sel = None;
                p.solve(8);
            }
            show(e, s);
        }
        _ => return false,
    }
    true
}

/// The warp back to how it started (the same kind, nothing bent).
pub fn reset(e: &mut Engine, s: &mut State) {
    if let Some(w) = s.tooling.warp.as_mut() {
        w.kind = match &w.kind {
            WarpKind::Mesh(m) => WarpKind::Mesh(MeshWarp::new(m.rect, m.cols, m.rows)),
            WarpKind::Puppet(p) => WarpKind::Puppet(Puppet::new(p.rect)),
            WarpKind::Perspective(p, _) => {
                WarpKind::Perspective(PerspectiveWarp::new(p.rect), true)
            }
        };
        w.sel = None;
        w.hold = None;
    }
    show(e, s);
}

/// A mesh warp's grid made `cols`×`rows` (2–10 each), keeping its bend.
pub fn resize_mesh(w: &mut WarpEdit, cols: usize, rows: usize) {
    if let WarpKind::Mesh(m) = &mut w.kind {
        let (cols, rows) = (
            cols.clamp(MESH_MIN, MESH_MAX),
            rows.clamp(MESH_MIN, MESH_MAX),
        );
        if (cols, rows) != (m.cols, m.rows) {
            *m = m.resized(cols, rows);
            w.sel = None;
        }
    }
}

/// A perspective warp laid out as one plane or two (starting again).
pub fn set_planes(w: &mut WarpEdit, two: bool) {
    if let WarpKind::Perspective(p, laying) = &mut w.kind {
        let rect = p.rect;
        *p = if two {
            PerspectiveWarp::new(rect)
        } else {
            PerspectiveWarp::single(rect)
        };
        *laying = true;
    }
}
