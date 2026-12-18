//! Draws the posed mannequin on the processor: each shape a smooth ellipsoid or a piece of
//! the wooden mannequin ([`super::wood`]), seen through a camera with a real lens (wide
//! lenses foreshorten, long ones flatten), lit from one side, with an outline round every
//! part (a guide reads by its parts' edges).

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::rig::{M3, Rig, V3, add, cross, dot, mul, mv, sub, unit};

/// How the figure is seen.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct View {
    /// degrees round the figure (0: from the front)
    pub yaw: f32,
    /// degrees above (+) or below (−) it
    pub pitch: f32,
    /// the lens, mm (a full-frame camera's: 24 wide, 50 normal, 135 long)
    pub lens: f32,
    /// closer (> 1) or farther than fitting it
    pub zoom: f32,
    /// where the light comes from: degrees round, and up
    pub light: f32,
    pub light_up: f32,
}

impl Default for View {
    fn default() -> Self {
        View {
            yaw: 25.0,
            pitch: 5.0,
            lens: 50.0,
            zoom: 1.0,
            light: -40.0,
            light_up: 40.0,
        }
    }
}

/// A closer look on screen only (the pose room's zoom and pan): it changes the picture, not
/// the pose or the guide. `pan` is in screen pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Close {
    pub zoom: f32,
    pub pan: [f32; 2],
}

impl Default for Close {
    fn default() -> Self {
        Close {
            zoom: 1.0,
            pan: [0.0, 0.0],
        }
    }
}

/// How close the pose room comes.
pub const CLOSE_MIN: f32 = 0.5;
pub const CLOSE_MAX: f32 = 16.0;

impl Close {
    /// Zoomed by `k` keeping the screen point `at` (offset from the picture's middle) where
    /// it is.
    pub fn zoomed(self, k: f32, at: [f32; 2]) -> Close {
        let z = (self.zoom * k).clamp(CLOSE_MIN, CLOSE_MAX);
        let r = z / self.zoom;
        Close {
            zoom: z,
            pan: [
                at[0] - (at[0] - self.pan[0]) * r,
                at[1] - (at[1] - self.pan[1]) * r,
            ],
        }
    }

    /// Zoomed to `zoom` with the screen point `at` (offset from the middle) brought to the
    /// middle.
    pub fn onto(self, zoom: f32, at: [f32; 2]) -> Close {
        // (zoomed about `at`, which stays put; then moved to the middle)
        let c = self.zoomed(zoom / self.zoom, at);
        Close {
            zoom: c.zoom,
            pan: [c.pan[0] - at[0], c.pan[1] - at[1]],
        }
    }
}

/// The lenses offered.
pub const LENSES: [f32; 6] = [18.0, 24.0, 35.0, 50.0, 85.0, 135.0];

/// The camera worked out for a picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub at: V3,
    pub right: V3,
    pub up: V3,
    pub fwd: V3,
    /// screen pixels per unit at distance 1
    scale: f32,
    w: f32,
    h: f32,
    /// where the figure's middle shows, off the picture's middle (fitted)
    ox: f32,
    oy: f32,
}

impl Camera {
    /// The picture's size it's for.
    pub fn size(&self) -> (f32, f32) {
        (self.w, self.h)
    }

    /// The same camera for a picture `k` times as big (drawn larger, then shrunk).
    pub fn scaled(&self, k: f32) -> Camera {
        Camera {
            scale: self.scale * k,
            w: self.w * k,
            h: self.h * k,
            ox: self.ox * k,
            oy: self.oy * k,
            ..*self
        }
    }

    /// The same camera for a `w`×`h` picture of the same view (its width's scale).
    pub fn resized(&self, w: u32, h: u32) -> Camera {
        let k = w.max(1) as f32 / self.w.max(1.0);
        Camera {
            scale: self.scale * k,
            w: w.max(1) as f32,
            h: h.max(1) as f32,
            ox: self.ox * k,
            oy: self.oy * k,
            ..*self
        }
    }

    /// How long one screen pixel is at depth `z`, in the figure's units.
    pub fn units_per_px(&self, z: f32) -> f32 {
        z / self.scale.max(1e-6)
    }

