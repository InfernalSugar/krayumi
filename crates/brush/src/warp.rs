//! Warps that bend paint through a fine grid of points (S19-T01): a mesh warp with a grid
//! you choose (2×2 to 10×10) and Bézier handles on every point, a perspective warp (planes
//! drawn over the picture, then pulled to a new perspective), and a puppet warp (pins on the
//! picture; dragging one bends the rest as rigidly as it can, as-rigid-as-possible on a
//! triangle mesh, each pin with a turn and a depth).
//!
//! Each gives a [`Grid`]: a box cut into `cols`×`rows` cells and where every cell corner
//! lands. The painter draws a grid with a projective map per cell
//! ([`crate::Painter::transform_preview_grid`]); the app's GPU preview draws the same cells.

/// A point (canvas pixels).
pub type P = (f32, f32);

/// A box cut into cells, and where each cell corner lands.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    /// the box (x0, y0, x1, y1)
    pub rect: [f32; 4],
    pub cols: usize,
    pub rows: usize,
    /// (cols + 1) × (rows + 1), row by row
    pub nodes: Vec<P>,
    /// the cells in the order they're drawn, the one in front first (None: row by row)
    pub order: Option<Vec<usize>>,
}

impl Grid {
    /// The box, unbent, in `cols`×`rows` cells.
    pub fn even(rect: [f32; 4], cols: usize, rows: usize) -> Grid {
        let (cols, rows) = (cols.max(1), rows.max(1));
        let mut nodes = Vec::with_capacity((cols + 1) * (rows + 1));
        for r in 0..=rows {
            for c in 0..=cols {
                nodes.push(at_in(rect, c as f32 / cols as f32, r as f32 / rows as f32));
            }
        }
        Grid {
            rect,
            cols,
            rows,
            nodes,
            order: None,
        }
    }

    /// Cell `i`'s part of the box (x0, y0, x1, y1) and where its corners land (top left,
    /// top right, bottom right, bottom left).
    pub fn cell(&self, i: usize) -> ([f32; 4], [P; 4]) {
        let (c, r) = (i % self.cols, i / self.cols);
        let [x0, y0, x1, y1] = self.rect;
        let (cw, ch) = ((x1 - x0) / self.cols as f32, (y1 - y0) / self.rows as f32);
        let n = |c: usize, r: usize| self.nodes[r * (self.cols + 1) + c];
        (
            [
                x0 + c as f32 * cw,
                y0 + r as f32 * ch,
                x0 + (c + 1) as f32 * cw,
                y0 + (r + 1) as f32 * ch,
            ],
            [n(c, r), n(c + 1, r), n(c + 1, r + 1), n(c, r + 1)],
        )
    }

    /// The cells in the order they're drawn (the one in front first).
    pub fn cells_in_order(&self) -> Vec<usize> {
        self.order
            .clone()
            .unwrap_or_else(|| (0..self.cols * self.rows).collect())
    }
}

fn at_in(rect: [f32; 4], u: f32, v: f32) -> P {
    (
        rect[0] + (rect[2] - rect[0]) * u,
        rect[1] + (rect[3] - rect[1]) * v,
    )
}

/// How many fine cells a warp is drawn with across its longest side.
pub const FINE: usize = 48;

// ---- the mesh warp

/// A mesh warp: a `cols`×`rows` grid of points over the box, each with four Bézier handles
/// (offsets from it: left, right, up, down) shaping the edges between points.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshWarp {
    pub rect: [f32; 4],
    pub cols: usize,
    pub rows: usize,
    /// (cols + 1) × (rows + 1), row by row
    pub points: Vec<P>,
    /// each point's handles: left, right, up, down (offsets)
    pub handles: Vec<[P; 4]>,
}

/// The sizes a mesh warp's grid can be.
pub const MESH_MIN: usize = 2;
pub const MESH_MAX: usize = 10;

impl MeshWarp {
    /// An even `cols`×`rows` grid over `rect` (it bends nothing), each handle a third of
    /// the way to the next point.
    pub fn new(rect: [f32; 4], cols: usize, rows: usize) -> MeshWarp {
        let cols = cols.clamp(MESH_MIN, MESH_MAX);
        let rows = rows.clamp(MESH_MIN, MESH_MAX);
        let g = Grid::even(rect, cols, rows);
        let (hx, hy) = (
            (rect[2] - rect[0]) / cols as f32 / 3.0,
            (rect[3] - rect[1]) / rows as f32 / 3.0,
        );
        MeshWarp {
            rect,
            cols,
            rows,
            points: g.nodes,
            handles: vec![[(-hx, 0.0), (hx, 0.0), (0.0, -hy), (0.0, hy)]; (cols + 1) * (rows + 1)],
        }
    }

    /// The same bend on a grid of another size (each new point where the old warp puts it;
    /// handles a third of the way to the next point).
    pub fn resized(&self, cols: usize, rows: usize) -> MeshWarp {
        MeshWarp::from_grid(&self.grid(FINE), cols, rows)
    }

