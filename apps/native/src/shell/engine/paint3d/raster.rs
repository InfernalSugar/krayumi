//! Draws a model for the 3D view on the processor: its triangles with the canvas as their
//! texture, lit from one side, behind each other by depth. Each pixel also says where on
//! the canvas it shows (none: not the model), so a pen on the view paints there.

use super::mesh::{Mesh, normalise};

/// How the model is seen: turned (radians about the up axis, then tipped towards the
/// viewer), how far away (in the model's sizes), and where the light comes from (radians
/// round the view; the light is a little above).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub light: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            yaw: 0.6,
            pitch: 0.25,
            dist: 3.0,
            light: -0.7,
        }
    }
}

/// The closest and farthest the view may be.
pub const DIST: (f32, f32) = (1.3, 12.0);
/// The view's angle across its height (radians).
const FOV: f32 = 0.7;
/// What shows where the model isn't.
const BACK: [u8; 3] = [0xE9, 0xE6, 0xDF];
/// What shows where the canvas is see-through.
const BASE: [f32; 3] = [0.93, 0.92, 0.9];

/// The texture: the canvas as it shows (straight RGBA8, `w`×`h`), maybe smaller than the
/// canvas.
pub struct Texture<'a> {
    pub w: u32,
    pub h: u32,
    pub rgba: &'a [u8],
}

impl Texture<'_> {
    /// Its colour (0–1, over the base) at texture point (u, v), repeating, smoothly.
    fn sample(&self, u: f32, v: f32) -> [f32; 3] {
        if self.w == 0 || self.h == 0 {
            return BASE;
        }
        let (w, h) = (self.w as i64, self.h as i64);
        let x = u.rem_euclid(1.0) * w as f32 - 0.5;
        let y = v.rem_euclid(1.0) * h as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let px = |xi: i64, yi: i64| {
            let i = ((yi.rem_euclid(h) * w + xi.rem_euclid(w)) * 4) as usize;
            let a = self.rgba[i + 3] as f32 / 255.0;
            [0, 1, 2].map(|c| self.rgba[i + c] as f32 / 255.0 * a + BASE[c] * (1.0 - a))
        };
        let (x0, y0) = (x0 as i64, y0 as i64);
        let (a, b, c, d) = (
            px(x0, y0),
            px(x0 + 1, y0),
            px(x0, y0 + 1),
            px(x0 + 1, y0 + 1),
        );
        [0, 1, 2].map(|k| {
            let top = a[k] + (b[k] - a[k]) * fx;
            let bot = c[k] + (d[k] - c[k]) * fx;
            top + (bot - top) * fy
        })
    }
}

/// A drawn view: its pixels (straight RGBA8, opaque), and for each pixel the texture point
/// (u, v) it shows (NaN: not the model).
pub struct Drawn {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    pub uv: Vec<[f32; 2]>,
}

/// The model's corners as the camera sees them: (screen x, screen y, 1 / depth), or None
/// when behind the camera.
fn project(mesh: &Mesh, cam: &Camera, w: u32, h: u32) -> (Vec<Option<[f32; 3]>>, Vec<[f32; 3]>) {
    let (c, r) = mesh.bounds();
    let (sy, cy) = cam.yaw.sin_cos();
    let (sp, cp) = cam.pitch.sin_cos();
    let f = 1.0 / (FOV / 2.0).tan() * h as f32 / 2.0;
    let (mx, my) = (w as f32 / 2.0, h as f32 / 2.0);
    let turn = |p: [f32; 3]| {
        // about the up axis, then tipped
        let x = p[0] * cy + p[2] * sy;
        let z = -p[0] * sy + p[2] * cy;
        let y = p[1] * cp - z * sp;
        let z = p[1] * sp + z * cp;
        [x, y, z]
    };
    let screen = mesh
        .pos
        .iter()
        .map(|p| {
            let q = turn([(p[0] - c[0]) / r, (p[1] - c[1]) / r, (p[2] - c[2]) / r]);
            let depth = cam.dist - q[2];
            (depth > 0.05).then(|| {
                let k = 1.0 / depth;
                [mx + q[0] * f * k, my - q[1] * f * k, k]
            })
        })
        .collect();
    let normals = mesh.nrm.iter().map(|n| normalise(turn(*n))).collect();
    (screen, normals)
}