    /// The point at depth `z` that shows at (x, y) on the picture.
    pub fn unproject(&self, x: f32, y: f32, z: f32) -> V3 {
        let rx = (x - self.w / 2.0 - self.ox) / self.scale.max(1e-6) * z;
        let uy = -(y - self.h / 2.0 - self.oy) / self.scale.max(1e-6) * z;
        add(
            self.at,
            add(mul(self.fwd, z), add(mul(self.right, rx), mul(self.up, uy))),
        )
    }

    /// A point on the picture: (x, y, depth); depth ≤ 0 behind the camera.
    pub fn project(&self, p: V3) -> (f32, f32, f32) {
        let q = sub(p, self.at);
        let z = dot(q, self.fwd);
        if z <= 1e-4 {
            return (0.0, 0.0, z);
        }
        (
            self.w / 2.0 + self.ox + dot(q, self.right) / z * self.scale,
            self.h / 2.0 + self.oy - dot(q, self.up) / z * self.scale,
            z,
        )
    }
}

#[derive(Debug)]
/// What's drawn: the picture (straight RGBA8; nothing where the figure isn't), and where
/// each joint with a handle (and the root) shows (joint, x, y), and the camera.
pub struct Drawn {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    pub joints: Vec<(usize, f32, f32)>,
    pub camera: Camera,
}

/// One light on the figure: its direction (camera's frame) and colour times strength.
pub type LampLight = ([f32; 3], [f32; 3]);

/// The light sources' lights on the figure (Guides › Light sources): each a direction in
/// the camera's frame (x right, y up, z towards you) and its colour times its strength;
/// and the light everywhere, even in shadow (0–1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lamps {
    pub list: Vec<LampLight>,
    pub ambient: f32,
}

/// The figure's colours: the body, its shadow side, its outline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub lit: [f32; 3],
    pub dark: [f32; 3],
    pub line: [f32; 3],
}

/// The usual guide colours: a pale blue figure, a deeper blue outline.
pub const GUIDE: Look = Look {
    lit: [0.80, 0.86, 0.95],
    dark: [0.36, 0.44, 0.60],
    line: [0.16, 0.24, 0.42],
};

/// A wooden mannequin's colours (for a reference picture).
pub const WOOD: Look = Look {
    lit: [0.93, 0.80, 0.62],
    dark: [0.45, 0.32, 0.22],
    line: [0.22, 0.15, 0.10],
};

/// One triangle: its corners and their normals, and the shape it's part of.
struct Tri {
    p: [V3; 3],
    n: [V3; 3],
    id: u16,
}

/// The posed figure as triangles.
fn triangles(rig: &Rig, posed: &[(M3, V3)]) -> Vec<Tri> {
    const SLICES: usize = 18;
    const STACKS: usize = 10;
    let mut out = Vec::new();
    for (si, sh) in rig.shapes.iter().enumerate() {
        let (w, at) = posed[sh.joint];
        let rest = rig.joints[sh.joint].at;
        let place = |p: V3| add(at, mv(&w, sub(p, rest)));
        let a = sh.axes;
        let inv = a.map(|v| {
            let l2 = dot(v, v).max(1e-9);
            mul(v, 1.0 / l2)
        });
        // a wooden piece in the ellipsoid's place, filling its box
        if let Some(pc) = sh.piece.and_then(super::wood::get) {
            let at_t = |t: V3| -> V3 {
                place(add(
                    sh.centre,
                    add(mul(a[0], t[0]), add(mul(a[1], t[1]), mul(a[2], t[2]))),
                ))
            };
            let nrm_t = |n: V3| -> V3 {
                unit(mv(
                    &w,
                    add(mul(inv[0], n[0]), add(mul(inv[1], n[1]), mul(inv[2], n[2]))),
                ))
            };
            let pts: Vec<(V3, V3)> = pc
                .pos
                .iter()
                .zip(&pc.nrm)
                .map(|(p, n)| (at_t(*p), nrm_t(*n)))
                .collect();
            out.extend(pc.tris.iter().map(|t| {
                let [a, b, c] = t.map(|i| pts[i as usize]);
                Tri {
                    p: [a.0, b.0, c.0],
                    n: [a.1, b.1, c.1],
                    id: si as u16 + 1,
                }
            }));
            continue;
        }
        let point = |i: usize, k: usize| -> (V3, V3) {
            let th = std::f32::consts::PI * i as f32 / STACKS as f32;
            let ph = std::f32::consts::TAU * k as f32 / SLICES as f32;
            let t = [th.cos(), th.sin() * ph.cos(), th.sin() * ph.sin()];
            let p = add(
                sh.centre,
                add(mul(a[0], t[0]), add(mul(a[1], t[1]), mul(a[2], t[2]))),
            );
            let n = add(mul(inv[0], t[0]), add(mul(inv[1], t[1]), mul(inv[2], t[2])));
            (place(p), unit(mv(&w, n)))
        };
        let grid: Vec<Vec<(V3, V3)>> = (0..=STACKS)
            .map(|i| (0..=SLICES).map(|k| point(i, k)).collect())
            .collect();
        for i in 0..STACKS {
            for k in 0..SLICES {
                let (a, b, c, d) = (
                    grid[i][k],
                    grid[i][k + 1],
                    grid[i + 1][k],
                    grid[i + 1][k + 1],
                );
                out.push(Tri {
                    p: [a.0, c.0, b.0],
                    n: [a.1, c.1, b.1],
                    id: si as u16 + 1,
                });
                out.push(Tri {
                    p: [b.0, c.0, d.0],
                    n: [b.1, c.1, d.1],
                    id: si as u16 + 1,
                });
            }
        }
    }
    out
}

