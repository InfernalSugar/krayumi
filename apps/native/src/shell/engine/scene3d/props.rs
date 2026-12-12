//! The starter set: props, a room and a street block made here, from boxes, in metres (y
//! up, standing on y = 0, facing +z), so they're Krayumi's own and free to use anywhere.

use crate::shell::engine::paint3d::mesh::Mesh;

/// The built-in props: id and name.
pub const BUILTIN: [(&str, &str); 7] = [
    ("chair", "Chair"),
    ("table", "Table"),
    ("stool", "Stool"),
    ("shelf", "Shelf"),
    ("box", "Box"),
    ("room", "Room"),
    ("street", "Street"),
];

/// A box from `lo` to `hi`, its faces flat (each its own normal).
fn cuboid(m: &mut Mesh, lo: [f32; 3], hi: [f32; 3]) {
    let c = |x: usize, y: usize, z: usize| {
        [
            if x == 0 { lo[0] } else { hi[0] },
            if y == 0 { lo[1] } else { hi[1] },
            if z == 0 { lo[2] } else { hi[2] },
        ]
    };
    // (each face: four corners round it, outward by the right hand)
    let faces: [([usize; 12], [f32; 3]); 6] = [
        ([1, 0, 0, 1, 1, 0, 1, 1, 1, 1, 0, 1], [1.0, 0.0, 0.0]),
        ([0, 0, 1, 0, 1, 1, 0, 1, 0, 0, 0, 0], [-1.0, 0.0, 0.0]),
        ([0, 1, 0, 0, 1, 1, 1, 1, 1, 1, 1, 0], [0.0, 1.0, 0.0]),
        ([0, 0, 1, 0, 0, 0, 1, 0, 0, 1, 0, 1], [0.0, -1.0, 0.0]),
        ([0, 0, 1, 1, 0, 1, 1, 1, 1, 0, 1, 1], [0.0, 0.0, 1.0]),
        ([1, 0, 0, 0, 0, 0, 0, 1, 0, 1, 1, 0], [0.0, 0.0, -1.0]),
    ];
    for (k, n) in faces {
        let q: Vec<[f32; 3]> = (0..4)
            .map(|i| c(k[i * 3], k[i * 3 + 1], k[i * 3 + 2]))
            .collect();
        for i in [0, 1, 2, 0, 2, 3] {
            m.pos.push(q[i]);
            m.nrm.push(n);
            m.uv.push([0.0, 0.0]);
        }
    }
}

/// A box centred on (x, z), standing on `y0`, `w` × `h` × `d`.
fn block(m: &mut Mesh, x: f32, y0: f32, z: f32, w: f32, h: f32, d: f32) {
    cuboid(
        m,
        [x - w / 2.0, y0, z - d / 2.0],
        [x + w / 2.0, y0 + h, z + d / 2.0],
    );
}

/// Four legs under a top `w` × `d`, `h` tall, `t` thick.
fn legs(m: &mut Mesh, w: f32, d: f32, h: f32, t: f32) {
    for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        block(m, sx * (w / 2.0 - t), 0.0, sz * (d / 2.0 - t), t, h, t);
    }
}