    /// A `cols`×`rows` mesh following a fine grid's bend (each point where the grid puts
    /// it; handles a third of the way to the next point).
    pub fn from_grid(g: &Grid, cols: usize, rows: usize) -> MeshWarp {
        let mut m = MeshWarp::new(g.rect, cols, rows);
        for r in 0..=m.rows {
            for c in 0..=m.cols {
                let (u, v) = (c as f32 / m.cols as f32, r as f32 / m.rows as f32);
                m.points[r * (m.cols + 1) + c] = grid_at(g, u, v);
            }
        }
        // (handles along the new edges)
        for r in 0..=m.rows {
            for c in 0..=m.cols {
                let i = r * (m.cols + 1) + c;
                let p = m.points[i];
                let to = |k: Option<usize>, h: P| {
                    k.map_or(h, |k| {
                        let q = m.points[k];
                        ((q.0 - p.0) / 3.0, (q.1 - p.1) / 3.0)
                    })
                };
                let left = (c > 0).then(|| i - 1);
                let right = (c < m.cols).then(|| i + 1);
                let up = (r > 0).then(|| i - (m.cols + 1));
                let down = (r < m.rows).then(|| i + m.cols + 1);
                let h = m.handles[i];
                m.handles[i] = [
                    to(left, h[0]),
                    to(right, h[1]),
                    to(up, h[2]),
                    to(down, h[3]),
                ];
            }
        }
        m
    }

    fn point(&self, c: usize, r: usize) -> P {
        self.points[r * (self.cols + 1) + c]
    }

    fn handle(&self, c: usize, r: usize, k: usize) -> P {
        let p = self.point(c, r);
        let h = self.handles[r * (self.cols + 1) + c][k];
        (p.0 + h.0, p.1 + h.1)
    }

    /// Cell (c, r)'s 16 Bézier control points, row by row: its corners, the handles along
    /// its edges, and inside points that keep the corners' handles' shape (a tensor patch
    /// that's the plain box for an even grid).
    fn patch(&self, c: usize, r: usize) -> [P; 16] {
        let (p00, p30, p03, p33) = (
            self.point(c, r),
            self.point(c + 1, r),
            self.point(c, r + 1),
            self.point(c + 1, r + 1),
        );
        // edges: top (right of p00, left of p30), bottom, left (down of p00, up of p03), right
        let p10 = self.handle(c, r, 1);
        let p20 = self.handle(c + 1, r, 0);
        let p13 = self.handle(c, r + 1, 1);
        let p23 = self.handle(c + 1, r + 1, 0);
        let p01 = self.handle(c, r, 3);
        let p02 = self.handle(c, r + 1, 2);
        let p31 = self.handle(c + 1, r, 3);
        let p32 = self.handle(c + 1, r + 1, 2);
        let add = |a: P, b: P, o: P| (a.0 + b.0 - o.0, a.1 + b.1 - o.1);
        let p11 = add(p10, p01, p00);
        let p21 = add(p20, p31, p30);
        let p12 = add(p13, p02, p03);
        let p22 = add(p23, p32, p33);
        [
            p00, p10, p20, p30, //
            p01, p11, p21, p31, //
            p02, p12, p22, p32, //
            p03, p13, p23, p33,
        ]
    }

    /// The warp as a fine grid (about `fine` cells across its longest side).
    pub fn grid(&self, fine: usize) -> Grid {
        let sub_c = (fine / self.cols).max(2);
        let sub_r = (fine / self.rows).max(2);
        let (cols, rows) = (self.cols * sub_c, self.rows * sub_r);
        let mut nodes = Vec::with_capacity((cols + 1) * (rows + 1));
        for gr in 0..=rows {
            let (r, v) = split(gr, sub_r, self.rows);
            for gc in 0..=cols {
                let (c, u) = split(gc, sub_c, self.cols);
                nodes.push(bezier_patch(&self.patch(c, r), u, v));
            }
        }
        Grid {
            rect: self.rect,
            cols,
            rows,
            nodes,
            order: None,
        }
    }
}

/// Fine line `g` of `n` cells of `sub` each: the cell it's in and how far across (0–1).
fn split(g: usize, sub: usize, n: usize) -> (usize, f32) {
    let c = (g / sub).min(n - 1);
    (c, (g - c * sub) as f32 / sub as f32)
}

/// A bicubic Bézier patch's point at (u, v) for its 16 control points, row by row.
pub fn bezier_patch(ctrl: &[P; 16], u: f32, v: f32) -> P {
    let bern = |t: f32| {
        let s = 1.0 - t;
        [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t]
    };
    let (bu, bv) = (bern(u), bern(v));
    let (mut x, mut y) = (0.0, 0.0);
    for r in 0..4 {
        for c in 0..4 {
            let k = bv[r] * bu[c];
            x += ctrl[r * 4 + c].0 * k;
            y += ctrl[r * 4 + c].1 * k;
        }
    }
    (x, y)
}

/// Where a grid puts the box's point (u, v) ∈ 0–1 (bilinear in its cell).
fn grid_at(g: &Grid, u: f32, v: f32) -> P {
    let fc = (u * g.cols as f32).clamp(0.0, g.cols as f32);
    let fr = (v * g.rows as f32).clamp(0.0, g.rows as f32);
    let (c, r) = ((fc as usize).min(g.cols - 1), (fr as usize).min(g.rows - 1));
    let (s, t) = (fc - c as f32, fr - r as f32);
    let n = |c: usize, r: usize| g.nodes[r * (g.cols + 1) + c];
    let (a, b, cc, d) = (n(c, r), n(c + 1, r), n(c + 1, r + 1), n(c, r + 1));
    let top = (a.0 + (b.0 - a.0) * s, a.1 + (b.1 - a.1) * s);
    let bot = (d.0 + (cc.0 - d.0) * s, d.1 + (cc.1 - d.1) * s);
    (top.0 + (bot.0 - top.0) * t, top.1 + (bot.1 - top.1) * t)
}