/// The camera for `view` round the posed figure, for a `w`×`h` picture.
pub fn camera(rig: &Rig, posed: &[(M3, V3)], view: &View, w: u32, h: u32) -> Camera {
    // the figure's middle and reach (its shapes' far points)
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for sh in &rig.shapes {
        let (wm, at) = posed[sh.joint];
        let c = add(at, mv(&wm, sub(sh.centre, rig.joints[sh.joint].at)));
        let r = sh
            .axes
            .iter()
            .map(|v| dot(*v, *v).sqrt())
            .fold(0.0, f32::max);
        for k in 0..3 {
            lo[k] = lo[k].min(c[k] - r);
            hi[k] = hi[k].max(c[k] + r);
        }
    }
    camera_around(lo, hi, view, w, h)
}

/// The camera for `view` round a box (`lo` to `hi`), for a `w`×`h` picture.
pub fn camera_around(lo: V3, hi: V3, view: &View, w: u32, h: u32) -> Camera {
    let mid = mul(add(lo, hi), 0.5);
    let radius = (dot(sub(hi, lo), sub(hi, lo))).sqrt() / 2.0;
    let half = (12.0 / view.lens.clamp(10.0, 300.0)).atan();
    let (wf, hf) = (w.max(1) as f32, h.max(1) as f32);
    // far enough to see it all through the lens (the lens alone sets how strong the
    // perspective is; the picture is fitted to the figure after)
    let dist = radius / half.sin() * 1.02;
    let (yaw, pitch) = (
        view.yaw.to_radians(),
        view.pitch.clamp(-85.0, 85.0).to_radians(),
    );
    let dir = [
        yaw.sin() * pitch.cos(),
        pitch.sin(),
        yaw.cos() * pitch.cos(),
    ];
    let at = add(mid, mul(dir, dist));
    let fwd = mul(dir, -1.0);
    let right = unit(cross(fwd, [0.0, 1.0, 0.0]));
    let up = cross(right, fwd);
    Camera {
        at,
        right,
        up,
        fwd,
        scale: wf.min(hf) / 2.0 / half.tan(),
        w: wf,
        h: hf,
        ox: 0.0,
        oy: 0.0,
    }
}

/// The camera fitted to the figure as it shows: its outline filling most of the picture,
/// in the middle, times the view's zoom (fitting on the picture changes no perspective).
fn fitted(cam: Camera, tris: &[Tri], zoom: f32, close: Close) -> Camera {
    fit_points(cam, tris.iter().flat_map(|t| t.p), zoom, close)
}

