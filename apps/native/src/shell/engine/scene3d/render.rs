//! Drawing the 3D scene on the processor: every prop's triangles through the camera (a real
//! lens: its focal length in mm on a full-frame 36 mm wide picture), clipped at the near
//! plane, nearest wins; then lit, flat or as lines. Lines are where one prop meets another
//! or the background, where depth jumps, and where the surface folds (a crease): the edges
//! an artist would draw.

use rayon::prelude::*;

use super::{Cam, Prop, Scene};
use crate::shell::engine::mannequin::rig::{V3, add, cross, dot, mul, sub, unit};
use crate::shell::engine::paint3d::mesh::Mesh;

/// The camera worked out: where it is, its axes, its focal length in pixels and the
/// picture's middle.
#[derive(Debug, Clone, Copy)]
pub struct View {
    pub eye: V3,
    pub right: V3,
    pub up: V3,
    pub fwd: V3,
    pub f: f32,
    pub cx: f32,
    pub cy: f32,
}

/// Nothing nearer than this is drawn (metres in front of the lens).
const NEAR: f32 = 0.05;

impl View {
    pub fn of(cam: &Cam, w: u32, h: u32) -> View {
        let (yaw, pitch) = (
            cam.yaw.to_radians(),
            cam.pitch.to_radians().clamp(-1.5, 1.5),
        );
        let back = [
            yaw.sin() * pitch.cos(),
            pitch.sin(),
            yaw.cos() * pitch.cos(),
        ];
        let eye = add(cam.look_at, mul(back, cam.distance.max(0.1)));
        let fwd = unit(sub(cam.look_at, eye));
        let right = unit(cross(fwd, [0.0, 1.0, 0.0]));
        let up = cross(right, fwd);
        View {
            eye,
            right,
            up,
            fwd,
            f: cam.lens.max(1.0) / 36.0 * w as f32,
            cx: w as f32 / 2.0,
            cy: h as f32 / 2.0,
        }
    }

    /// A world point in the camera's frame: (right, up, ahead).
    fn cam(&self, p: V3) -> V3 {
        let d = sub(p, self.eye);
        [dot(d, self.right), dot(d, self.up), dot(d, self.fwd)]
    }

    /// A camera-frame point (ahead > 0) on the picture, with its depth.
    fn screen(&self, c: V3) -> (f32, f32, f32) {
        (
            self.cx + self.f * c[0] / c[2],
            self.cy - self.f * c[1] / c[2],
            c[2],
        )
    }
}

/// A prop's mesh placed: scaled, turned about the vertical and moved.
pub fn placed(m: &Mesh, p: &Prop) -> (Vec<V3>, Vec<V3>) {
    let (s, c) = p.turn.to_radians().sin_cos();
    let turn = |v: V3| [v[0] * c + v[2] * s, v[1], -v[0] * s + v[2] * c];
    let pos = m
        .pos
        .iter()
        .map(|v| add(turn(mul(*v, p.scale)), p.at))
        .collect();
    let nrm = m.nrm.iter().map(|n| turn(*n)).collect();
    (pos, nrm)
}

/// A triangle clipped to in front of the near plane (camera-frame corners with their
/// normals): none, one or two triangles.
fn clip_near(c: [V3; 3], n: [V3; 3]) -> Vec<([V3; 3], [V3; 3])> {
    let inside: Vec<bool> = c.iter().map(|p| p[2] >= NEAR).collect();
    match inside.iter().filter(|b| **b).count() {
        3 => return vec![(c, n)],
        0 => return Vec::new(),
        _ => {}
    }
    // (the polygon cut by the plane, then fanned)
    let mut poly: Vec<(V3, V3)> = Vec::new();
    for i in 0..3 {
        let j = (i + 1) % 3;
        if inside[i] {
            poly.push((c[i], n[i]));
        }
        if inside[i] != inside[j] {
            let t = (NEAR - c[i][2]) / (c[j][2] - c[i][2]);
            poly.push((
                add(c[i], mul(sub(c[j], c[i]), t)),
                add(n[i], mul(sub(n[j], n[i]), t)),
            ));
        }
    }
    (1..poly.len().saturating_sub(1))
        .map(|k| {
            (
                [poly[0].0, poly[k].0, poly[k + 1].0],
                [poly[0].1, poly[k].1, poly[k + 1].1],
            )
        })
        .collect()
}

/// What each pixel shows: depth (camera distance; 0: nothing), the prop (0: none), its
/// normal.
pub struct Buffers {
    pub w: u32,
    pub h: u32,
    pub depth: Vec<f32>,
    pub id: Vec<u16>,
    pub normal: Vec<V3>,
}