// ---- the perspective warp

/// The projective map taking quad `a`'s corners to quad `b`'s (row-major 3×3), if both are
/// proper quads.
pub fn quad_to_quad(a: &[P; 4], b: &[P; 4]) -> Option<[f32; 9]> {
    let ha = square_to_quad(a)?;
    let hb = square_to_quad(b)?;
    Some(mul(hb, invert(ha)?))
}

/// The unit square's corners (0,0) (1,0) (1,1) (0,1) to `q`'s.
fn square_to_quad(q: &[P; 4]) -> Option<[f32; 9]> {
    let [(x0, y0), (x1, y1), (x2, y2), (x3, y3)] = q.map(|p| (p.0 as f64, p.1 as f64));
    let (dx1, dy1) = (x1 - x2, y1 - y2);
    let (dx2, dy2) = (x3 - x2, y3 - y2);
    let (sx, sy) = (x0 - x1 + x2 - x3, y0 - y1 + y2 - y3);
    let det = dx1 * dy2 - dx2 * dy1;
    if det.abs() < 1e-12 {
        return None;
    }
    let g = (sx * dy2 - dx2 * sy) / det;
    let h = (dx1 * sy - sx * dy1) / det;
    let m = [
        x1 - x0 + g * x1,
        x3 - x0 + h * x3,
        x0,
        y1 - y0 + g * y1,
        y3 - y0 + h * y3,
        y0,
        g,
        h,
        1.0,
    ];
    Some(m.map(|v| v as f32))
}

fn mul(a: [f32; 9], b: [f32; 9]) -> [f32; 9] {
    let mut o = [0.0; 9];
    for r in 0..3 {
        for c in 0..3 {
            o[r * 3 + c] = (0..3).map(|k| a[r * 3 + k] * b[k * 3 + c]).sum();
        }
    }
    o
}

fn invert(m: [f32; 9]) -> Option<[f32; 9]> {
    let m: [f64; 9] = m.map(f64::from);
    let det = m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6])
        + m[2] * (m[3] * m[7] - m[4] * m[6]);
    if det.abs() < 1e-12 {
        return None;
    }
    let i = [
        m[4] * m[8] - m[5] * m[7],
        m[2] * m[7] - m[1] * m[8],
        m[1] * m[5] - m[2] * m[4],
        m[5] * m[6] - m[3] * m[8],
        m[0] * m[8] - m[2] * m[6],
        m[2] * m[3] - m[0] * m[5],
        m[3] * m[7] - m[4] * m[6],
        m[1] * m[6] - m[0] * m[7],
        m[0] * m[4] - m[1] * m[3],
    ];
    Some(i.map(|v| (v / det) as f32))
}

/// A point through a projective map (None: behind the camera).
pub fn h_apply(m: &[f32; 9], x: f32, y: f32) -> Option<P> {
    let w = m[6] * x + m[7] * y + m[8];
    if w.abs() < 1e-8 {
        return None;
    }
    Some((
        (m[0] * x + m[1] * y + m[2]) / w,
        (m[3] * x + m[4] * y + m[5]) / w,
    ))
}

/// Whether `p` is inside quad `q` (corners in order, either way round).
pub fn in_quad(q: &[P; 4], p: P) -> bool {
    let side = |a: P, b: P| (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
    let s: Vec<f32> = (0..4).map(|k| side(q[k], q[(k + 1) % 4])).collect();
    s.iter().all(|v| *v >= -1e-3) || s.iter().all(|v| *v <= 1e-3)
}

/// How far `p` is outside quad `q` (0 inside): to its nearest edge.
fn outside(q: &[P; 4], p: P) -> f32 {
    if in_quad(q, p) {
        return 0.0;
    }
    (0..4)
        .map(|k| {
            let (a, b) = (q[k], q[(k + 1) % 4]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-6))
                .clamp(0.0, 1.0);
            (p.0 - a.0 - dx * t).hypot(p.1 - a.1 - dy * t)
        })
        .fold(f32::MAX, f32::min)
}

/// The point of quad `q` (its edges or inside) nearest `p`.
fn nearest_on(q: &[P; 4], p: P) -> P {
    if in_quad(q, p) {
        return p;
    }
    (0..4)
        .map(|k| {
            let (a, b) = (q[k], q[(k + 1) % 4]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-6))
                .clamp(0.0, 1.0);
            (a.0 + dx * t, a.1 + dy * t)
        })
        .min_by(|a, b| {
            (a.0 - p.0)
                .hypot(a.1 - p.1)
                .total_cmp(&(b.0 - p.0).hypot(b.1 - p.1))
        })
        .unwrap_or(p)
}

/// Whether a quad is usable: its corners go round one way, none folded through.
pub fn proper_quad(q: &[P; 4]) -> bool {
    let cross = |k: usize| {
        let (a, b, c) = (q[k], q[(k + 1) % 4], q[(k + 2) % 4]);
        (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0)
    };
    let s: Vec<f32> = (0..4).map(cross).collect();
    s.iter().all(|v| *v > 1e-3) || s.iter().all(|v| *v < -1e-3)
}