/// The camera fitted to `points` as they show (see [`fitted`]).
pub fn fit_points(
    mut cam: Camera,
    points: impl Iterator<Item = V3>,
    zoom: f32,
    close: Close,
) -> Camera {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in points {
        let (x, y, z) = cam.project(p);
        if z > 0.05 {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return cam;
    }
    let k = (0.9 * cam.w / (x1 - x0)).min(0.9 * cam.h / (y1 - y0)) * zoom.clamp(0.2, 5.0);
    let (mx, my) = ((x0 + x1) / 2.0 - cam.w / 2.0, (y0 + y1) / 2.0 - cam.h / 2.0);
    let c = close.zoom.clamp(CLOSE_MIN, CLOSE_MAX);
    cam.scale *= k * c;
    cam.ox = -mx * k * c + close.pan[0];
    cam.oy = -my * k * c + close.pan[1];
    cam
}

/// The figure posed as `pose`, seen as `view`, `w`×`h`, in `look`'s colours.
pub fn draw(rig: &Rig, pose: &[V3], view: &View, w: u32, h: u32, look: &Look) -> Drawn {
    draw_close(rig, pose, view, w, h, look, Close::default(), false, None)
}

/// [`draw`], seen closer on screen (`close`); `fast`: rougher edges, for while a drag is
/// under way.
#[allow(clippy::too_many_arguments)]
pub fn draw_close(
    rig: &Rig,
    pose: &[V3],
    view: &View,
    w: u32,
    h: u32,
    look: &Look,
    close: Close,
    fast: bool,
    held: Option<Camera>,
) -> Drawn {
    draw_lit(rig, pose, view, w, h, look, close, fast, held, None)
}

/// [`draw_close`] lit by the light sources' `lamps` (None: the view's own light).
#[allow(clippy::too_many_arguments)]
pub fn draw_lit(
    rig: &Rig,
    pose: &[V3],
    view: &View,
    w: u32,
    h: u32,
    look: &Look,
    close: Close,
    fast: bool,
    held: Option<Camera>,
    lamps: Option<&Lamps>,
) -> Drawn {
    let posed = rig.pose(pose);
    let tris = triangles(rig, &posed);
    // (a drag under way holds the camera still: the figure doesn't slide from under the
    // pointer as its outline changes)
    let cam = held
        .filter(|c| c.w == w as f32 && c.h == h as f32)
        .unwrap_or_else(|| fitted(camera(rig, &posed, view, w, h), &tris, view.zoom, close));
    // drawn larger and shrunk: smooth edges (not for very large pictures, nor while dragging)
    let ss: u32 = if !fast && w.max(h) <= 2048 { 2 } else { 1 };
    let (bw, bh) = (w * ss, h * ss);
    let big = Camera {
        scale: cam.scale * ss as f32,
        w: bw as f32,
        h: bh as f32,
        ox: cam.ox * ss as f32,
        oy: cam.oy * ss as f32,
        ..cam
    };
    // each triangle on the picture, nearest wins (1/depth: bigger is nearer)
    let n = (bw * bh) as usize;
    let mut depth = vec![0f32; n];
    let mut ids = vec![0u16; n];
    let mut normal = vec![[0f32; 3]; n];
    for t in &tris {
        let s = t.p.map(|p| big.project(p));
        if s.iter().any(|v| v.2 <= 0.05) {
            continue;
        }
        let area = (s[1].0 - s[0].0) * (s[2].1 - s[0].1) - (s[2].0 - s[0].0) * (s[1].1 - s[0].1);
        if area.abs() < 1e-6 {
            continue;
        }
        let x0 = s
            .iter()
            .map(|v| v.0)
            .fold(f32::MAX, f32::min)
            .floor()
            .max(0.0) as i64;
        let x1 = s
            .iter()
            .map(|v| v.0)
            .fold(f32::MIN, f32::max)
            .ceil()
            .min(bw as f32 - 1.0) as i64;
        let y0 = s
            .iter()
            .map(|v| v.1)
            .fold(f32::MAX, f32::min)
            .floor()
            .max(0.0) as i64;
        let y1 = s
            .iter()
            .map(|v| v.1)
            .fold(f32::MIN, f32::max)
            .ceil()
            .min(bh as f32 - 1.0) as i64;
        let iz = s.map(|v| 1.0 / v.2);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let e = |a: usize, b: usize| {
                    (s[b].0 - s[a].0) * (py - s[a].1) - (s[b].1 - s[a].1) * (px - s[a].0)
                };
                let (w0, w1, w2) = (e(1, 2) / area, e(2, 0) / area, e(0, 1) / area);
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * iz[0] + w1 * iz[1] + w2 * iz[2];
                let i = (y as u32 * bw + x as u32) as usize;
                if z > depth[i] {
                    depth[i] = z;
                    ids[i] = t.id;
                    normal[i] = add(mul(t.n[0], w0), add(mul(t.n[1], w1), mul(t.n[2], w2)));
                }
            }
        }
    }
    // light: from round and above, a soft fill from the other side
    let (ly, lu) = (
        view.light.to_radians(),
        view.light_up.clamp(-89.0, 89.0).to_radians(),
    );
    let light = [ly.sin() * lu.cos(), lu.sin(), ly.cos() * lu.cos()];
    // the light sources' lights, from the camera's frame into the figure's
    let lamps: Option<(Vec<LampLight>, f32)> = lamps.map(|l| {
        let list = l
            .list
            .iter()
            .map(|(d, c)| {
                let world = add(
                    mul(big.right, d[0]),
                    add(mul(big.up, d[1]), mul(big.fwd, -d[2])),
                );
                (unit(world), *c)
            })
            .collect();
        (list, l.ambient.clamp(0.0, 1.0))
    });
    // outlines a little wider on big pictures
    let lw = ((w.min(h) as f32 / 600.0).round() as i64).max(1) * ss as i64;
    let line_at = |x: i64, y: i64| -> bool {
        let id = ids[(y * bw as i64 + x) as usize];
        [(lw, 0), (0, lw), (-lw, 0), (0, -lw)]
            .iter()
            .any(|&(dx, dy)| {
                let (nx, ny) = (x + dx, y + dy);
                let other = if nx < 0 || ny < 0 || nx >= bw as i64 || ny >= bh as i64 {
                    0
                } else {
                    ids[(ny * bw as i64 + nx) as usize]
                };
                other != id
                    && (id != 0 || other != 0)
                    && (id == 0 || other == 0 || {
                        // between parts: only where the nearer one is this one (one line, not two)
                        let d0 = depth[(y * bw as i64 + x) as usize];
                        let d1 = depth[(ny * bw as i64 + nx) as usize];
                        d0 >= d1
                    })
            })
    };
    // the big picture, coloured, then shrunk
    let px: Vec<[f32; 4]> = (0..n)
        .into_par_iter()
        .map(|i| {
            let (x, y) = ((i as u32 % bw) as i64, (i as u32 / bw) as i64);
            let line = line_at(x, y);
            if ids[i] == 0 {
                return if line {
                    [look.line[0], look.line[1], look.line[2], 1.0]
                } else {
                    [0.0; 4]
                };
            }
            if line {
                return [look.line[0], look.line[1], look.line[2], 1.0];
            }
            let nn = unit(normal[i]);
            let c = match &lamps {
                // each light's colour on the side facing it; past full light a little brighter
                Some((list, amb)) => {
                    let mut k = [*amb; 3];
                    for (d, col) in list {
                        let lit = dot(nn, *d).max(0.0);
                        for (kc, cc) in k.iter_mut().zip(col) {
                            *kc += (1.0 - amb) * cc * lit;
                        }
                    }
                    [0, 1, 2].map(|c| {
                        (look.dark[c]
                            + (look.lit[c] - look.dark[c]) * k[c].min(1.0)
                            + (k[c] - 1.0).max(0.0) * 0.35)
                            .min(1.0)
                    })
                }
                None => {
                    let d = dot(nn, light).max(0.0);
                    let k = (0.22 + 0.78 * d).min(1.0);
                    [0, 1, 2].map(|c| look.dark[c] + (look.lit[c] - look.dark[c]) * k)
                }
            };
            [c[0], c[1], c[2], 1.0]
        })
        .collect();
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    rgba.par_chunks_mut(4).enumerate().for_each(|(i, o)| {
        let (x, y) = (i as u32 % w, i as u32 / w);
        let mut acc = [0f32; 4];
        for dy in 0..ss {
            for dx in 0..ss {
                let p = px[((y * ss + dy) * bw + x * ss + dx) as usize];
                for c in 0..3 {
                    acc[c] += p[c] * p[3];
                }
                acc[3] += p[3];
            }
        }
        let k = (ss * ss) as f32;
        if acc[3] > 0.0 {
            for c in 0..3 {
                o[c] = (acc[c] / acc[3] * 255.0).round() as u8;
            }
            o[3] = (acc[3] / k * 255.0).round() as u8;
        }
    });
    let joints = rig
        .joints
        .iter()
        .enumerate()
        // (and the root, the hips: grabbed when moving hands and feet, else not shown)
        .filter(|(i, j)| j.handle || *i == 0)
        .filter_map(|(i, _)| {
            let (x, y, z) = cam.project(posed[i].1);
            (z > 0.0).then_some((i, x, y))
        })
        .collect();
    Drawn {
        w,
        h,
        rgba,
        joints,
        camera: cam,
    }
}

