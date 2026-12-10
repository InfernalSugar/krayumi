//! Normal maps (S14-T13): a layer whose colours are surface directions, for lighting flat
//! art in game engines (Godot's and Unity's 2D lights, Sprite Lamp style).
//!
//! A pixel's colour is its tangent-space normal, OpenGL style (as Godot and Unity read
//! them): red is right (0 → −1, 255 → +1), **green is up**, blue is out of the picture
//! towards the viewer. A flat surface is (128, 128, 255).
//!
//! - [`encode`] / [`decode`]: a normal as a colour and back.
//! - [`Painter::normal_dabs`]: round dabs of a normal laid on the active layer, each one
//!   turning the normals under it towards its own (renormalised, so they stay normals):
//!   one undo step.
//!
//! A normal map made from height or shading, or normalised, goes in with
//! [`Painter::replace_layer_rgba`].

use std::collections::HashMap;

use hokusai::TILE_SIZE;
use hokusai::tile::empty_tile;

use super::{Edit, Painter, Snapshot, TileKey};
use crate::layers::{premul_fix15, unpremul_srgb};

/// The flat normal's colour: facing the viewer.
pub const FLAT: [u8; 3] = [128, 128, 255];

/// A normal (x right, y up, z out; made unit length) as its colour.
pub fn encode(n: [f32; 3]) -> [u8; 3] {
    let n = normalise(n);
    n.map(|v| ((v * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// A colour as the normal it stands for (unit length; flat for one that stands for none).
pub fn decode(c: [u8; 3]) -> [f32; 3] {
    normalise(c.map(|v| v as f32 / 255.0 * 2.0 - 1.0))
}

/// `n` made unit length, facing out (flat when it's nothing).
pub fn normalise(n: [f32; 3]) -> [f32; 3] {
    let z = n[2].max(0.0);
    let l = (n[0] * n[0] + n[1] * n[1] + z * z).sqrt();
    if l < 1e-6 {
        [0.0, 0.0, 1.0]
    } else {
        [n[0] / l, n[1] / l, z / l]
    }
}

/// One dab: where (document px), how big, how soft, which normal, how strongly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NormalDab {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    /// 0 (soft all the way) to 1 (a hard edge)
    pub hardness: f32,
    pub normal: [f32; 3],
    /// 0–1: how far a dab turns the normals under its middle towards its own
    pub strength: f32,
}

/// How much of a dab reaches `d` (its distance from the middle over its radius).
fn falloff(d: f32, hardness: f32) -> f32 {
    if d >= 1.0 {
        return 0.0;
    }
    let h = hardness.clamp(0.0, 0.99);
    if d <= h {
        1.0
    } else {
        let t = (d - h) / (1.0 - h);
        // (smooth to nothing at the edge)
        1.0 - t * t * (3.0 - 2.0 * t)
    }
}

impl Painter {
    /// `dabs` laid on the active layer, in order: each turns the normals under it towards
    /// its own as much as its strength and edge say, and fills see-through pixels with it.
    /// Within the selection; an alpha-locked layer keeps its see-through parts. One undo
    /// step; false if nothing changed (or the layer can't be painted).
    pub fn normal_dabs(&mut self, dabs: &[NormalDab]) -> bool {
        if self.stroking.is_some() || !self.idle() || dabs.is_empty() {
            return false;
        }
        let Some(li) = self.index_of(self.active) else {
            return false;
        };
        if self.layers[li].props.locked || !self.shown(li) || self.layers[li].props.adjust.is_some()
        {
            return false;
        }
        let alpha_lock = self.layers[li].props.alpha_lock;
        let (w, h) = (self.width as i32, self.height as i32);
        let ts = TILE_SIZE as i32;
        let sel = self.selection.as_ref();
        let id = self.layers[li].id;
        let mut work: HashMap<TileKey, Box<hokusai::tile::TilePixels>> = HashMap::new();
        let mut changed = false;
        for d in dabs {
            let r = d.radius.max(0.5);
            let n = normalise(d.normal);
            let (x0, x1) = (
                ((d.x - r).floor() as i32).max(0),
                ((d.x + r).ceil() as i32).min(w - 1),
            );
            let (y0, y1) = (
                ((d.y - r).floor() as i32).max(0),
                ((d.y + r).ceil() as i32).min(h - 1),
            );
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let dist = (((x as f32 + 0.5 - d.x).powi(2) + (y as f32 + 0.5 - d.y).powi(2))
                        .sqrt())
                        / r;
                    let f = falloff(dist, d.hardness);
                    if f <= 0.0 {
                        continue;
                    }
                    let m = sel.map_or(1.0, |s| s[(y * w + x) as usize] as f32 / 255.0);
                    if m <= 0.0 {
                        continue;
                    }
                    let key = (x / ts, y / ts);
                    let tile = work.entry(key).or_insert_with(|| {
                        self.layers[li]
                            .surface
                            .tiles
                            .get(&key)
                            .cloned()
                            .unwrap_or_else(empty_tile)
                    });
                    let (tx, ty) = ((x - key.0 * ts) as usize, (y - key.1 * ts) as usize);
                    let p = tile[ty][tx];
                    let (c, a) = unpremul_srgb(p);
                    if alpha_lock && a <= 0.0 {
                        continue;
                    }
                    let cover = f * m;
                    let k = (cover * d.strength.clamp(0.0, 1.0)).clamp(0.0, 1.0);
                    let old = if a > 0.0 {
                        decode(c.map(|v| (v * 255.0).round() as u8))
                    } else {
                        n
                    };
                    let mixed = normalise([0, 1, 2].map(|i| old[i] + (n[i] - old[i]) * k));
                    let na = if alpha_lock { a } else { a + (1.0 - a) * cover };
                    let out = premul_fix15(encode(mixed).map(|v| v as f32 / 255.0), na);
                    if out != p {
                        tile[ty][tx] = out;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            return false;
        }
        let snap: Snapshot = work.into_iter().map(|(k, t)| (k, Some(t))).collect();
        self.perform(Edit::Tiles {
            layer: id,
            snap,
            mask: false,
            drawing: 0,
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(p: &Painter, id: u32, x: usize, y: usize) -> [u8; 4] {
        let w = p.width() as usize;
        let l = p.layer_rgba(id);
        let i = (y * w + x) * 4;
        [l[i], l[i + 1], l[i + 2], l[i + 3]]
    }

    #[test]
    fn normals_go_to_colours_and_back() {
        assert_eq!(encode([0.0, 0.0, 1.0]), [128, 128, 255]);
        // right, and up (green up, as Godot reads them)
        assert_eq!(encode([1.0, 0.0, 0.0]), [255, 128, 128]);
        assert_eq!(encode([0.0, 1.0, 0.0]), [128, 255, 128]);
        for n in [[0.3, -0.4, 0.8], [-0.7, 0.1, 0.7], [0.0, 0.0, 1.0]] {
            let back = decode(encode(n));
            let n = normalise(n);
            for i in 0..3 {
                assert!((back[i] - n[i]).abs() < 0.02, "{n:?} {back:?}");
            }
        }
        // never pointing into the picture
        assert!(normalise([0.0, 0.0, -1.0])[2] >= 0.0);
    }

    #[test]
    fn dabs_turn_the_normals_and_stay_unit_length_in_one_step() {
        let mut p = Painter::new(64, 64);
        let id = p.add_layer("Normals");
        let before = p.undo_count();
        let right = NormalDab {
            x: 32.0,
            y: 32.0,
            radius: 10.0,
            hardness: 0.5,
            normal: [0.7, 0.0, 0.7],
            strength: 1.0,
        };
        assert!(p.normal_dabs(&[right]));
        assert_eq!(p.undo_count(), before + 1);
        let c = px(&p, id, 32, 32);
        assert_eq!(c[3], 255, "the middle is solid");
        let n = decode([c[0], c[1], c[2]]);
        assert!(n[0] > 0.6 && n[1].abs() < 0.05, "faces right: {n:?}");
        // outside it: nothing
        assert_eq!(px(&p, id, 2, 2)[3], 0);
        // a weaker dab facing up turns it part way, still a unit normal
        let up = NormalDab {
            normal: [0.0, 0.7, 0.7],
            strength: 0.5,
            ..right
        };
        assert!(p.normal_dabs(&[up]));
        let c = px(&p, id, 32, 32);
        let n = decode([c[0], c[1], c[2]]);
        assert!(n[0] > 0.1 && n[1] > 0.1, "between the two: {n:?}");
        let raw = [c[0], c[1], c[2]].map(|v| v as f32 / 255.0 * 2.0 - 1.0);
        let len = (raw[0] * raw[0] + raw[1] * raw[1] + raw[2] * raw[2]).sqrt();
        assert!((len - 1.0).abs() < 0.03, "stored normalised: {len}");
        assert!(p.undo());
        let c = px(&p, id, 32, 32);
        assert!(
            decode([c[0], c[1], c[2]])[1].abs() < 0.05,
            "undo: back to the first"
        );
    }
}
