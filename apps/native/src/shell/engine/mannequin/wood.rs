//! The standard mannequin's wooden pieces: the hips, belly, ribcage, neck, head, arms, legs
//! and feet of a wooden artist's mannequin ("Wooden mannequin - Rigged" by jgilhutton,
//! CC-BY: see `assets/figures/LICENCE.md`), cut up by `assets/figures/build/wood.py`.
//!
//! Each piece is in its shape's own frame (along the bone, to the side, forward), stretched
//! to fill −1..1 each way: drawn in a shape's place it fills the ellipsoid's box, so the
//! figure's proportions (how many heads tall, its build) still come from the rig.

use std::sync::OnceLock;

use super::rig::{V3, unit};

/// The pieces, in the file's order.
pub mod piece {
    pub const PELVIS: u8 = 0;
    pub const WAIST: u8 = 1;
    pub const CHEST: u8 = 2;
    pub const NECK: u8 = 3;
    pub const HEAD: u8 = 4;
    pub const UPPER_ARM_L: u8 = 5;
    pub const FOREARM_L: u8 = 6;
    pub const UPPER_ARM_R: u8 = 7;
    pub const FOREARM_R: u8 = 8;
    pub const THIGH_L: u8 = 9;
    pub const SHIN_L: u8 = 10;
    pub const FOOT_L: u8 = 11;
    pub const THIGH_R: u8 = 12;
    pub const SHIN_R: u8 = 13;
    pub const FOOT_R: u8 = 14;
    pub const COUNT: usize = 15;
}

/// One piece: its corners and their normals (in its frame), and its triangles.
#[derive(Debug)]
pub struct Piece {
    pub name: String,
    pub pos: Vec<V3>,
    pub nrm: Vec<V3>,
    pub tris: Vec<[u16; 3]>,
}

const WOOD_BIN: &[u8] = include_bytes!("../../../../assets/figures/wood.bin");

/// Reads `wood.bin`: a count, then each piece's name, corner and triangle counts, corners
/// (i16 ÷ 30000), normals (i8 ÷ 127) and triangles (u16).
fn parse(b: &[u8]) -> Option<Vec<Piece>> {
    let mut at = 0usize;
    let mut take = |n: usize| -> Option<&[u8]> {
        let s = b.get(at..at + n)?;
        at += n;
        Some(s)
    };
    let u32_of = |s: &[u8]| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize;
    let count = u32_of(take(4)?);
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let nl = take(1)?[0] as usize;
        let name = String::from_utf8_lossy(take(nl)?).into_owned();
        let nv = u32_of(take(4)?);
        let nt = u32_of(take(4)?);
        let pos = take(nv * 6)?
            .chunks(6)
            .map(|c| {
                [0, 1, 2].map(|k| i16::from_le_bytes([c[k * 2], c[k * 2 + 1]]) as f32 / 30000.0)
            })
            .collect();
        let nrm = take(nv * 3)?
            .chunks(3)
            .map(|c| unit([0, 1, 2].map(|k| c[k] as i8 as f32 / 127.0)))
            .collect();
        let tris: Vec<[u16; 3]> = take(nt * 6)?
            .chunks(6)
            .map(|c| [0, 1, 2].map(|k| u16::from_le_bytes([c[k * 2], c[k * 2 + 1]])))
            .collect();
        if tris.iter().flatten().any(|&i| i as usize >= nv) {
            return None;
        }
        out.push(Piece {
            name,
            pos,
            nrm,
            tris,
        });
    }
    Some(out)
}

/// The pieces (none if the file couldn't be read: the ellipsoids stand in).
pub fn pieces() -> &'static [Piece] {
    static P: OnceLock<Vec<Piece>> = OnceLock::new();
    P.get_or_init(|| {
        parse(WOOD_BIN)
            .filter(|p| p.len() == piece::COUNT)
            .unwrap_or_default()
    })
}

/// Piece `i`, if there is one.
pub fn get(i: u8) -> Option<&'static Piece> {
    pieces().get(i as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pieces_are_all_there_in_their_order_and_light() {
        let p = pieces();
        assert_eq!(p.len(), piece::COUNT);
        let names: Vec<&str> = p.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names[piece::HEAD as usize], "head");
        assert_eq!(names[piece::FOREARM_R as usize], "forearm.R");
        assert_eq!(names[piece::FOOT_L as usize], "foot.L");
        let tris: usize = p.iter().map(|x| x.tris.len()).sum();
        assert!(tris < 15_000, "{tris} triangles");
        for x in p {
            // (each fills −1..1 each way)
            for k in 0..3 {
                let lo = x.pos.iter().map(|v| v[k]).fold(f32::MAX, f32::min);
                let hi = x.pos.iter().map(|v| v[k]).fold(f32::MIN, f32::max);
                assert!(lo < -0.99 && hi > 0.99, "{} {k}: {lo}..{hi}", x.name);
            }
        }
    }
}