#[cfg(test)]
mod tests {
    use super::super::rig::{Figure, body, ready};
    use super::*;

    fn covered(d: &Drawn) -> (u32, u32, u32, u32) {
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for y in 0..d.h {
            for x in 0..d.w {
                if d.rgba[((y * d.w + x) * 4 + 3) as usize] > 128 {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                }
            }
        }
        (x0, y0, x1, y1)
    }

    #[test]
    fn the_figure_fills_the_picture_upright() {
        let rig = Rig::of(Figure::Man, 7.5, 1.0);
        let pose = ready(Figure::Man, 0);
        let v = View {
            yaw: 0.0,
            pitch: 0.0,
            ..View::default()
        };
        let d = draw(&rig, &pose, &v, 200, 300, &GUIDE);
        let (x0, y0, x1, y1) = covered(&d);
        // taller than wide, most of the height, in the middle
        assert!(
            y1 - y0 > 150 && y1 - y0 > 2 * (x1 - x0),
            "{x0},{y0} {x1},{y1}"
        );
        assert!((x0 + x1) / 2 > 85 && (x0 + x1) / 2 < 115);
        // the head's handle above the feet's
        let at = |j: usize| d.joints.iter().find(|(i, ..)| *i == j).unwrap();
        assert!(at(body::HEAD).2 < at(body::L_ANKLE).2);
        // seen from the front, its left is on the picture's right
        assert!(at(body::L_SHOULDER).1 > at(body::R_SHOULDER).1);
    }