/// A perspective warp: planes (quads) laid over the picture, and where each is pulled to.
/// Corners the planes share move together.
#[derive(Debug, Clone, PartialEq)]
pub struct PerspectiveWarp {
    pub rect: [f32; 4],
    /// the planes as laid out (top left, top right, bottom right, bottom left)
    pub planes: Vec<[P; 4]>,
    /// where each plane is pulled to
    pub moved: Vec<[P; 4]>,
}

impl PerspectiveWarp {
    /// Two planes side by side over `rect`, sharing the middle edge (a box's two walls).
    pub fn new(rect: [f32; 4]) -> PerspectiveWarp {
        let [x0, y0, x1, y1] = rect;
        let xm = (x0 + x1) / 2.0;
        let planes = vec![
            [(x0, y0), (xm, y0), (xm, y1), (x0, y1)],
            [(xm, y0), (x1, y0), (x1, y1), (xm, y1)],
        ];
        PerspectiveWarp {
            rect,
            moved: planes.clone(),
            planes,
        }
    }

    /// One plane over the whole box.
    pub fn single(rect: [f32; 4]) -> PerspectiveWarp {
        let [x0, y0, x1, y1] = rect;
        let planes = vec![[(x0, y0), (x1, y0), (x1, y1), (x0, y1)]];
        PerspectiveWarp {
            rect,
            moved: planes.clone(),
            planes,
        }
    }

    /// Every plane's corner at (about) `p`, as (plane, corner).
    fn corners_at(list: &[[P; 4]], p: P) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (i, q) in list.iter().enumerate() {
            for (k, c) in q.iter().enumerate() {
                if (c.0 - p.0).hypot(c.1 - p.1) < 0.5 {
                    out.push((i, k));
                }
            }
        }
        out
    }

    /// Moves corner `k` of plane `i` to `to`, with the corners it shares: in the layout
    /// (`laying`) the planes as drawn (and where they're pulled to with them, as nothing's
    /// pulled yet), else where they're pulled to. False (nothing moved) if a plane would
    /// fold.
    pub fn move_corner(&mut self, laying: bool, i: usize, k: usize, to: P) -> bool {
        let list = if laying { &self.planes } else { &self.moved };
        let Some(p) = list.get(i).map(|q| q[k]) else {
            return false;
        };
        let shared = Self::corners_at(list, p);
        let mut next = list.clone();
        for (pi, pk) in &shared {
            next[*pi][*pk] = to;
        }
        if !next.iter().all(proper_quad) {
            return false;
        }
        if laying {
            self.planes = next;
            self.moved = self.planes.clone();
        } else {
            self.moved = next;
        }
        true
    }

    /// The warp as a fine grid: each point through the map of the plane it's in (outside
    /// them all: the nearest plane's).
    pub fn grid(&self, fine: usize) -> Grid {
        let mut g = fine_grid(self.rect, fine);
        let maps: Vec<Option<[f32; 9]>> = self
            .planes
            .iter()
            .zip(&self.moved)
            .map(|(a, b)| quad_to_quad(a, b))
            .collect();
        for n in &mut g.nodes {
            let p = *n;
            let best = self
                .planes
                .iter()
                .enumerate()
                .filter(|(i, _)| maps[*i].is_some())
                .min_by(|a, b| outside(a.1, p).total_cmp(&outside(b.1, p)));
            if let Some((i, plane)) = best
                && let Some(m) = maps[i].as_ref()
            {
                // (past the plane's horizon the map turns the picture over: such points go
                // to the nearest point of the plane's edge instead)
                let w = m[6] * p.0 + m[7] * p.1 + m[8];
                let src = if w > 1e-3 { p } else { nearest_on(plane, p) };
                if let Some(q) = h_apply(m, src.0, src.1) {
                    *n = q;
                }
            }
        }
        g
    }
}

/// An even grid over `rect`, about `fine` cells across its longest side.
fn fine_grid(rect: [f32; 4], fine: usize) -> Grid {
    let (w, h) = ((rect[2] - rect[0]).max(1.0), (rect[3] - rect[1]).max(1.0));
    let cell = w.max(h) / fine.max(2) as f32;
    let cols = ((w / cell).round() as usize).clamp(2, fine.max(2));
    let rows = ((h / cell).round() as usize).clamp(2, fine.max(2));
    Grid::even(rect, cols, rows)
}

// ---- the puppet warp

/// A pin on a puppet: the mesh point it holds, where it's been put, how far it's turned
/// (radians, the paint round it turning with it) and its depth (higher: in front where the
/// picture folds over itself).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pin {
    pub node: usize,
    pub at: P,
    pub turn: f32,
    pub depth: i32,
}

/// A puppet warp: the box meshed into triangles (two a cell), pins, and the mesh as it's
/// bent now.
#[derive(Debug, Clone, PartialEq)]
pub struct Puppet {
    pub rect: [f32; 4],
    pub cols: usize,
    pub rows: usize,
    pub rest: Vec<P>,
    pub now: Vec<P>,
    pub pins: Vec<Pin>,
    /// each point's neighbours (along cell edges and one diagonal)
    ring: Vec<Vec<usize>>,
    /// the fitting step's matrix factored (banded Cholesky) for the points pinned then
    factor: Option<(Vec<usize>, Vec<f64>)>,
}

/// How many mesh cells a puppet has across its longest side.
pub const PUPPET_CELLS: usize = 32;