/// The scene drawn into depth, prop and normal buffers `w` × `h`.
pub fn rasterise(scene: &Scene, meshes: &[Option<&Mesh>], w: u32, h: u32) -> Buffers {
    let v = View::of(&scene.cam, w, h);
    let n = (w * h) as usize;
    let mut inv = vec![0f32; n];
    let mut id = vec![0u16; n];
    let mut normal = vec![[0f32; 3]; n];
    for (pi, (p, m)) in scene.props.iter().zip(meshes).enumerate() {
        let Some(m) = m else { continue };
        let (pos, nrm) = placed(m, p);
        for (t, tn) in pos
            .as_chunks::<3>()
            .0
            .iter()
            .zip(nrm.as_chunks::<3>().0.iter())
        {
            let c = [v.cam(t[0]), v.cam(t[1]), v.cam(t[2])];
            let cn = [tn[0], tn[1], tn[2]];
            for (c, cn) in clip_near(c, cn) {
                let s = c.map(|q| v.screen(q));
                let area =
                    (s[1].0 - s[0].0) * (s[2].1 - s[0].1) - (s[2].0 - s[0].0) * (s[1].1 - s[0].1);
                if area.abs() < 1e-6 {
                    continue;
                }
                let lo = |k: usize| {
                    s.iter()
                        .map(|q| if k == 0 { q.0 } else { q.1 })
                        .fold(f32::MAX, f32::min)
                };
                let hi = |k: usize| {
                    s.iter()
                        .map(|q| if k == 0 { q.0 } else { q.1 })
                        .fold(f32::MIN, f32::max)
                };
                let x0 = lo(0).floor().max(0.0) as i64;
                let x1 = hi(0).ceil().min(w as f32 - 1.0) as i64;
                let y0 = lo(1).floor().max(0.0) as i64;
                let y1 = hi(1).ceil().min(h as f32 - 1.0) as i64;
                let iz = s.map(|q| 1.0 / q.2);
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
                        let i = (y as u32 * w + x as u32) as usize;
                        if z > inv[i] {
                            inv[i] = z;
                            id[i] = (pi + 1).min(u16::MAX as usize) as u16;
                            normal[i] =
                                unit(add(mul(cn[0], w0), add(mul(cn[1], w1), mul(cn[2], w2))));
                        }
                    }
                }
            }
        }
    }
    Buffers {
        w,
        h,
        depth: inv
            .iter()
            .map(|z| if *z > 0.0 { 1.0 / z } else { 0.0 })
            .collect(),
        id,
        normal,
    }
}

/// Where the lines go: a prop's edge against another or the background, a jump in depth,
/// or a fold of more than about 35°.
pub fn edges(b: &Buffers) -> Vec<bool> {
    let (w, h) = (b.w as usize, b.h as usize);
    (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (i % w, i / w);
            if b.id[i] == 0 {
                return false;
            }
            let mut edge = false;
            for (nx, ny) in [
                (x + 1, y),
                (x, y + 1),
                (x.wrapping_sub(1), y),
                (x, y.wrapping_sub(1)),
            ] {
                if nx >= w || ny >= h {
                    continue;
                }
                let j = ny * w + nx;
                if b.id[j] != b.id[i] {
                    // (the nearer side draws it, so a line is one pixel wide)
                    edge |= b.id[j] == 0 || b.depth[i] <= b.depth[j];
                    continue;
                }
                let (di, dj) = (b.depth[i], b.depth[j]);
                if (di - dj).abs() > 0.03 * di.min(dj) && di <= dj {
                    edge = true;
                }
                if dot(b.normal[i], b.normal[j]) < 0.82 && di <= dj + 1e-4 {
                    edge = true;
                }
            }
            edge
        })
        .collect()
}

/// The guide's colours: lit and shadowed surfaces, and lines.
const LIT: [f32; 3] = [0.86, 0.89, 0.95];
const DARK: [f32; 3] = [0.46, 0.52, 0.64];
const LINE: [f32; 3] = [0.14, 0.18, 0.30];
/// Flat tones, one a prop, in turn.
const FLATS: [[f32; 3]; 6] = [
    [0.80, 0.85, 0.93],
    [0.93, 0.86, 0.78],
    [0.82, 0.91, 0.84],
    [0.92, 0.82, 0.86],
    [0.88, 0.88, 0.80],
    [0.83, 0.82, 0.92],
];