    #[test]
    fn a_wide_lens_from_below_makes_the_feet_bigger_than_the_head() {
        let rig = Rig::of(Figure::Man, 7.5, 1.0);
        let pose = ready(Figure::Man, 0);
        let width = |v: View| {
            let d = draw(&rig, &pose, &v, 300, 300, &GUIDE);
            let row = |y: f32| -> u32 {
                let y = y.round() as u32;
                (0..d.w)
                    .filter(|x| d.rgba[((y * d.w + x) * 4 + 3) as usize] > 128)
                    .count() as u32
            };
            let at = |j: usize| d.joints.iter().find(|(i, ..)| *i == j).unwrap().2;
            // the head's width against a shin's
            (row(at(body::HEAD) - 8.0), row(at(body::L_ANKLE) - 8.0))
        };
        let (head_n, shin_n) = width(View {
            yaw: 0.0,
            pitch: 0.0,
            lens: 135.0,
            ..View::default()
        });
        let (head_w, shin_w) = width(View {
            yaw: 0.0,
            pitch: -35.0,
            lens: 18.0,
            ..View::default()
        });
        // foreshortening: low and wide, the shins grow against the head
        assert!(
            shin_w as f32 / head_w as f32 > shin_n as f32 / head_n as f32 * 1.1,
            "long lens {head_n}/{shin_n}, wide from below {head_w}/{shin_w}"
        );
    }

