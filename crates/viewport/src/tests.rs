//! The pyramid and the view: tiles anywhere, their smaller copies, views at any zoom, and
//! the issue's bar (hundreds of drawings far apart stay quick to pan and zoom).

use super::*;

/// A tile of one colour (straight RGBA8).
fn solid(c: [u8; 4]) -> Vec<u8> {
    c.iter().copied().cycle().take(TILE_BYTES).collect()
}

fn px(out: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [out[i], out[i + 1], out[i + 2], out[i + 3]]
}

const WHITE: [u8; 3] = [255, 255, 255];

#[test]
fn tiles_anywhere_and_empty_ones_take_no_room() {
    let mut p = Pyramid::new();
    p.set_tile((-1_000_000, 5), Some(&solid([255, 0, 0, 255])));
    p.set_tile((3, -7), Some(&solid([0, 0, 0, 0])));
    assert_eq!(p.drawn(), 1, "a see-through tile isn't kept");
    assert_eq!(p.tile((-1_000_000, 5)).unwrap()[..4], [255, 0, 0, 255]);
    p.set_tile((-1_000_000, 5), None);
    assert_eq!(p.drawn(), 0);
    assert!(p.bounds().is_none());
}

#[test]
fn each_level_is_the_average_of_the_four_below() {
    let mut p = Pyramid::new();
    // black and white side by side, two tiles each way: grey at level 1, one tile
    p.set_tile((0, 0), Some(&solid([0, 0, 0, 255])));
    p.set_tile((1, 0), Some(&solid([255, 255, 255, 255])));
    p.update();
    assert!(!p.is_stale());
    let l1 = &p.levels[1][&(0, 0)];
    // (left half from the black tile, right from the white)
    assert_eq!(l1[3], 255);
    assert_eq!(l1[0], 0);
    assert_eq!(l1[(TILE / 2 + 1) * 4], 255);
    // the bottom half: nothing below there
    assert_eq!(l1[((TILE / 2 + 1) * TILE) * 4 + 3], 0);
    // half-transparent paint stays its colour, not darker (premultiplied averages)
    let mut q = Pyramid::new();
    q.set_tile((0, 0), Some(&solid([200, 40, 40, 128])));
    q.update();
    let t = &q.levels[3][&(0, 0)];
    let a = t[3] as u32;
    let r = t[0] as u32 * 255 / a.max(1);
    assert!((195..=205).contains(&r), "red stays red: {r}");
    // every level up to the top has it
    assert!(q.levels[LEVELS].contains_key(&(0, 0)));
}

#[test]
fn a_tile_gone_takes_its_copies_with_it() {
    let mut p = Pyramid::new();
    p.set_tile((10, 10), Some(&solid([0, 0, 0, 255])));
    p.update();
    p.set_tile((10, 10), None);
    p.update();
    assert!(p.levels.iter().all(HashMap::is_empty));
    assert_eq!(p.bytes(), 0);
}

#[test]
fn views_show_the_right_pixels_at_any_zoom() {
    let mut p = Pyramid::new();
    p.set_tile((0, 0), Some(&solid([255, 0, 0, 255])));
    p.set_tile((-2, 0), Some(&solid([0, 0, 255, 255])));
    p.update();
    let (w, h) = (200u32, 100u32);
    let mut out = vec![0u8; (w * h * 4) as usize];
    // 1:1, the middle on the red tile's middle
    let v = View {
        cx: 32.0,
        cy: 32.0,
        zoom: 1.0,
        w,
        h,
    };
    p.render(&v, WHITE, &mut out);
    assert_eq!(px(&out, w, 100, 50), [255, 0, 0, 255]);
    // 40 px left of the middle is x = -8: paper (the blue tile is at -128..-64)
    assert_eq!(px(&out, w, 60, 50), [255, 255, 255, 255]);
    // zoomed in 64× (6400 %): one red pixel fills the screen
    let v = View { zoom: 64.0, ..v };
    p.render(&v, WHITE, &mut out);
    assert!(out.chunks(4).all(|q| q == [255, 0, 0, 255]));
    // zoomed out to 1 %: both tiles are a pixel or so near the middle, the rest paper
    let v = View {
        cx: 0.0,
        cy: 0.0,
        zoom: 0.01,
        ..v
    };
    assert_eq!(v.level(), 6);
    p.render(&v, WHITE, &mut out);
    let inked = out.chunks(4).filter(|q| q[..3] != WHITE).count();
    assert!((1..=6).contains(&inked), "{inked}");
}