impl Puppet {
    pub fn new(rect: [f32; 4]) -> Puppet {
        let g = fine_grid(rect, PUPPET_CELLS);
        let (cols, rows) = (g.cols, g.rows);
        let id = |c: usize, r: usize| r * (cols + 1) + c;
        let mut ring = vec![Vec::new(); (cols + 1) * (rows + 1)];
        let mut link = |a: usize, b: usize| {
            if !ring[a].contains(&b) {
                ring[a].push(b);
                ring[b].push(a);
            }
        };
        for r in 0..=rows {
            for c in 0..=cols {
                if c < cols {
                    link(id(c, r), id(c + 1, r));
                }
                if r < rows {
                    link(id(c, r), id(c, r + 1));
                }
                if c < cols && r < rows {
                    link(id(c, r), id(c + 1, r + 1));
                }
            }
        }
        Puppet {
            rect,
            cols,
            rows,
            now: g.nodes.clone(),
            rest: g.nodes,
            pins: Vec::new(),
            ring,
            factor: None,
        }
    }

    /// The mesh point nearest `p` (as the picture was).
    pub fn nearest(&self, p: P) -> usize {
        (0..self.rest.len())
            .min_by(|&a, &b| {
                let d = |q: P| (q.0 - p.0).hypot(q.1 - p.1);
                d(self.rest[a]).total_cmp(&d(self.rest[b]))
            })
            .unwrap_or(0)
    }

    /// Whether `p` is on the bent mesh, or within `reach` of a point of it (a press far off
    /// the picture adds no pin).
    pub fn near_mesh(&self, p: P, reach: f32) -> bool {
        let cell = ((self.rect[2] - self.rect[0]) / self.cols as f32)
            .max((self.rect[3] - self.rect[1]) / self.rows as f32);
        let r = reach.max(cell);
        self.now.iter().any(|q| (q.0 - p.0).hypot(q.1 - p.1) <= r)
    }

    /// A pin where `p` is on the picture now (its nearest mesh point); its index. A point
    /// that's pinned already keeps its one pin.
    pub fn add_pin(&mut self, p: P) -> usize {
        // (where p is on the bent picture: the point nearest it there)
        let node = (0..self.now.len())
            .min_by(|&a, &b| {
                let d = |q: P| (q.0 - p.0).hypot(q.1 - p.1);
                d(self.now[a]).total_cmp(&d(self.now[b]))
            })
            .unwrap_or(0);
        if let Some(i) = self.pins.iter().position(|q| q.node == node) {
            return i;
        }
        self.pins.push(Pin {
            node,
            at: self.now[node],
            turn: 0.0,
            depth: 0,
        });
        self.pins.len() - 1
    }

    pub fn remove_pin(&mut self, i: usize) {
        if i < self.pins.len() {
            self.pins.remove(i);
        }
    }

    /// Bends the mesh to its pins: `rounds` of as-rigid-as-possible (each point's ring
    /// turned as one, then the points placed to fit those turns, the pins held).
    pub fn solve(&mut self, rounds: usize) {
        let n = self.rest.len();
        if self.pins.is_empty() {
            self.now = self.rest.clone();
            return;
        }
        let mut fixed: Vec<Option<P>> = vec![None; n];
        let mut fixed_turn: Vec<Option<f32>> = vec![None; n];
        for p in &self.pins {
            fixed[p.node] = Some(p.at);
            if p.turn != 0.0 {
                fixed_turn[p.node] = Some(p.turn);
            }
        }
        for p in fixed
            .iter()
            .enumerate()
            .filter_map(|(i, f)| f.map(|f| (i, f)))
        {
            self.now[p.0] = p.1;
        }
        // (one pin: the picture moves with it, turned by its turn round it)
        if self.pins.len() == 1 {
            let pin = self.pins[0];
            let (c, s) = (pin.turn.cos(), pin.turn.sin());
            let o = self.rest[pin.node];
            for i in 0..n {
                let (dx, dy) = (self.rest[i].0 - o.0, self.rest[i].1 - o.1);
                self.now[i] = (pin.at.0 + c * dx - s * dy, pin.at.1 + s * dx + c * dy);
            }
            return;
        }
        let mut turns = vec![(1.0f32, 0.0f32); n];
        for _ in 0..rounds.max(1) {
            // each ring's best turn
            for i in 0..n {
                if let Some(t) = fixed_turn[i] {
                    turns[i] = (t.cos(), t.sin());
                    continue;
                }
                let (mut a, mut b) = (0.0f32, 0.0f32);
                for &j in &self.ring[i] {
                    let e = (
                        self.rest[i].0 - self.rest[j].0,
                        self.rest[i].1 - self.rest[j].1,
                    );
                    let f = (self.now[i].0 - self.now[j].0, self.now[i].1 - self.now[j].1);
                    a += e.0 * f.0 + e.1 * f.1;
                    b += e.0 * f.1 - e.1 * f.0;
                }
                let l = a.hypot(b);
                turns[i] = if l > 1e-9 { (a / l, b / l) } else { (1.0, 0.0) };
            }
            // the points to fit them: L p = b, the pins held (conjugate gradients from where
            // they are)
            let rhs: Vec<P> = (0..n)
                .map(|i| {
                    let (mut x, mut y) = (0.0, 0.0);
                    for &j in &self.ring[i] {
                        let e = (
                            self.rest[i].0 - self.rest[j].0,
                            self.rest[i].1 - self.rest[j].1,
                        );
                        let (ci, si) = turns[i];
                        let (cj, sj) = turns[j];
                        let (c, s) = ((ci + cj) / 2.0, (si + sj) / 2.0);
                        x += c * e.0 - s * e.1;
                        y += s * e.0 + c * e.1;
                    }
                    (x, y)
                })
                .collect();
            self.fit(&fixed, &rhs);
        }
    }