    /// The light sources' lights: one from the camera's left lights the figure's
    /// left half (as seen) more; a red one makes it redder.
    #[test]
    fn light_sources_light_it_from_their_side_in_their_colour() {
        let rig = Rig::of(Figure::Man, 7.5, 1.0);
        let pose = ready(Figure::Man, 0);
        let view = View {
            yaw: 0.0,
            pitch: 0.0,
            ..View::default()
        };
        let lit = |dir: [f32; 3], c: [f32; 3]| {
            let lamps = Lamps {
                list: vec![(dir, c)],
                ambient: 0.2,
            };
            draw_lit(
                &rig,
                &pose,
                &view,
                160,
                200,
                &WOOD,
                Close::default(),
                false,
                None,
                Some(&lamps),
            )
        };
        // the figure's halves as seen: the summed brightness of each
        let halves = |d: &Drawn| {
            let mut sum = [0u64; 2];
            for (i, p) in d.rgba.chunks(4).enumerate() {
                if p[3] == 255 {
                    let x = i as u32 % d.w;
                    sum[(x >= d.w / 2) as usize] += p[0] as u64 + p[1] as u64 + p[2] as u64;
                }
            }
            sum
        };
        let from_left = halves(&lit([-1.0, 0.2, 0.3], [1.0; 3]));
        let from_right = halves(&lit([1.0, 0.2, 0.3], [1.0; 3]));
        assert!(
            from_left[0] > from_left[1],
            "lit from the left: {from_left:?}"
        );
        assert!(
            from_right[1] > from_right[0],
            "lit from the right: {from_right:?}"
        );
        // a red light: more red than green over the figure
        let red = lit([0.0, 0.3, 1.0], [1.0, 0.1, 0.1]);
        let (r, g) = red
            .rgba
            .chunks(4)
            .filter(|p| p[3] == 255)
            .fold((0u64, 0u64), |a, p| (a.0 + p[0] as u64, a.1 + p[1] as u64));
        assert!(r > g + g / 4, "red {r} green {g}");
    }

    #[test]
    fn the_light_shades_one_side() {
        let rig = Rig::of(Figure::Hand, 0.0, 1.0);
        let pose = ready(Figure::Hand, 0);
        let d = draw(&rig, &pose, &View::default(), 160, 160, &WOOD);
        assert!(d.rgba.chunks(4).any(|p| p[3] == 255));
        let lum: Vec<u32> = d
            .rgba
            .chunks(4)
            .filter(|p| p[3] == 255)
            .map(|p| p[0] as u32 + p[1] as u32 + p[2] as u32)
            .collect();
        let (lo, hi) = (lum.iter().min().unwrap(), lum.iter().max().unwrap());
        assert!(hi - lo > 200, "lit and dark sides: {lo}–{hi}");
    }
}

#[cfg(test)]
mod pictures {
    use super::super::rig::{Figure, ready, ready_names};
    use super::super::{ANGLES, Spec};
    use super::*;

    /// Every figure's ready-made poses, and the camera angles, in one picture
    /// (PP_SAVE=<folder>), to look over.
    #[test]
    #[ignore = "a picture to look at: PP_SAVE=<folder>"]
    fn pose_sheet() {
        let Ok(dir) = std::env::var("PP_SAVE") else {
            return;
        };
        let (cw, ch) = (200u32, 260u32);
        let mut cells: Vec<Vec<u8>> = Vec::new();
        for fig in Figure::ALL {
            for i in 0..ready_names(fig).len() {
                let mut s = Spec::of(fig);
                s.pose = ready(fig, i);
                cells.push(s.draw(cw, ch, false).rgba);
            }
        }
        // the anime proportions: chibi to grown-up, standing and in a few poses
        for (_, h) in crate::shell::engine::mannequin::rig::PROPORTIONS {
            for i in [0, 1, 4] {
                let mut s = Spec::of(Figure::Child);
                s.heads = h;
                s.pose = ready(Figure::Child, i);
                cells.push(s.fixed().draw(cw, ch, false).rgba);
            }
        }
        for (_, yaw, pitch, lens) in ANGLES {
            let mut s = Spec::of(Figure::Man);
            s.pose = ready(Figure::Man, 2);
            s.view = View {
                yaw,
                pitch,
                lens,
                ..View::default()
            };
            cells.push(s.draw(cw, ch, true).rgba);
        }
        let cols = 8u32;
        let rows = (cells.len() as u32).div_ceil(cols);
        let mut sheet =
            image::RgbaImage::from_pixel(cols * cw, rows * ch, image::Rgba([255, 255, 255, 255]));
        for (i, c) in cells.iter().enumerate() {
            let img = image::RgbaImage::from_raw(cw, ch, c.clone()).unwrap();
            let (x, y) = ((i as u32 % cols) * cw, (i as u32 / cols) * ch);
            image::imageops::overlay(&mut sheet, &img, x as i64, y as i64);
        }
        sheet.save(format!("{dir}/pose-sheet.png")).unwrap();
    }
}