/// The model drawn `w`×`h` as `cam` sees it, the texture on it.
pub fn draw(mesh: &Mesh, tex: &Texture, cam: &Camera, w: u32, h: u32) -> Drawn {
    let n = (w * h) as usize;
    let mut rgba = Vec::with_capacity(n * 4);
    for _ in 0..n {
        rgba.extend_from_slice(&[BACK[0], BACK[1], BACK[2], 255]);
    }
    let mut uvs = vec![[f32::NAN; 2]; n];
    let mut depth = vec![0.0f32; n];
    let (screen, normals) = project(mesh, cam, w, h);
    // the light: round the view, a little above, towards the model
    let light = normalise([cam.light.sin(), 0.5, cam.light.cos()]);
    for t in 0..mesh.triangles() {
        let i = t * 3;
        let (Some(a), Some(b), Some(c)) = (screen[i], screen[i + 1], screen[i + 2]) else {
            continue;
        };
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area.abs() < 1e-9 {
            continue;
        }
        let x0 = a[0].min(b[0]).min(c[0]).floor().max(0.0) as i64;
        let x1 = a[0].max(b[0]).max(c[0]).ceil().min(w as f32 - 1.0) as i64;
        let y0 = a[1].min(b[1]).min(c[1]).floor().max(0.0) as i64;
        let y1 = a[1].max(b[1]).max(c[1]).ceil().min(h as f32 - 1.0) as i64;
        if x1 < x0 || y1 < y0 {
            continue;
        }
        let (ua, ub, uc) = (mesh.uv[i], mesh.uv[i + 1], mesh.uv[i + 2]);
        let (na, nb, nc) = (normals[i], normals[i + 1], normals[i + 2]);
        for py in y0..=y1 {
            for px in x0..=x1 {
                let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
                let w0 = ((b[0] - x) * (c[1] - y) - (b[1] - y) * (c[0] - x)) / area;
                let w1 = ((c[0] - x) * (a[1] - y) - (c[1] - y) * (a[0] - x)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-5 || w1 < -1e-5 || w2 < -1e-5 {
                    continue;
                }
                let k = w0 * a[2] + w1 * b[2] + w2 * c[2];
                let at = (py as u32 * w + px as u32) as usize;
                if k <= depth[at] {
                    continue;
                }
                depth[at] = k;
                // (perspective-correct: each corner weighed by 1 / its depth)
                let (p0, p1, p2) = (w0 * a[2] / k, w1 * b[2] / k, w2 * c[2] / k);
                let u = [
                    p0 * ua[0] + p1 * ub[0] + p2 * uc[0],
                    p0 * ua[1] + p1 * ub[1] + p2 * uc[1],
                ];
                let mut nn = normalise([0, 1, 2].map(|q| p0 * na[q] + p1 * nb[q] + p2 * nc[q]));
                // (both sides lit: a face turned away shows its back the same)
                if nn[2] < 0.0 {
                    nn = nn.map(|v| -v);
                }
                let lit =
                    0.35 + 0.7 * (nn[0] * light[0] + nn[1] * light[1] + nn[2] * light[2]).max(0.0);
                let col = tex.sample(u[0], u[1]);
                let o = at * 4;
                for q in 0..3 {
                    rgba[o + q] = ((col[q] * lit).clamp(0.0, 1.0) * 255.0).round() as u8;
                }
                uvs[at] = u;
            }
        }
    }
    Drawn {
        w,
        h,
        rgba,
        uv: uvs,
    }
}

#[cfg(test)]
mod tests {
    use super::super::mesh::{parse_obj, tests::square_obj};
    use super::*;

    #[test]
    fn a_square_facing_the_view_shows_its_picture_the_right_way_round() {
        let m = parse_obj(square_obj()).unwrap();
        // a picture: left half red, right half blue
        let mut px = Vec::new();
        for _y in 0..4 {
            for x in 0..4 {
                px.extend(if x < 2 {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                });
            }
        }
        let tex = Texture {
            w: 4,
            h: 4,
            rgba: &px,
        };
        let cam = Camera {
            yaw: 0.0,
            pitch: 0.0,
            dist: 3.0,
            light: 0.0,
        };
        let d = draw(&m, &tex, &cam, 100, 100);
        let at = |x: usize, y: usize| {
            let i = (y * 100 + x) * 4;
            [d.rgba[i], d.rgba[i + 1], d.rgba[i + 2]]
        };
        assert!(at(40, 50)[0] > 150 && at(40, 50)[2] < 50, "red on the left");
        assert!(
            at(60, 50)[2] > 150 && at(60, 50)[0] < 50,
            "blue on the right"
        );
        assert_eq!(at(2, 2), BACK, "the desk round it");
        // the texture points: top-left of the square is (0, 0)
        let uv = d.uv[30 * 100 + 30];
        assert!(uv[0] < 0.5 && uv[1] < 0.5, "{uv:?}");
        assert!(d.uv[2 * 100 + 2][0].is_nan());
        // turned round: the back shows the same picture mirrored
        let back = draw(
            &m,
            &tex,
            &Camera {
                yaw: std::f32::consts::PI,
                ..cam
            },
            100,
            100,
        );
        let i = (50 * 100 + 40) * 4;
        assert!(back.rgba[i + 2] > 150, "blue now on the left");
    }
}