    /// How far apart in number two neighbours can be (the matrix's band).
    fn band(&self) -> usize {
        self.cols + 2
    }

    /// L p = rhs for the free points (L: each point's ring count minus its neighbours),
    /// the pinned ones fixed: solved exactly with the matrix factored once for these pins
    /// (banded: the mesh's points are numbered row by row, so neighbours are close).
    fn fit(&mut self, fixed: &[Option<P>], rhs: &[P]) {
        let n = self.now.len();
        let bw = self.band();
        let pinned: Vec<usize> = (0..n).filter(|i| fixed[*i].is_some()).collect();
        if self.factor.as_ref().is_none_or(|(p, _)| *p != pinned) {
            // the matrix: a pinned point's row is 1 on the diagonal; a free one's its ring
            // count, minus one for each free neighbour
            let mut a = vec![0.0f64; n * (bw + 1)];
            let at = |i: usize, j: usize| i * (bw + 1) + (i - j);
            for i in 0..n {
                if fixed[i].is_some() {
                    a[at(i, i)] = 1.0;
                    continue;
                }
                a[at(i, i)] = self.ring[i].len() as f64;
                for &j in &self.ring[i] {
                    if j < i && fixed[j].is_none() {
                        a[at(i, j)] = -1.0;
                    }
                }
            }
            banded_cholesky(&mut a, n, bw);
            self.factor = Some((pinned, a));
        }
        let Some((_, l)) = &self.factor else {
            return;
        };
        for axis in 0..2 {
            let mut b: Vec<f64> = (0..n)
                .map(|i| match fixed[i] {
                    Some(f) => (if axis == 0 { f.0 } else { f.1 }) as f64,
                    None => {
                        let mut v = (if axis == 0 { rhs[i].0 } else { rhs[i].1 }) as f64;
                        for &j in &self.ring[i] {
                            if let Some(f) = fixed[j] {
                                v += (if axis == 0 { f.0 } else { f.1 }) as f64;
                            }
                        }
                        v
                    }
                })
                .collect();
            banded_solve(l, n, bw, &mut b);
            for i in 0..n {
                let v = b[i] as f32;
                if axis == 0 {
                    self.now[i].0 = v;
                } else {
                    self.now[i].1 = v;
                }
            }
        }
        for i in 0..n {
            if let Some(f) = fixed[i] {
                self.now[i] = f;
            }
        }
    }

    /// The bent mesh as a grid, the cells nearest the deepest pins drawn in front.
    pub fn grid(&self) -> Grid {
        let cells = self.cols * self.rows;
        let order = if self.pins.iter().any(|p| p.depth != 0) {
            let depth_of = |c: usize| {
                let (cx, cy) = (c % self.cols, c / self.cols);
                let mid = self.rest[cy * (self.cols + 1) + cx];
                self.pins
                    .iter()
                    .min_by(|a, b| {
                        let d = |p: &Pin| {
                            let q = self.rest[p.node];
                            (q.0 - mid.0).hypot(q.1 - mid.1)
                        };
                        d(a).total_cmp(&d(b))
                    })
                    .map_or(0, |p| p.depth)
            };
            let mut o: Vec<usize> = (0..cells).collect();
            // (front first; the same depth in reading order)
            o.sort_by_key(|&c| std::cmp::Reverse(depth_of(c)));
            Some(o)
        } else {
            None
        };
        Grid {
            rect: self.rect,
            cols: self.cols,
            rows: self.rows,
            nodes: self.now.clone(),
            order,
        }
    }
}

/// A symmetric positive definite band matrix (`n` rows, each its diagonal and the `bw`
/// before it: `a[i * (bw + 1) + (i - j)]` is (i, j)) factored in place as L·Lᵀ.
fn banded_cholesky(a: &mut [f64], n: usize, bw: usize) {
    let w = bw + 1;
    for i in 0..n {
        let j0 = i.saturating_sub(bw);
        for j in j0..=i {
            let mut sum = a[i * w + (i - j)];
            let k0 = j0.max(j.saturating_sub(bw));
            for k in k0..j {
                sum -= a[i * w + (i - k)] * a[j * w + (j - k)];
            }
            if i == j {
                a[i * w] = sum.max(1e-12).sqrt();
            } else {
                a[i * w + (i - j)] = sum / a[j * w];
            }
        }
    }
}