/// A built-in prop's mesh (None: no such prop).
pub fn mesh(id: &str) -> Option<Mesh> {
    let mut m = Mesh::default();
    match id {
        "chair" => {
            legs(&mut m, 0.44, 0.44, 0.44, 0.04);
            block(&mut m, 0.0, 0.44, 0.0, 0.46, 0.04, 0.46);
            // the back: two posts and a rail
            for sx in [-1.0, 1.0] {
                block(&mut m, sx * 0.2, 0.48, -0.2, 0.04, 0.46, 0.04);
            }
            block(&mut m, 0.0, 0.72, -0.2, 0.44, 0.2, 0.03);
        }
        "table" => {
            legs(&mut m, 1.2, 0.8, 0.72, 0.06);
            block(&mut m, 0.0, 0.72, 0.0, 1.3, 0.04, 0.85);
        }
        "stool" => {
            legs(&mut m, 0.34, 0.34, 0.62, 0.035);
            block(&mut m, 0.0, 0.62, 0.0, 0.38, 0.04, 0.38);
            block(&mut m, 0.0, 0.22, 0.0, 0.32, 0.02, 0.32);
        }
        "shelf" => {
            let (w, h, d) = (0.9, 1.9, 0.32);
            for sx in [-1.0, 1.0] {
                block(&mut m, sx * (w / 2.0 - 0.01), 0.0, 0.0, 0.02, h, d);
            }
            block(&mut m, 0.0, 0.0, -d / 2.0 + 0.005, w, h, 0.01);
            for k in 0..=5 {
                block(
                    &mut m,
                    0.0,
                    k as f32 * (h - 0.02) / 5.0,
                    0.0,
                    w - 0.04,
                    0.02,
                    d,
                );
            }
        }
        "box" => block(&mut m, 0.0, 0.0, 0.0, 0.5, 0.5, 0.5),
        "room" => {
            // 5 m × 4 m, 2.7 m high, open towards +z (where the camera looks in from): a
            // window in the back wall and a door in the left one
            let (w, d, h, t) = (5.0, 4.0, 2.7, 0.1);
            block(&mut m, 0.0, -t, 0.0, w, t, d);
            // the back wall round a window 1.4 wide, from 0.9 to 2.1 up
            let bz = -d / 2.0;
            block(&mut m, -1.65, 0.0, bz, 1.7, h, t);
            block(&mut m, 1.65, 0.0, bz, 1.7, h, t);
            block(&mut m, 0.0, 0.0, bz, 1.6, 0.9, t);
            block(&mut m, 0.0, 2.1, bz, 1.6, h - 2.1, t);
            // the left wall round a door 0.9 wide, 2.1 high
            let lx = -w / 2.0;
            block(&mut m, lx, 0.0, -1.2, t, h, 1.6);
            block(&mut m, lx, 0.0, 1.25, t, h, 1.5);
            block(&mut m, lx, 2.1, 0.05, t, h - 2.1, 0.9);
            // the right wall
            block(&mut m, w / 2.0, 0.0, 0.0, t, h, d);
        }
        "street" => {
            // a road 7 m wide running away along −z, pavements, and buildings either side
            let len = 40.0;
            block(&mut m, 0.0, -0.05, -len / 2.0, 7.0, 0.05, len);
            for sx in [-1.0, 1.0] {
                block(&mut m, sx * 4.75, 0.0, -len / 2.0, 2.5, 0.15, len);
            }
            // (heights and widths from a fixed list, so the block is always the same)
            let heights = [9.0, 14.0, 7.5, 12.0, 18.0, 10.5, 8.0, 15.0];
            let widths = [6.0, 5.0, 7.0, 4.5, 6.5, 5.5, 5.0, 6.0];
            for (side, sx) in [-1.0f32, 1.0].into_iter().enumerate() {
                let mut z = 0.0;
                for k in 0..widths.len() {
                    let i = (k + side * 3) % widths.len();
                    let bw = widths[i];
                    block(
                        &mut m,
                        sx * 11.0,
                        0.0,
                        z - bw / 2.0,
                        8.0,
                        heights[i],
                        bw - 0.3,
                    );
                    z -= bw;
                    if z < -len {
                        break;
                    }
                }
            }
        }
        _ => return None,
    }
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_is_closed_boxes_standing_on_the_ground() {
        for (id, _) in BUILTIN {
            let m = mesh(id).unwrap();
            assert!(!m.pos.is_empty() && m.pos.len().is_multiple_of(3), "{id}");
            assert_eq!(m.pos.len(), m.nrm.len());
            let lowest = m.pos.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
            assert!(lowest > -0.2 && lowest <= 0.0, "{id}: {lowest}");
            // faces turn outward: each triangle's winding agrees with its normal
            for t in m
                .pos
                .as_chunks::<3>()
                .0
                .iter()
                .zip(m.nrm.as_chunks::<3>().0.iter())
            {
                let (p, n) = t;
                let e1 = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
                let e2 = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
                let c = [
                    e1[1] * e2[2] - e1[2] * e2[1],
                    e1[2] * e2[0] - e1[0] * e2[2],
                    e1[0] * e2[1] - e1[1] * e2[0],
                ];
                let d = c[0] * n[0][0] + c[1] * n[0][1] + c[2] * n[0][2];
                assert!(d > 0.0, "{id}: a face turned inward");
            }
        }
        assert!(mesh("nope").is_none());
    }
}