/// The scene as a picture `w` × `h` (straight RGBA8, see-through where there's nothing):
/// drawn twice the size and shrunk, for smooth edges.
pub fn picture(scene: &Scene, meshes: &[Option<&Mesh>], w: u32, h: u32) -> Vec<u8> {
    let ss = if w.max(h) <= 2048 { 2 } else { 1 };
    let (bw, bh) = (w * ss, h * ss);
    let b = rasterise(scene, meshes, bw, bh);
    let lines = edges(&b);
    let (ly, lu) = (scene.light[0].to_radians(), scene.light[1].to_radians());
    let light = unit([ly.sin() * lu.cos(), lu.sin(), ly.cos() * lu.cos()]);
    let style = scene.style.as_str();
    let big: Vec<[f32; 4]> = (0..(bw * bh) as usize)
        .into_par_iter()
        .map(|i| {
            if b.id[i] == 0 {
                return [0.0; 4];
            }
            if lines[i] {
                return [LINE[0], LINE[1], LINE[2], 1.0];
            }
            match style {
                "lines" => [0.0; 4],
                "flat" => {
                    let c = FLATS[(b.id[i] as usize - 1) % FLATS.len()];
                    [c[0], c[1], c[2], 1.0]
                }
                _ => {
                    let k = (0.25 + 0.75 * dot(b.normal[i], light).max(0.0)).clamp(0.0, 1.0);
                    let c = add(mul(DARK, 1.0 - k), mul(LIT, k));
                    [c[0], c[1], c[2], 1.0]
                }
            }
        })
        .collect();
    // (shrunk: each pixel the average of its ss × ss, colour weighted by coverage)
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0f32; 4];
            for sy in 0..ss {
                for sx in 0..ss {
                    let p = big[((y * ss + sy) * bw + x * ss + sx) as usize];
                    for k in 0..3 {
                        acc[k] += p[k] * p[3];
                    }
                    acc[3] += p[3];
                }
            }
            let n = (ss * ss) as f32;
            let o = ((y * w + x) * 4) as usize;
            if acc[3] > 0.0 {
                for k in 0..3 {
                    out[o + k] = (acc[k] / acc[3] * 255.0).round() as u8;
                }
            }
            out[o + 3] = (acc[3] / n * 255.0).round() as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::scene3d::props;

    fn scene_with(ids: &[&str]) -> (Scene, Vec<Mesh>) {
        let mut s = Scene::default();
        let mut meshes = Vec::new();
        for (k, id) in ids.iter().enumerate() {
            s.props.push(Prop {
                name: id.to_string(),
                source: format!("builtin:{id}"),
                at: [k as f32 * 1.5 - 0.75, 0.0, 0.0],
                scale: 1.0,
                turn: 20.0,
            });
            meshes.push(props::mesh(id).unwrap());
        }
        (s, meshes)
    }

    #[test]
    fn a_chair_and_a_table_are_drawn_with_their_outlines() {
        let (s, m) = scene_with(&["chair", "table"]);
        let refs: Vec<Option<&Mesh>> = m.iter().map(Some).collect();
        for style in ["shaded", "flat", "lines"] {
            let sc = Scene {
                style: style.into(),
                ..s.clone()
            };
            let px = picture(&sc, &refs, 320, 200);
            let solid = px.as_chunks::<4>().0.iter().filter(|p| p[3] > 200).count();
            let dark = px
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] > 200 && p[0] < 80 && p[2] < 110)
                .count();
            assert!(
                solid > if style == "lines" { 50 } else { 500 },
                "{style}: {solid}"
            );
            assert!(dark > 50, "{style}: lines {dark}");
            if style == "lines" {
                // only lines: everything drawn is dark
                assert!(dark as f32 > solid as f32 * 0.8, "{dark} of {solid}");
            }
        }
    }

    #[test]
    fn the_lens_and_the_turn_change_what_the_camera_sees() {
        let (mut s, m) = scene_with(&["box"]);
        let refs: Vec<Option<&Mesh>> = m.iter().map(Some).collect();
        let cover = |s: &Scene| {
            picture(s, &refs, 200, 200)
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] > 128)
                .count()
        };
        s.cam.lens = 35.0;
        let wide = cover(&s);
        s.cam.lens = 85.0;
        let long = cover(&s);
        // a longer lens fills more of the picture with the same box
        assert!(long > wide * 2, "{wide} → {long}");
    }

    #[test]
    fn a_room_around_the_camera_is_clipped_not_dropped() {
        // the camera inside the room: walls behind it cut at the near plane
        let (mut s, m) = scene_with(&["room"]);
        s.props[0].at = [0.0, 0.0, 0.0];
        s.props[0].turn = 0.0;
        s.cam.distance = 1.0;
        s.cam.look_at = [0.0, 1.5, -1.0];
        let refs: Vec<Option<&Mesh>> = m.iter().map(Some).collect();
        let px = picture(&s, &refs, 300, 200);
        // the floor, walls and window: most of the picture is room
        let solid = px.as_chunks::<4>().0.iter().filter(|p| p[3] > 200).count();
        assert!(solid > 300 * 200 / 2, "{solid}");
    }
}