/// L·Lᵀ x = b for a factored band matrix ([`banded_cholesky`]), `b` becoming x.
fn banded_solve(l: &[f64], n: usize, bw: usize, b: &mut [f64]) {
    let w = bw + 1;
    for i in 0..n {
        let mut v = b[i];
        for k in i.saturating_sub(bw)..i {
            v -= l[i * w + (i - k)] * b[k];
        }
        b[i] = v / l[i * w];
    }
    for i in (0..n).rev() {
        let mut v = b[i];
        for k in i + 1..(i + bw + 1).min(n) {
            v -= l[k * w + (k - i)] * b[k];
        }
        b[i] = v / l[i * w];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: [f32; 4] = [100.0, 50.0, 500.0, 350.0];

    fn close(a: P, b: P, tol: f32) -> bool {
        (a.0 - b.0).hypot(a.1 - b.1) <= tol
    }

    #[test]
    fn an_even_mesh_bends_nothing_at_every_size() {
        for n in MESH_MIN..=MESH_MAX {
            let m = MeshWarp::new(R, n, n);
            let g = m.grid(FINE);
            let even = Grid::even(R, g.cols, g.rows);
            for (a, b) in g.nodes.iter().zip(&even.nodes) {
                assert!(close(*a, *b, 0.01), "{n}: {a:?} {b:?}");
            }
        }
    }

    #[test]
    fn moving_a_mesh_point_bends_round_it_and_a_handle_curves_an_edge() {
        let mut m = MeshWarp::new(R, 4, 4);
        let i = 2 * 5 + 2; // the middle point
        m.points[i].0 += 40.0;
        let g = m.grid(FINE);
        // the middle moved; the corners didn't
        assert!(close(grid_at(&g, 0.5, 0.5), (340.0, 200.0), 0.5));
        assert!(close(g.nodes[0], (100.0, 50.0), 0.01));
        // a handle pulled up: the top edge bulges between its points
        let mut m = MeshWarp::new(R, 2, 2);
        m.handles[0][1].1 -= 60.0;
        let g = m.grid(FINE);
        assert!(grid_at(&g, 0.15, 0.0).1 < 40.0, "the edge curves up");
        assert!(
            close(grid_at(&g, 0.5, 0.0), (300.0, 50.0), 0.01),
            "its next point stays"
        );
    }

    #[test]
    fn a_resized_mesh_keeps_the_bend() {
        let mut m = MeshWarp::new(R, 4, 4);
        m.points[12].1 += 30.0;
        let bigger = m.resized(8, 8);
        assert_eq!((bigger.cols, bigger.rows), (8, 8));
        assert!(close(
            grid_at(&bigger.grid(FINE), 0.5, 0.5),
            grid_at(&m.grid(FINE), 0.5, 0.5),
            1.0
        ));
    }

    #[test]
    fn perspective_planes_pulled_and_shared_corners_together() {
        let mut p = PerspectiveWarp::new(R);
        // unpulled: nothing moves
        let g = p.grid(FINE);
        let even = fine_grid(R, FINE);
        for (a, b) in g.nodes.iter().zip(&even.nodes) {
            assert!(close(*a, *b, 0.05));
        }
        // the shared top corner pulled up: both planes' corner goes
        assert!(p.move_corner(false, 0, 1, (300.0, 0.0)));
        assert_eq!(p.moved[1][0], (300.0, 0.0));
        let g = p.grid(FINE);
        assert!(close(grid_at(&g, 0.5, 0.0), (300.0, 0.0), 0.5));
        assert!(close(grid_at(&g, 0.0, 0.0), (100.0, 50.0), 0.5));
        // a fold is refused
        assert!(!p.move_corner(false, 0, 0, (600.0, 400.0)));
        // laying the planes out moves both lists
        let mut p = PerspectiveWarp::new(R);
        assert!(p.move_corner(true, 1, 1, (480.0, 60.0)));
        assert_eq!(p.planes[1][1], (480.0, 60.0));
        assert_eq!(p.moved, p.planes);
    }

    #[test]
    fn nothing_goes_past_the_horizon() {
        // one small plane in the middle, its top pulled nearly to a point
        let mut p = PerspectiveWarp {
            rect: [0.0, 0.0, 400.0, 300.0],
            planes: vec![[
                (150.0, 100.0),
                (250.0, 100.0),
                (250.0, 200.0),
                (150.0, 200.0),
            ]],
            moved: vec![],
        };
        p.moved = p.planes.clone();
        assert!(p.move_corner(false, 0, 0, (195.0, 100.0)));
        assert!(p.move_corner(false, 0, 1, (205.0, 100.0)));
        let g = p.grid(FINE);
        let m = quad_to_quad(&p.planes[0], &p.moved[0]).unwrap();
        // every node is where some point of the picture on the plane's good side goes
        for n in &g.nodes {
            assert!(n.0.is_finite() && n.1.is_finite());
            assert!(n.1 > 90.0, "nothing flipped up past the horizon: {n:?}");
        }
        let _ = m;
    }

    #[test]
    fn a_mesh_resized_down_and_back_keeps_its_bend_from_the_source() {
        let mut m = MeshWarp::new(R, 4, 4);
        m.points[6].1 += 100.0;
        let src = m.grid(FINE * 2);
        let back = MeshWarp::from_grid(&MeshWarp::from_grid(&src, 2, 2).grid(FINE), 4, 4);
        let kept = MeshWarp::from_grid(&src, 4, 4);
        let d = |a: &MeshWarp| (a.points[6].1 - m.points[6].1).abs();
        assert!(d(&kept) < 1.0, "from the source: exact");
        assert!(d(&back) > d(&kept), "through 2×2 without the source: lossy");
    }

    #[test]
    fn the_four_corners_map_exactly() {
        let a = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        let b = [(1.0, 2.0), (15.0, 0.0), (12.0, 13.0), (-2.0, 9.0)];
        let h = quad_to_quad(&a, &b).unwrap();
        for k in 0..4 {
            assert!(close(h_apply(&h, a[k].0, a[k].1).unwrap(), b[k], 1e-3));
        }
    }

    #[test]
    fn a_puppet_bends_rigidly_round_its_pins() {
        let mut p = Puppet::new(R);
        let n = p.rest.len();
        // no pins: as it was
        p.solve(4);
        assert_eq!(p.now, p.rest);
        // one pin moved: everything follows it
        let a = p.add_pin((120.0, 200.0));
        p.pins[a].at.0 += 50.0;
        p.solve(4);
        let d = p.now[n - 1].0 - p.rest[n - 1].0;
        assert!((d - 50.0).abs() < 0.01, "{d}");
        // two pins: one at each end; the right end lifted: the middle bends between,
        // keeping its lengths near what they were
        let mut p = Puppet::new(R);
        let l = p.add_pin((100.0, 200.0));
        let r = p.add_pin((500.0, 200.0));
        let _ = l;
        p.pins[r].at = (480.0, 100.0);
        p.solve(8);
        let mid = p.now[p.nearest((300.0, 200.0))];
        assert!(
            mid.1 < 200.0 && mid.1 > 100.0,
            "the middle rises part way: {mid:?}"
        );
        // edges stretch little: the mean edge length within 15 %
        let mut ratio = 0.0;
        let mut k = 0;
        for i in 0..p.rest.len() {
            for &j in &p.ring[i] {
                let a = (p.rest[i].0 - p.rest[j].0).hypot(p.rest[i].1 - p.rest[j].1);
                let b = (p.now[i].0 - p.now[j].0).hypot(p.now[i].1 - p.now[j].1);
                ratio += b / a;
                k += 1;
            }
        }
        let ratio = ratio / k as f32;
        assert!((ratio - 1.0).abs() < 0.15, "{ratio}");
        // the pins are where they were put
        assert_eq!(p.now[p.pins[r].node], (480.0, 100.0));
    }

    #[test]
    fn the_band_solve_is_exact() {
        // a 1D chain: 2 on the diagonal, -1 beside (n = 6, band 1), against a dense solve
        let (n, bw) = (6, 1);
        let mut a = vec![0.0; n * (bw + 1)];
        for i in 0..n {
            a[i * 2] = 2.0;
            if i > 0 {
                a[i * 2 + 1] = -1.0;
            }
        }
        banded_cholesky(&mut a, n, bw);
        let mut b = vec![1.0; n];
        banded_solve(&a, n, bw, &mut b);
        // (the answer of the chain: i(n+1-i)/2 for i = 1…n)
        for (i, v) in b.iter().enumerate() {
            let k = (i + 1) as f64;
            assert!(
                (v - k * (n as f64 + 1.0 - k) / 2.0).abs() < 1e-9,
                "{i}: {v}"
            );
        }
    }

    #[test]
    fn a_turned_pin_turns_the_paint_round_it_and_depth_orders_the_cells() {
        let mut p = Puppet::new(R);
        let a = p.add_pin((300.0, 200.0));
        p.pins[a].turn = std::f32::consts::FRAC_PI_2;
        p.solve(4);
        // (one pin, turned a quarter: a point to its right is now below it)
        let o = p.now[p.pins[a].node];
        let right = p.now[p.nearest((400.0, 200.0))];
        assert!(close(right, (o.0, o.1 + 100.0), 8.0), "{o:?} {right:?}");
        // depth: the cells nearest the deeper pin first
        let mut p = Puppet::new(R);
        let f = p.add_pin((480.0, 330.0));
        p.add_pin((120.0, 70.0));
        p.pins[f].depth = 2;
        let g = p.grid();
        let order = g.order.unwrap();
        assert!(
            order[0] % g.cols >= g.cols / 2,
            "a cell on the deep pin's side first"
        );
    }
}

#[cfg(test)]
mod timing {
    use super::*;

    /// How long a drag's step takes on a 4K layer (release: `cargo test --release -p
    /// krayumi-brush warp_timing -- --ignored --nocapture`).
    #[test]
    #[ignore = "timing"]
    fn warp_timing() {
        let rect = [0.0, 0.0, 3840.0, 2160.0];
        let mut p = Puppet::new(rect);
        p.add_pin((200.0, 1080.0));
        p.add_pin((1900.0, 1080.0));
        let i = p.add_pin((3600.0, 1080.0));
        let t = std::time::Instant::now();
        for k in 0..60 {
            p.pins[i].at.1 = 1080.0 - k as f32 * 10.0;
            p.solve(3);
            let _ = p.grid();
        }
        println!(
            "puppet: {:.2} ms a move",
            t.elapsed().as_secs_f64() * 1000.0 / 60.0
        );
        let mut m = MeshWarp::new(rect, 10, 10);
        let t = std::time::Instant::now();
        for k in 0..60 {
            m.points[60].1 += k as f32;
            let _ = m.grid(FINE);
        }
        println!(
            "mesh 10×10: {:.2} ms a move",
            t.elapsed().as_secs_f64() * 1000.0 / 60.0
        );
        let mut w = PerspectiveWarp::new(rect);
        let t = std::time::Instant::now();
        for k in 0..60 {
            w.move_corner(false, 1, 1, (3840.0, k as f32));
            let _ = w.grid(FINE);
        }
        println!(
            "perspective: {:.2} ms a move",
            t.elapsed().as_secs_f64() * 1000.0 / 60.0
        );
    }
}