#[test]
fn views_move_and_zoom_about_a_point() {
    let v = View {
        cx: 0.0,
        cy: 0.0,
        zoom: 1.0,
        w: 800,
        h: 600,
    };
    let at = v.to_doc(600.0, 100.0);
    let z = v.zoomed_at(4.0, 600.0, 100.0);
    let at2 = z.to_doc(600.0, 100.0);
    assert!(
        (at.0 - at2.0).abs() < 1e-6 && (at.1 - at2.1).abs() < 1e-6,
        "the point stays put"
    );
    assert_eq!(z.zoom, 4.0);
    assert_eq!(z.zoomed_at(1e6, 0.0, 0.0).zoom, ZOOM_MAX);
    assert_eq!(z.zoomed_at(1e-9, 0.0, 0.0).zoom, ZOOM_MIN);
    let p = v.panned(100.0, -50.0);
    assert_eq!((p.cx, p.cy), (-100.0, 50.0));
    let (sx, sy) = v.to_screen(at.0, at.1);
    assert!((sx - 600.0).abs() < 1e-3 && (sy - 100.0).abs() < 1e-3);
    let f = View::fitting((-1000.0, -500.0, 1000.0, 500.0), 800, 600);
    assert!((f.zoom - 0.36).abs() < 1e-3 && f.cx == 0.0);
}

#[test]
fn bounds_follow_what_is_drawn() {
    let mut p = Pyramid::new();
    p.set_tile((-3, 2), Some(&solid([0, 0, 0, 255])));
    p.set_tile((5, -1), Some(&solid([0, 0, 0, 255])));
    assert_eq!(p.bounds(), Some((-192.0, -64.0, 384.0, 192.0)));
    p.set_tile((5, -1), None);
    assert_eq!(p.bounds(), Some((-192.0, 128.0, -128.0, 192.0)));
}

#[test]
fn layers_flatten_the_normal_way() {
    let mut d = solid([0, 0, 255, 255]);
    over(&mut d, &solid([255, 0, 0, 255]), 0.5);
    assert_eq!(&d[..4], &[128, 0, 128, 255]);
    let mut e = solid([0, 0, 0, 0]);
    over(&mut e, &solid([10, 20, 30, 255]), 1.0);
    assert_eq!(&e[..4], &[10, 20, 30, 255]);
}

/// The issue's bar: a sketchbook with hundreds of drawings spread far apart stays fast to
/// pan and zoom, and holds only what's drawn.
#[test]
fn hundreds_of_drawings_far_apart_stay_quick() {
    let mut p = Pyramid::new();
    // 400 drawings, each 8 × 8 tiles (512 px square), up to 400,000 px apart
    let mut n = 0;
    for d in 0..400i32 {
        let (ox, oy) = ((d * 7919) % 6000 - 3000, (d * 104_729) % 6000 - 3000);
        for ty in 0..8 {
            for tx in 0..8 {
                let c = [(d * 37) as u8, (tx * 30) as u8, (ty * 30) as u8, 255];
                p.set_tile((ox + tx, oy + ty), Some(&solid(c)));
                n += 1;
            }
        }
    }
    let t = std::time::Instant::now();
    p.update();
    let built = t.elapsed();
    assert_eq!(p.drawn(), n);
    // (the copies above add a third for one big drawing, up to about two thirds when
    // small drawings lie far apart: each keeps a copy at every level up)
    assert!(
        p.bytes() < n * TILE_BYTES * 2,
        "{} vs {}",
        p.bytes(),
        n * TILE_BYTES
    );
    let (w, h) = (2560u32, 1440u32);
    let mut out = vec![0u8; (w * h * 4) as usize];
    let b = p.bounds().unwrap();
    let mut worst = std::time::Duration::ZERO;
    // all of it, then closer and closer, and panning across at each zoom
    let mut v = View::fitting(b, w, h);
    for _ in 0..10 {
        for k in 0..5 {
            let pv = v.panned(k as f32 * 300.0, k as f32 * 200.0);
            let t = std::time::Instant::now();
            p.render(&pv, WHITE, &mut out);
            worst = worst.max(t.elapsed());
        }
        v = v.zoomed_at(2.5, w as f32 / 2.0, h as f32 / 2.0);
    }
    let bar = if cfg!(debug_assertions) { 2_000 } else { 50 };
    assert!(worst.as_millis() < bar, "the slowest view took {worst:?}");
    eprintln!("{n} tiles: pyramid made in {built:?}; slowest 2560×1440 view {worst:?}");
}

#[test]
fn edge_cases_hold() {
    // a default pyramid works as a new one
    let mut d = Pyramid::default();
    d.update();
    d.set_tile((i32::MAX, i32::MAX), Some(&solid([1, 2, 3, 255])));
    d.update();
    let b = d.bounds().unwrap();
    assert!(b.2 > b.0 && b.3 > b.1, "no overflow at the far corner");
    d.set_tile((i32::MIN, i32::MIN), Some(&solid([1, 2, 3, 255])));
    d.update();
    // the deepest level used at 1 % is there
    let v = View {
        cx: 0.0,
        cy: 0.0,
        zoom: ZOOM_MIN,
        w: 10,
        h: 10,
    };
    assert!(v.level() <= LEVELS);
}
