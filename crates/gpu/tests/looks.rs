//! How the canvas looks on screen for checking light and dark (grey, notan in 2 or 3 tones,
//! squint), the pixels being moved too, and quads scaled to device pixels. Skips without
//! Vulkan.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use krayumi_gpu::{Canvas, Error, FrameImage, Gpu, Quad, Renderer2d};

const PAPER: [f32; 4] = [246.0 / 255.0, 244.0 / 255.0, 239.0 / 255.0, 1.0];
const CORAL: [u8; 3] = [232, 73, 47];
const BLUE: [u8; 3] = [40, 90, 220];
const W: u32 = 256;
const H: u32 = 96;

fn gpu() -> Option<Gpu> {
    match Gpu::new() {
        Ok(g) => Some(g),
        Err(e @ (Error::NoLoader(_) | Error::NoDevice(_))) => {
            eprintln!("skipped: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

/// 256×96: rows 0–31 a grey ramp (x = its value), rows 32–95 coral (x < 128), blue
/// (128–199) and see-through (200 on).
fn picture() -> Vec<u8> {
    (0..W * H)
        .flat_map(|i| {
            let (x, y) = (i % W, i / W);
            if y < 32 {
                [x as u8, x as u8, x as u8, 255]
            } else if x < 128 {
                [CORAL[0], CORAL[1], CORAL[2], 255]
            } else if x < 200 {
                [BLUE[0], BLUE[1], BLUE[2], 255]
            } else {
                [0, 0, 0, 0]
            }
        })
        .collect()
}

fn luma(c: [u8; 3]) -> f32 {
    // (the blend modes' lightness, as the Color blend keeps it)
    0.3 * c[0] as f32 + 0.59 * c[1] as f32 + 0.11 * c[2] as f32
}

struct Shot(Vec<u8>, u32);

impl Shot {
    fn at(&self, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * self.1 + x) * 4) as usize;
        [self.0[i + 2], self.0[i + 1], self.0[i]]
    }
}

/// The picture drawn 1:1 (sharp) with `quad`'s look, over paper.
fn shot(gpu: &Gpu, r: &mut Renderer2d, canvas: &mut Canvas, quad: Quad) -> Shot {
    let frame = FrameImage::offscreen(gpu, W, H).unwrap();
    r.draw_layered(gpu, &frame, PAPER, &[quad], Some(canvas))
        .unwrap();
    Shot(gpu.read_back(&frame).unwrap(), W)
}

fn plain() -> Quad {
    Quad::canvas(
        [0.0, 0.0, W as f32, H as f32],
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        [W as f32, H as f32],
        [0.0; 4],
        true,
    )
}

fn near(a: [u8; 3], b: [u8; 3], tol: i32, what: &str) {
    for k in 0..3 {
        assert!(
            (a[k] as i32 - b[k] as i32).abs() <= tol,
            "{what}: {a:?}, wanted {b:?}"
        );
    }
}

#[test]
fn the_canvas_looks_grey_notan_and_squinted() {
    let Some(gpu) = gpu() else { return };
    let mut r = Renderer2d::new(&gpu).unwrap();
    let mut canvas = Canvas::new(&gpu, W, H).unwrap();
    canvas.upload_all(&picture());

    // as it is: no look is the same as before looks were there
    let before = shot(&gpu, &mut r, &mut canvas, plain());
    let none = shot(&gpu, &mut r, &mut canvas, plain().look(0, false));
    assert!(before.0 == none.0, "no look draws as before");
    assert_eq!(none.at(40, 64), CORAL);
    assert_eq!(none.at(164, 64), BLUE);
    assert_eq!(none.at(77, 16), [77, 77, 77]);
    near(
        none.at(240, 64),
        [246, 244, 239],
        0,
        "see-through shows paper",
    );

    // grey: equal channels, the blend modes' lightness (on the stored values)
    let grey = shot(&gpu, &mut r, &mut canvas, plain().look(1, false));
    for (x, c) in [(40, CORAL), (164, BLUE)] {
        let v = luma(c).round() as u8;
        near(grey.at(x, 64), [v, v, v], 1, "grey");
    }
    for x in [0, 1, 77, 128, 254, 255] {
        let v = x as u8;
        near(grey.at(x, 16), [v, v, v], 1, "a grey stays itself");
    }
    near(grey.at(240, 64), [246, 244, 239], 0, "grey: see-through");

    // notan in 2 tones: 0 below a half, 1 from it (SVG's discrete "0 1")
    let n2 = shot(&gpu, &mut r, &mut canvas, plain().look(2, false));
    for x in 0..W {
        let want = if x < 128 { 0 } else { 255 };
        assert_eq!(n2.at(x, 16), [want; 3], "notan 2 at {x}");
    }
    // coral's and blue's lightness are both under a half
    assert_eq!(n2.at(40, 64), [0; 3]);
    assert_eq!(n2.at(164, 64), [0; 3]);
    near(n2.at(240, 64), [246, 244, 239], 0, "notan: see-through");

    // notan in 3 tones: 0, 0.55, 1 in thirds ("0 0.55 1")
    let n3 = shot(&gpu, &mut r, &mut canvas, plain().look(3, false));
    let mid = (0.55f32 * 255.0).round() as u8;
    let mut tones = std::collections::BTreeSet::new();
    for x in 0..W {
        let v = n3.at(x, 16);
        assert!(v[0] == v[1] && v[1] == v[2], "notan 3 grey at {x}: {v:?}");
        tones.insert(v[0]);
        // (the thresholds, a third and two thirds, sit on 85 and 170: those two may fall
        // either way in floating point)
        if x != 85 && x != 170 {
            let want = if x < 85 {
                0
            } else if x < 170 {
                mid
            } else {
                255
            };
            assert_eq!(v[0], want, "notan 3 at {x}");
        }
    }
    assert_eq!(tones.into_iter().collect::<Vec<_>>(), vec![0, mid, 255]);
    // coral is 0.41 light: the middle tone
    assert_eq!(n3.at(40, 64), [mid; 3]);
    assert_eq!(n3.at(164, 64), [mid; 3]);

    // squint: an edge softens; flat parts keep their colour; see-through parts don't
    // darken what they soften into; the canvas's edge isn't faded with paper
    let sq = shot(&gpu, &mut r, &mut canvas, plain().look(0, true));
    near(sq.at(40, 64), CORAL, 1, "squint: flat coral");
    near(sq.at(164, 64), BLUE, 1, "squint: flat blue");
    near(sq.at(240, 64), [246, 244, 239], 0, "squint: far from paint");
    let edge = sq.at(127, 64);
    assert!(
        edge[0] > BLUE[0] + 30 && edge[0] < CORAL[0] - 30 && edge[2] > CORAL[2] + 30,
        "squint: the coral/blue edge is mixed: {edge:?}"
    );
    let soft = sq.at(202, 64);
    let paper = [246u8, 244, 239];
    assert!(
        soft != paper && soft != BLUE,
        "squint: blue's edge fades into the see-through: {soft:?}"
    );
    for k in 0..3 {
        assert!(
            soft[k] + 2 >= BLUE[k].min(paper[k]),
            "squint: no darkening at the see-through edge: {soft:?}"
        );
    }
    let corner = sq.at(0, 16);
    assert!(
        corner[0] < 30,
        "squint: the canvas's edge isn't mixed with paper: {corner:?}"
    );
    // the ramp's middle under squint and grey: still the ramp's value there
    let sqg = shot(&gpu, &mut r, &mut canvas, plain().look(1, true));
    let v = sqg.at(100, 16);
    assert!(v[0] == v[1] && v[1] == v[2], "squint + grey: grey {v:?}");
    assert!((v[0] as i32 - 100).abs() <= 3, "squint + grey: {v:?}");

    // squint over notan: notan first, then blurred (the current app's filter order), so
    // the black/white step is soft
    let sqn = shot(&gpu, &mut r, &mut canvas, plain().look(2, true));
    let step = sqn.at(128, 16);
    assert!(
        step[0] > 40 && step[0] < 215,
        "notan then squint: the step is soft: {step:?}"
    );
    let flat = sqn.at(30, 16);
    assert_eq!(flat, [0; 3], "notan then squint: far from the step");
}

/// The pixels being moved look as the canvas does (grey, notan), as a canvas quad of the
/// second picture and as a projective piece.
#[test]
fn the_pixels_being_moved_look_as_the_canvas() {
    let Some(gpu) = gpu() else { return };
    let mut r = Renderer2d::new(&gpu).unwrap();
    let (w, h) = (60u32, 30u32);
    let mut canvas = Canvas::new(&gpu, w, h).unwrap();
    canvas.upload_all(&vec![255; (w * h * 4) as usize]);
    let mut second = Canvas::new(&gpu, 10, 10).unwrap();
    second.upload_all(
        &(0..100)
            .flat_map(|_| [CORAL[0], CORAL[1], CORAL[2], 255])
            .collect::<Vec<u8>>(),
    );
    let v = luma(CORAL).round() as u8;
    for look in [0u8, 1] {
        let quads = [
            Quad::canvas(
                [0.0, 0.0, w as f32, h as f32],
                [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                [w as f32, h as f32],
                [0.0; 4],
                true,
            )
            .look(look, false),
            // at (5, 5)
            Quad::canvas(
                [0.0, 0.0, w as f32, h as f32],
                [1.0, 0.0, 0.0, 1.0, -5.0, -5.0],
                [10.0, 10.0],
                [0.0; 4],
                true,
            )
            .second()
            .look(look, false),
            // a projective piece at (35, 5)
            Quad::second_projective(
                [35.0, 5.0, 10.0, 10.0],
                [1.0, 0.0, -35.0, 0.0, 1.0, -5.0, 0.0, 0.0, 1.0],
                [0.0, 0.0, 10.0, 10.0],
                [10.0, 10.0],
                true,
            )
            .look(look, false),
        ];
        let frame = FrameImage::offscreen(&gpu, w, h).unwrap();
        r.draw_canvases(
            &gpu,
            &frame,
            PAPER,
            &quads,
            Some(&mut canvas),
            Some(&mut second),
        )
        .unwrap();
        let s = Shot(gpu.read_back(&frame).unwrap(), w);
        let want = if look == 0 { CORAL } else { [v; 3] };
        near(s.at(9, 9), want, 1, "the moved picture");
        near(s.at(39, 9), want, 1, "the projective piece");
        assert_eq!(s.at(25, 20), [255; 3], "the canvas");
    }
}

/// Quads given in logical pixels and scaled to device pixels (×2) land where the same
/// quads given in device pixels do: a projective piece (moved too) and a line.
#[test]
fn scaled_projective_pieces_and_lines_land_where_they_should() {
    let Some(gpu) = gpu() else { return };
    let mut r = Renderer2d::new(&gpu).unwrap();
    let (w, h) = (100u32, 60u32);
    let mut canvas = Canvas::new(&gpu, 4, 4).unwrap();
    canvas.upload_all(&[0; 64]);
    // 20×20: its left half coral, its right half blue
    let mut second = Canvas::new(&gpu, 20, 20).unwrap();
    second.upload_all(
        &(0..400u32)
            .flat_map(|i| {
                let c = if i % 20 < 10 { CORAL } else { BLUE };
                [c[0], c[1], c[2], 255]
            })
            .collect::<Vec<u8>>(),
    );
    let piece = |x: f32, y: f32| {
        Quad::second_projective(
            [x, y, 20.0, 20.0],
            [1.0, 0.0, -x, 0.0, 1.0, -y, 0.0, 0.0, 1.0],
            [0.0, 0.0, 20.0, 20.0],
            [20.0, 20.0],
            true,
        )
    };
    let quads = [
        // logical (10, 5) ×2: device (20, 10) to (60, 50)
        piece(10.0, 5.0).scaled(2.0),
        // moved by (2, 0), then ×2: device (64, 10)
        piece(30.0, 5.0).moved(2.0, 0.0).scaled(2.0),
        // a line from (5, 28) to (45, 28), 1 wide, ×2: device y 55–57, x 10–90
        Quad::segment((5.0, 28.0), (45.0, 28.0), 1.0, [0.0, 0.0, 0.0, 1.0]).scaled(2.0),
    ];
    let frame = FrameImage::offscreen(&gpu, w, h).unwrap();
    r.draw_canvases(
        &gpu,
        &frame,
        PAPER,
        &quads,
        Some(&mut canvas),
        Some(&mut second),
    )
    .unwrap();
    let s = Shot(gpu.read_back(&frame).unwrap(), w);
    assert_eq!(s.at(22, 20), CORAL, "piece: its left half");
    assert_eq!(s.at(38, 20), CORAL, "piece: its left half (×2)");
    assert_eq!(s.at(42, 20), BLUE, "piece: its right half");
    assert_eq!(s.at(58, 48), BLUE, "piece: its far corner");
    assert_eq!(s.at(18, 20), [246, 244, 239], "piece: nothing before it");
    assert_eq!(s.at(66, 20), CORAL, "moved piece: its left half");
    assert_eq!(s.at(86, 20), BLUE, "moved piece: its right half");
    assert_eq!(s.at(50, 56), [0, 0, 0], "the line, scaled");
}

/// #1151: a frosted panel over the canvas shows it blurred (coral's sharp edge with blue
/// turns into a blend under it) and tinted, and nothing changes outside it; with no canvas
/// it's its tint, solid.
#[test]
fn a_frosted_panel_blurs_and_tints_what_is_behind() {
    let Some(gpu) = gpu() else { return };
    let mut r = Renderer2d::new(&gpu).unwrap();
    let mut canvas = Canvas::new(&gpu, W, H).unwrap();
    canvas.upload_all(&picture());
    let frame = FrameImage::offscreen(&gpu, W, H).unwrap();
    // over the coral | blue edge at x 128, rows 40–90; a light tint at 30 %
    let panel = Quad::frosted(96.0, 40.0, 64.0, 50.0, [1.0, 1.0, 1.0, 0.3], 10.0).radius(8.0);
    r.draw_layered(&gpu, &frame, PAPER, &[plain(), panel], Some(&mut canvas))
        .unwrap();
    let s = Shot(gpu.read_back(&frame).unwrap(), W);
    // outside: as it was
    assert_eq!(s.at(40, 64), CORAL, "outside the panel");
    assert_eq!(s.at(190, 64), BLUE);
    // at the edge under it: neither coral nor blue, a mix of them (blurred), lightened
    let e = s.at(128, 64);
    assert!(e != CORAL && e != BLUE, "blurred at the edge: {e:?}");
    assert!(
        e[0] > BLUE[0] && e[2] > CORAL[2],
        "both colours in it: {e:?}"
    );
    // well inside the coral part under it: coral, tinted lighter
    let c = s.at(104, 64);
    assert!(
        c[1] > CORAL[1] + 20 && c[2] > CORAL[2] + 20,
        "tinted: {c:?}"
    );
    // no canvas drawn: the tint, solid
    let frame2 = FrameImage::offscreen(&gpu, W, H).unwrap();
    let alone = Quad::frosted(10.0, 10.0, 40.0, 40.0, [0.2, 0.4, 0.8, 0.5], 10.0);
    r.draw(&gpu, &frame2, PAPER, &[alone]).unwrap();
    let s2 = Shot(gpu.read_back(&frame2).unwrap(), W);
    near(s2.at(30, 30), [51, 102, 204], 2, "solid tint");
}

/// The canvas's edge under a frosted panel is blurred as the drawing is: a soft fade, no
/// hard line across the panel.
#[test]
fn the_canvas_edge_is_soft_under_a_frosted_panel() {
    let Some(gpu) = gpu() else { return };
    let mut r = Renderer2d::new(&gpu).unwrap();
    let (cw, ch) = (W / 2, H);
    let mut canvas = Canvas::new(&gpu, cw, ch).unwrap();
    canvas.upload_all(&vec![255u8; (cw * ch * 4) as usize]);
    let frame = FrameImage::offscreen(&gpu, W, H).unwrap();
    // the canvas fills the frame's left half; a dark panel lies across its right edge
    let sheet = Quad::canvas(
        [0.0, 0.0, W as f32, H as f32],
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        [cw as f32, ch as f32],
        PAPER,
        false,
    );
    let e = cw as f32;
    let panel = Quad::frosted(e - 50.0, 20.0, 100.0, 60.0, [0.1, 0.1, 0.12, 0.8], 12.0);
    r.draw_layered(&gpu, &frame, PAPER, &[sheet, panel], Some(&mut canvas))
        .unwrap();
    let s = Shot(gpu.read_back(&frame).unwrap(), W);
    let row: Vec<i32> = (cw - 40..cw + 40).map(|x| s.at(x, 50)[0] as i32).collect();
    assert!(row[0] > row[79] + 8, "the paper shows through: {row:?}");
    let step = row.windows(2).map(|p| (p[0] - p[1]).abs()).max().unwrap();
    assert!(step <= 3, "no hard line: {step} in {row:?}");
}

/// #1167: a dark menu frosted over white paper stays dark (its words, light grey, stay
/// readable): the drawing is a hint in what shows through, not the paper at full strength;
/// and drawn for a screen at twice the scale it's the same (its fade isn't a length).
#[test]
fn a_dark_frosted_menu_over_white_paper_stays_dark() {
    let Some(gpu) = gpu() else { return };
    let mut r = Renderer2d::new(&gpu).unwrap();
    let mut canvas = Canvas::new(&gpu, W, H).unwrap();
    canvas.upload_all(&vec![255u8; (W * H * 4) as usize]);
    let dark = [0.11, 0.11, 0.13, 1.0];
    let tint = [dark[0], dark[1], dark[2], 0.8];
    for scale in [1.0f32, 2.0] {
        let frame = FrameImage::offscreen(&gpu, W, H).unwrap();
        let menu = Quad::frosted(
            40.0 / scale,
            20.0 / scale,
            120.0 / scale,
            60.0 / scale,
            tint,
            12.0,
        )
        .radius(10.0)
        .scaled(scale);
        r.draw_layered(&gpu, &frame, PAPER, &[plain(), menu], Some(&mut canvas))
            .unwrap();
        let s = Shot(gpu.read_back(&frame).unwrap(), W);
        let c = s.at(100, 50);
        assert!(
            c.iter().all(|&v| v < 60),
            "dark over white paper at scale {scale}: {c:?}"
        );
        assert_eq!(s.at(10, 10), [255, 255, 255], "the paper outside it");
    }
}
