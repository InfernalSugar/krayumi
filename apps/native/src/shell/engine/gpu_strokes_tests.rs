//! Strokes painted on the GPU against the painter's own, pixel for pixel: the same stroke with
//! the same brush, once painted by the painter and once by the GPU (its dabs worked out by the
//! painter, painted into the compositor's tiles, read back when it ends). Needs a GPU: skipped
//! without one (as on CI).
//!
//! `every_library_brush_paints_the_same_on_the_gpu` (ignored: a few minutes) goes through
//! every brush in the library and says how far each is from the CPU's and how long each took.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use krayumi_gpu::{Compositor, Gpu};

use super::*;
use super::{Phase, Sample};
use crate::state::{State, Tool};

/// Not multiples of 64: the right and bottom tiles are cut, and strokes run off the canvas.
/// A layer's tiles: each position and its pixels, row by row.
type Tiles = Vec<((i32, i32), Vec<[u16; 4]>)>;

const W: u32 = 1000;
const H: u32 = 600;

fn gpu() -> Option<Rc<Gpu>> {
    match Gpu::new() {
        Ok(g) => Some(Rc::new(g)),
        Err(err) => {
            eprintln!("skipped: no GPU ({err})");
            None
        }
    }
}

/// A fresh engine (and the GPU painting its strokes, when given).
fn engine(gpu: Option<&Rc<Gpu>>) -> (Engine, State) {
    let mut s = State::demo();
    s.sheet.demo = false;
    s.frame = 0;
    s.onion = false;
    s.tool = Tool::Brush;
    // (editable strokes are seeded afresh each time: the same stroke twice wouldn't be)
    s.settings.editable_strokes = 0;
    let mut e = Engine::new(W, H);
    frames::tick(&mut e, &mut s, Instant::now());
    if let Some(g) = gpu {
        let comp = Compositor::new(g, W, H, brush::srgb_table(), 128 << 20).expect("compositor");
        let link = GpuLink {
            gpu: g.clone(),
            comp: Rc::new(RefCell::new(Some(comp))),
        };
        e.gpu_link = Some(link.clone());
        frame(&mut e, &s);
    }
    (e, s)
}

/// A frame made, as the shell makes one (the GPU paints what's waiting).
fn frame(e: &mut Engine, s: &State) {
    e.pen_flush();
    let Some(link) = e.gpu_link.clone() else {
        frames::picture(e, s);
        return;
    };
    let mut c = link.comp.borrow_mut();
    let comp = c.as_mut().unwrap();
    let on = matches!(
        frames::gpu::picture(e, s, &link.gpu, comp),
        frames::gpu::Pic::Gpu(_)
    );
    assert!(on, "the GPU makes the picture");
    comp.composite_pending(&link.gpu).unwrap();
    drop(c);
    // (a stroke that ended without waiting: its last tiles, read with that frame, in)
    e.gpu_late_now();
}

thread_local! {
    /// where test strokes start (x): off the canvas's left edge, unless a test says
    static START: std::cell::Cell<f32> = const { std::cell::Cell::new(-30.0) };
    /// how far test strokes go (x)
    static LEN: std::cell::Cell<f32> = const { std::cell::Cell::new(W as f32 + 10.0) };
    /// how many samples test strokes have
    static STEPS: std::cell::Cell<u32> = const { std::cell::Cell::new(140) };
}

/// A stroke across the canvas and off its left edge: waves, pressure rising and falling,
/// the pen tilting; a frame made every few samples, as the pen's samples come.
fn stroke(e: &mut Engine, s: &State, y: f32, frames_too: bool) {
    let n = STEPS.with(|c| c.get());
    let at = |i: u32| {
        let u = i as f32 / (n - 1) as f32;
        let x = START.with(|c| c.get()) + u * LEN.with(|c| c.get());
        let yy = y + (u * 9.0).sin() * 40.0;
        let p = 0.15 + 0.8 * (u * std::f32::consts::PI).sin();
        (x, yy, p, ((u * 4.0).sin() * 0.5, 0.3))
    };
    let (x, yy, p, t) = at(0);
    e.down(s, x, yy, p, t, 0);
    for i in 1..n {
        let (x, yy, p, t) = at(i);
        e.moved(x, yy, p, t, i * 4);
        if frames_too && i % 4 == 0 {
            frame(e, s);
        }
    }
    ON_GPU.with(|c| c.set(e.painter.stroke_on_gpu()));
    e.up();
}

thread_local! {
    /// Whether the GPU painted the last stroke [`stroke`] drew.
    static ON_GPU: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Smudging brush `id` at `size` times its size, painted by the painter and by the GPU (with
/// frames as it's drawn, as the window makes them): pixels off by more than a level, of how
/// many painted, and whether the GPU's stroke was the GPU's.
fn big_smudge(g: &Rc<Gpu>, id: &str, size: f32) -> (usize, usize, bool, bool) {
    let run = |gpu: Option<&Rc<Gpu>>| {
        hokusai::brushmodes::reset_get_color_rng();
        let (mut e, mut s) = engine(gpu);
        brushes::pick(&mut s, id);
        s.brush_scale *= size;
        // (a stroke under it to smudge)
        let under = s.paint_brush().to_string();
        brushes::pick(&mut s, "deevad-2b-pencil");
        stroke(&mut e, &s, H as f32 * 0.45, gpu.is_some());
        brushes::pick(&mut s, &under);
        stroke(&mut e, &s, H as f32 * 0.5, gpu.is_some());
        frame(&mut e, &s);
        (tiles(&e), ON_GPU.with(|c| c.get()))
    };
    let (c, _) = run(None);
    let (gp, on) = run(Some(g));
    let (_, over, painted) = apart(&c, &gp);
    (over, painted, on, at_edge(&c))
}

/// The active layer's tiles (the canvas's, and those off it a stroke reached).
fn tiles(e: &Engine) -> Tiles {
    let id = e.painter.active_layer();
    let mut t: Vec<_> = e
        .painter
        .layer_tiles(id)
        .into_iter()
        .map(|(k, px)| (k, px.iter().flatten().copied().collect::<Vec<_>>()))
        .filter(|(_, px)| px.iter().any(|p| p[3] != 0))
        .collect();
    t.sort_by_key(|x| x.0);
    t
}

/// Whether paint reaches the canvas's edge (or beyond).
fn at_edge(t: &Tiles) -> bool {
    let (w, h) = (W as i32, H as i32);
    t.iter().any(|((tx, ty), px)| {
        px.iter().enumerate().any(|(i, p)| {
            let (x, y) = (tx * 64 + (i % 64) as i32, ty * 64 + (i / 64) as i32);
            p[3] > 0 && (x <= 0 || y <= 0 || x >= w - 1 || y >= h - 1)
        })
    })
}

/// How far apart: the most a channel differs (fix15), and how many pixels differ by more
/// than a level of 8 bits (128 in fix15).
fn apart(a: &Tiles, b: &Tiles) -> (u16, usize, usize) {
    let blank = vec![[0u16; 4]; 64 * 64];
    let mut keys: Vec<(i32, i32)> = a.iter().chain(b).map(|t| t.0).collect();
    keys.sort();
    keys.dedup();
    let get = |v: &Tiles, k| {
        v.iter()
            .find(|t| t.0 == k)
            .map(|t| t.1.clone())
            .unwrap_or_else(|| blank.clone())
    };
    let (mut most, mut over, mut painted) = (0u16, 0usize, 0usize);
    for k in keys {
        let (pa, pb) = (get(a, k), get(b, k));
        for (x, y) in pa.iter().zip(&pb) {
            painted += (x[3] > 0 || y[3] > 0) as usize;
            let d = (0..4).map(|c| x[c].abs_diff(y[c])).max().unwrap();
            if d > 128 && std::env::var_os("KRAYUMI_SHOW_DIFF").is_some() {
                eprintln!("  {k:?}: cpu {x:?} gpu {y:?}");
            }
            most = most.max(d);
            over += (d > 128) as usize;
        }
    }
    (most, over, painted)
}

/// A brush's stroke both ways: (CPU tiles, GPU tiles, CPU ms, GPU ms: the engine's time for
/// the stroke, frames apart).
fn both(g: &Rc<Gpu>, id: &str, eraser_over: bool) -> (Tiles, Tiles, f64, f64) {
    both_at(g, id, eraser_over, None)
}

/// [`both`] with the brush at `size` times its size (None: as picked, or `SIZE`).
fn both_at(
    g: &Rc<Gpu>,
    id: &str,
    eraser_over: bool,
    size: Option<f32>,
) -> (Tiles, Tiles, f64, f64) {
    let run = |gpu: Option<&Rc<Gpu>>| {
        // (smudging brushes' random reads: the same each time)
        hokusai::brushmodes::reset_get_color_rng();
        let (mut e, mut s) = engine(gpu);
        brushes::pick(&mut s, id);
        if let Some(k) = std::env::var("SIZE")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
        {
            s.brush_scale = k;
        }
        if let Some(k) = size {
            s.brush_scale *= k;
        }
        let t = Instant::now();
        stroke(&mut e, &s, H as f32 * 0.5, false);
        if eraser_over {
            s.tool = Tool::Eraser;
            stroke(&mut e, &s, H as f32 * 0.55, false);
        }
        let ms = t.elapsed().as_secs_f64() * 1e3;
        frame(&mut e, &s);
        (tiles(&e), ms, e.painter.stroke_on_gpu())
    };
    let (c, cms, _) = run(None);
    let (gp, gms, _) = run(Some(g));
    (c, gp, cms, gms)
}

/// Whether the painter paints a brush's stroke the same twice (smudging brushes sample the
/// canvas with a generator that carries on from stroke to stroke: not repeatable).
fn repeatable(id: &str) -> bool {
    let run = || {
        hokusai::brushmodes::reset_get_color_rng();
        let (mut e, mut s) = engine(None);
        brushes::pick(&mut s, id);
        stroke(&mut e, &s, H as f32 * 0.5, false);
        frame(&mut e, &s);
        tiles(&e)
    };
    run() == run()
}

#[test]
fn a_stroke_painted_on_the_gpu_is_the_painters_own() {
    let Some(g) = gpu() else { return };
    // round and soft, a pencil, ink, a textured tip (the hair), watercolour (spectral paint),
    // a grain, the eraser over a stroke
    for (id, eraser) in [
        ("deevad-2b-pencil", false),
        ("pencilpilot-hair-strands", false),
        ("deevad-2b-pencil", true),
    ] {
        if !brushes::exists(id) {
            continue;
        }
        let (c, gp, cms, gms) = both(&g, id, eraser);
        let (most, over, painted) = apart(&c, &gp);
        eprintln!(
            "{id}{}: {painted} px painted, {over} off by more than a level, at most {most}; \
             CPU {cms:.1} ms, GPU {gms:.1} ms",
            if eraser { " + eraser" } else { "" }
        );
        assert!(
            painted > if eraser { 50 } else { 500 },
            "{id}: the stroke painted"
        );
        assert!(
            over * 1000 <= painted,
            "{id}: {over} of {painted} pixels differ by more than a level"
        );
    }
}

#[test]
fn the_gpu_shows_the_stroke_while_it_is_painted_and_undo_takes_it_back() {
    let Some(g) = gpu() else { return };
    let (mut e, s) = engine(Some(&g));
    stroke(&mut e, &s, 150.0, true);
    // (the next frame: tiles new to the drawing are shown from it on)
    frame(&mut e, &s);
    assert!(!tiles(&e).is_empty(), "the stroke landed in the painter");
    // the GPU's picture is the painter's
    let link = e.gpu_link.clone().unwrap();
    let gp = link
        .comp
        .borrow_mut()
        .as_mut()
        .unwrap()
        .read_back(&g)
        .unwrap();
    super::frames::catch_up(&mut e, &s);
    e.frames.full = true;
    frames::picture(&mut e, &s);
    let cp = e.painter.rgba().to_vec();
    let most = gp
        .iter()
        .zip(&cp)
        .enumerate()
        .filter(|(i, _)| i % 4 != 3)
        .map(|(_, (a, b))| a.abs_diff(*b))
        .max()
        .unwrap();
    assert!(
        most <= 2,
        "the GPU's picture differs from the painter's by {most}"
    );
    // undo: gone from both
    e.apply(&mut s.clone(), &crate::state::Action::Undo);
    frame(&mut e, &s);
    assert!(tiles(&e).is_empty(), "undo took the stroke back");
    let gp = link
        .comp
        .borrow_mut()
        .as_mut()
        .unwrap()
        .read_back(&g)
        .unwrap();
    assert!(
        gp.chunks(4).all(|p| p[0] > 250 && p[1] > 250 && p[2] > 250),
        "undo took the stroke off the GPU's picture"
    );
}

#[test]
#[ignore = "every brush in the library: a few minutes"]
fn every_library_brush_paints_the_same_on_the_gpu() {
    let Some(g) = gpu() else { return };
    // (inside the canvas, the brush's reach too: smudging reads what's there, and paint off
    // the canvas is the painter's only)
    START.with(|c| c.set(250.0));
    LEN.with(|c| c.set(500.0));
    let only: Option<Vec<String>> = std::env::var("KRAYUMI_BRUSHES")
        .ok()
        .map(|v| v.split(',').map(String::from).collect());
    if let Some(x) = std::env::var("START").ok().and_then(|v| v.parse().ok()) {
        START.with(|c| c.set(x));
    }
    if let Some(n) = std::env::var("STEPS").ok().and_then(|v| v.parse().ok()) {
        STEPS.with(|c| c.set(n));
    }
    let mut bad = Vec::new();
    let (mut cpu_ms, mut gpu_ms) = (0.0, 0.0);
    let mut worst: Vec<(f64, String)> = Vec::new();
    let (mut n, mut unrepeatable) = (0, 0);
    for b in brushes::brushes() {
        if only
            .as_ref()
            .is_some_and(|o| !o.iter().any(|x| b.id.contains(x.as_str())))
        {
            continue;
        }
        let (mut c, mut gp, cms, gms) = both(&g, b.id, false);
        let (mut most, mut over, mut painted) = apart(&c, &gp);
        n += 1;
        // (paint up to the canvas's edge: smudging there reads paint off the canvas, which
        // the painter keeps and the GPU doesn't have; again at half the size)
        if over * 1000 > painted.max(1) && at_edge(&c) {
            eprintln!(
                "  {}: reaches the canvas's edge, again at half the size",
                b.id
            );
            (c, gp, _, _) = both_at(&g, b.id, false, Some(0.5));
            (most, over, painted) = apart(&c, &gp);
        }
        if over * 1000 > painted.max(1) && !repeatable(b.id) {
            eprintln!(
                "  {}: the painter doesn't paint it the same twice (left out)",
                b.id
            );
            unrepeatable += 1;
            continue;
        }
        cpu_ms += cms;
        gpu_ms += gms;
        worst.push((cms, b.id.to_string()));
        if over * 1000 > painted.max(1) {
            eprintln!(
                "✗ {}: {over} of {painted} px off by more than a level (at most {most})",
                b.id
            );
            bad.push(b.id);
        }
    }
    worst.sort_by(|a, b| b.0.total_cmp(&a.0));
    eprintln!(
        "{n} brushes ({unrepeatable} not repeatable): CPU {cpu_ms:.0} ms in all, GPU path \
         {gpu_ms:.0} ms; slowest on the CPU: {:?}",
        &worst[..worst.len().min(8)]
    );
    assert!(bad.is_empty(), "{} brushes differ: {bad:?}", bad.len());
}

/// A 4K canvas, a big brush, a long stroke with a frame made every few samples (as the window
/// does at 165 Hz): each frame's time (the engine's work for the samples, and the frame:
/// painting what's waiting and compositing), and the time the pen's lifting took; painted
/// by the painter and by the GPU. `KRAYUMI_BRUSHES=a,b` picks the brushes, `SIZE` the size,
/// `ENGINE` an engine to paint them with.
#[test]
#[ignore = "timing: run in release"]
fn gpu_strokes_speed() {
    let Some(g) = gpu() else { return };
    // (`KRAYUMI_BRUSHES=all`: every brush; `GPU_ONLY=1`: not painted by the painter too)
    let ids: Vec<String> = std::env::var("KRAYUMI_BRUSHES")
        .map(|v| {
            if v == "all" {
                brushes::brushes()
                    .iter()
                    .map(|b| b.id.to_string())
                    .collect()
            } else {
                v.split(',').map(String::from).collect()
            }
        })
        .unwrap_or_else(|_| {
            [
                "pencilpilot-hair-strands",
                "deevad-watercolor-glazing",
                "dieterle-tail-feathers",
                "aotz-044-hatch-sparse",
                "dirty-blocky-eraser",
                "deevad-2b-pencil",
            ]
            .map(String::from)
            .to_vec()
        });
    let size: f32 = std::env::var("SIZE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(6.0);
    let (w, h) = (3840u32, 2160u32);
    let settle = std::env::var_os("SETTLE").is_some();
    let slow = std::env::var_os("SLOW").is_some();
    for id in &ids {
        if !brushes::exists(id) {
            eprintln!("{id}: no such brush");
            continue;
        }
        let mut line = format!("{id} (size {size}):");
        let gpu_only = std::env::var_os("GPU_ONLY").is_some();
        for on_gpu in [false, true] {
            if gpu_only && !on_gpu {
                continue;
            }
            let mut s = State::demo();
            s.sheet.demo = false;
            s.settings.editable_strokes = 0;
            s.view.doc_w = w;
            s.view.doc_h = h;
            s.tool = Tool::Brush;
            let mut e = Engine::new(w, h);
            frames::tick(&mut e, &mut s, Instant::now());
            let comp = Compositor::new(&g, w, h, brush::srgb_table(), 920 << 20).unwrap();
            let link = GpuLink {
                gpu: g.clone(),
                comp: Rc::new(RefCell::new(Some(comp))),
            };
            e.gpu_link = Some(link.clone());
            if !on_gpu {
                // (the GPU still composites; only the strokes are the painter's)
                e.gpu_link = None;
            }
            brushes::pick(&mut s, id);
            s.brush_scale = size;
            // (`ENGINE=<spec>`: the brush painted by that engine, e.g. "bristle hairs=10
            // spread=1 load=0.8 smear=0.7")
            if let Ok(spec) = std::env::var("ENGINE") {
                s.tooling.engine_try = Some(spec);
            }
            let frame = |e: &mut Engine, s: &State| {
                // (the pen's samples since the last frame to the GPU, as the window does)
                e.pen_flush();
                let mut c = link.comp.borrow_mut();
                let comp = c.as_mut().unwrap();
                let _ = frames::gpu::picture(e, s, &g, comp);
                comp.composite_pending(&g).unwrap();
                // (`SETTLE=1`: each frame waits for the GPU's work, so its time is the GPU's too)
                if settle {
                    g.settle().unwrap();
                }
            };
            frame(&mut e, &s);
            let mut frames_ms = Vec::new();
            let mut lifts = Vec::new();
            let mut ups = Vec::new();
            // (the engine's share of each frame: the samples worked out into dabs, handed over)
            let mut engine_ms: Vec<f64> = Vec::new();
            // (each press: a stroke begun right after the last one's lift)
            let mut downs: Vec<f64> = Vec::new();
            let mut ms = 0u32;
            for k in 0..4 {
                let y = 500.0 + k as f32 * 300.0;
                let at = |i: u32| {
                    let t = i as f32 / 329.0;
                    (
                        300.0 + t * 3200.0,
                        y + (t * 12.0).sin() * 120.0,
                        0.3 + 0.6 * (t * 3.1).sin().abs(),
                    )
                };
                let (x, yy, p) = at(0);
                let td = Instant::now();
                e.down(&s, x, yy, p, (0.0, 0.0), ms);
                downs.push(td.elapsed().as_secs_f64() * 1e3);
                // 330 samples 6 ms apart (2 s), a frame every 6 ms
                for i in 1..330 {
                    let t = Instant::now();
                    ms += 6;
                    let (x, yy, p) = at(i);
                    let tm = Instant::now();
                    e.moved(x, yy, p, (0.0, 0.0), ms);
                    e.pen_flush();
                    engine_ms.push(tm.elapsed().as_secs_f64() * 1e3);
                    if i == 10 && on_gpu && k == 0 {
                        line += if e.painter.stroke_on_gpu() {
                            " [on the GPU]"
                        } else {
                            " [the painter's]"
                        };
                    }
                    let wd = krayumi_gpu::wide_dabs();
                    frame(&mut e, &s);
                    frames_ms.push(t.elapsed().as_secs_f64() * 1e3);
                    // (`SLOW=1`: each frame over the budget, and how many dabs went through the
                    // wide passes in it)
                    let took = t.elapsed().as_secs_f64() * 1e3;
                    if slow && took > 4.0 {
                        let wide = krayumi_gpu::wide_dabs() - wd;
                        eprintln!("  stroke {k} sample {i}: {took:.1} ms, {wide} wide dabs");
                    }
                }
                let t = Instant::now();
                e.up();
                let up = t.elapsed().as_secs_f64() * 1e3;
                let later = e.gpu_late.is_some();
                frame(&mut e, &s);
                lifts.push(t.elapsed().as_secs_f64() * 1e3);
                ups.push((up, later));
            }
            if on_gpu {
                // (the lift's own share, and whether its last tiles came with the next frame)
                let worst = ups.iter().map(|u| u.0).fold(0.0, f64::max);
                line += &format!(
                    " [up {worst:.1} ms, {}]",
                    if ups.iter().all(|u| u.1) {
                        "tiles later"
                    } else {
                        "tiles waited for"
                    }
                );
            }
            frames_ms.sort_by(f64::total_cmp);
            engine_ms.sort_by(f64::total_cmp);
            let worst_down = downs.iter().copied().fold(0.0, f64::max);
            line += &format!(" [down {worst_down:.1} ms]");
            if !engine_ms.is_empty() {
                let p99 = engine_ms[((engine_ms.len() - 1) as f64 * 0.99) as usize];
                line += &format!(" [engine p99 {p99:.2} ms]");
            }
            let pct = |p: f64| frames_ms[((frames_ms.len() - 1) as f64 * p) as usize];
            let lift = lifts.iter().copied().fold(0.0, f64::max);
            line += &format!(
                "  {}: frame p50 {:.2} p99 {:.2} max {:.2} ms, lift {:.1} ms",
                if on_gpu { "GPU" } else { "CPU" },
                pct(0.5),
                pct(0.99),
                frames_ms.last().unwrap(),
                lift
            );
        }
        eprintln!("{line}");
    }
}

/// How much paint the active layer has in rows `y0..y1`.
fn ink_rows(e: &Engine, y0: i32, y1: i32) -> usize {
    let id = e.painter.active_layer();
    e.painter
        .layer_tiles(id)
        .into_iter()
        .map(|((_, ty), px)| {
            px.iter()
                .enumerate()
                .filter(|(r, _)| {
                    let y = ty * 64 + *r as i32;
                    y >= y0 && y < y1
                })
                .map(|(_, row)| row.iter().filter(|p| p[3] > 8000).count())
                .sum::<usize>()
        })
        .sum()
}

/// A straight stroke from (x0, y) to (x1, y), a frame every few samples.
fn line(e: &mut Engine, s: &State, x0: f32, x1: f32, y: f32) {
    e.down(s, x0, y, 0.8, (0.0, 0.0), 0);
    for i in 1..60u32 {
        e.moved(x0 + (x1 - x0) * i as f32 / 59.0, y, 0.8, (0.0, 0.0), i * 5);
        if i % 4 == 0 {
            frame(e, s);
        }
    }
    e.up();
    frame(e, s);
}

/// Holding the pen still on a stroke picks it up; it follows the pen and is put down where
/// it's let go (one undo step); a stroke that only paused elsewhere paints as ever.
fn hold_and_move(gpu: Option<&Rc<Gpu>>) {
    let (mut e, mut s) = engine(gpu);
    s.settings.editable_strokes = 200;
    brushes::pick(&mut s, "deevad-2b-pencil");
    s.brush_scale = 4.0;
    line(&mut e, &s, 60.0, 400.0, 100.0);
    let before = ink_rows(&e, 90, 110);
    assert!(before > 200, "the stroke painted ({before})");
    // press on it and rest
    let t0 = Instant::now();
    e.pointer(
        &mut s,
        Phase::Down,
        Sample {
            x: 200.0,
            y: 100.0,
            pressure: 0.8,
            tilt: (0.0, 0.0),
            ms: 1000,
        },
    );
    assert!(e.next_tick_at(&s).is_some(), "a hold is waiting");
    e.tick(&mut s, t0 + std::time::Duration::from_millis(600));
    assert!(s.tooling.line_sel.is_some(), "the stroke was picked up");
    // drag it down 120 px, then let go
    for i in 1..=12u32 {
        e.pointer(
            &mut s,
            Phase::Move,
            Sample {
                x: 200.0,
                y: 100.0 + i as f32 * 10.0,
                pressure: 0.8,
                tilt: (0.0, 0.0),
                ms: 1000 + i * 8,
            },
        );
        e.tick(&mut s, Instant::now());
        frame(&mut e, &s);
        if gpu.is_some() && i % 4 == 0 {
            let (_, off) = screen_vs_painter(&mut e, &s);
            assert!(
                off < 50,
                "while dragged, the screen is the painter's picture ({off} px off)"
            );
        }
    }
    e.pointer(
        &mut s,
        Phase::Up,
        Sample {
            x: 200.0,
            y: 220.0,
            pressure: 0.0,
            tilt: (0.0, 0.0),
            ms: 1200,
        },
    );
    e.tick(&mut s, Instant::now());
    frame(&mut e, &s);
    if gpu.is_some() {
        let (_, off) = screen_vs_painter(&mut e, &s);
        assert!(
            off < 50,
            "put down, the screen is the painter's picture ({off} px off)"
        );
    }
    let (old, new) = (ink_rows(&e, 90, 110), ink_rows(&e, 210, 230));
    assert!(
        old < before / 20,
        "gone from where it was ({old} of {before})"
    );
    assert!(
        new.abs_diff(before) < before / 10,
        "where it was let go, the same stroke ({new} against {before})"
    );
    // (it stays picked, to drag its points next, as the current app's)
    assert!(s.tooling.line_sel.is_some(), "still picked");
    assert!(e.tools.lines.picked);
    // what was put down is the strokes as the painter draws them
    let layer = e.painter.active_layer();
    let diff = tools::lines_tool::redraw_diff(&mut e, layer);
    eprintln!("put down: {diff} px other than the painter draws the strokes");
    assert!(diff < 50, "{diff} px differ from the strokes drawn again");
    // one undo: back where it was
    e.apply(&mut s, &crate::state::Action::Undo);
    frame(&mut e, &s);
    assert!(
        ink_rows(&e, 90, 110).abs_diff(before) < before / 10,
        "undo put it back"
    );
    assert!(
        ink_rows(&e, 210, 230) < before / 20,
        "and took it from there"
    );
}

#[test]
fn holding_on_a_stroke_moves_it() {
    hold_and_move(None);
}

#[test]
fn holding_on_a_stroke_moves_it_on_the_gpu() {
    let Some(g) = gpu() else { return };
    hold_and_move(Some(&g));
}

/// A textured brush (a picture tip and a grain) painting editable strokes: textured as it
/// paints, its texture kept with the stroke, and drawn again exactly as it was (moving it
/// redraws it from its record).
fn textured_editable(gpu: Option<&Rc<Gpu>>) {
    let id = "studio-dry-gouache";
    if !brushes::exists(id) {
        return;
    }
    let (mut e, mut s) = engine(gpu);
    s.settings.editable_strokes = 200;
    brushes::pick(&mut s, id);
    s.brush_scale = 3.0;
    line(&mut e, &s, 60.0, 600.0, 200.0);
    let layer = e.painter.active_layer();
    let list = tools::lines_tool::strokes_of(&mut e, layer);
    assert_eq!(list.len(), 1, "an editable stroke");
    let t = list[0].texture.as_ref().expect("its texture kept with it");
    assert!(
        t.tip.is_some() && t.grain.is_some(),
        "its tip and grain: {t:?}"
    );
    // the same stroke not editable: the same texture, so the same uneven paint
    let (mut plain, mut ps) = engine(gpu);
    ps.settings.editable_strokes = 0;
    brushes::pick(&mut ps, id);
    ps.brush_scale = 3.0;
    line(&mut plain, &ps, 60.0, 600.0, 200.0);
    let grain = |e: &Engine| {
        let id = e.painter.active_layer();
        let a: Vec<u16> = e
            .painter
            .layer_tiles(id)
            .into_iter()
            .flat_map(|(_, px)| px.iter().flatten().map(|p| p[3]).collect::<Vec<_>>())
            .filter(|&a| a > 0)
            .collect();
        // (a plain round brush paints mostly full alpha; a grain leaves many in between)
        a.iter().filter(|&&a| a < 28000).count() as f32 / a.len().max(1) as f32
    };
    let (g1, g2) = (grain(&e), grain(&plain));
    eprintln!("in-between alpha: editable {g1:.2}, plain {g2:.2}");
    assert!(g1 > 0.3, "the editable stroke is textured ({g1:.2})");
    assert!(
        (g1 - g2).abs() < 0.15,
        "as textured as a plain stroke ({g1:.2} vs {g2:.2})"
    );
    // (the GPU's within a level of the CPU's: a few in a hundred pixels a level off)
    let painted = e
        .painter
        .layer_tiles(layer)
        .into_iter()
        .map(|(_, px)| px.iter().flatten().filter(|p| p[3] > 0).count())
        .sum::<usize>();
    let diff = tools::lines_tool::redraw_diff(&mut e, layer) as usize;
    let most = if gpu.is_some() { painted / 20 } else { 0 };
    assert!(
        diff <= most,
        "drawn again it's what was painted ({diff} of {painted} px differ)"
    );
}

#[test]
fn a_textured_brushs_editable_strokes_keep_their_texture() {
    textured_editable(None);
}

#[test]
fn a_textured_brushs_editable_strokes_keep_their_texture_on_the_gpu() {
    let Some(g) = gpu() else { return };
    textured_editable(Some(&g));
}

/// Holding the pen on a stroke at (x, y) for longer than the hold: whether it was picked up.
fn hold_on(e: &mut Engine, s: &mut State, x: f32, y: f32) -> bool {
    let at = |ms: u32| Sample {
        x,
        y,
        pressure: 0.8,
        tilt: (0.0, 0.0),
        ms,
    };
    let t0 = Instant::now();
    e.pointer(s, Phase::Down, at(5000));
    e.tick(s, t0 + std::time::Duration::from_millis(600));
    let picked = s.tooling.line_sel.is_some();
    e.pointer(s, Phase::Up, at(5600));
    e.tick(s, Instant::now());
    picked
}

/// Paint of another kind over one stroke (the eraser) makes that stroke plain pixels; the
/// others stay editable: still picked up by holding the pen on them.
#[test]
fn erasing_one_stroke_leaves_the_others_editable() {
    let (mut e, mut s) = engine(None);
    s.settings.editable_strokes = 200;
    brushes::pick(&mut s, "deevad-2b-pencil");
    s.brush_scale = 4.0;
    line(&mut e, &s, 60.0, 400.0, 100.0);
    line(&mut e, &s, 60.0, 400.0, 450.0);
    let layer = e.painter.active_layer();
    assert_eq!(tools::lines_tool::strokes_of(&mut e, layer).len(), 2);
    // a small eraser across the first
    s.tool = Tool::Eraser;
    s.brush_scale = 0.5;
    e.down(&s, 200.0, 60.0, 0.9, (0.0, 0.0), 0);
    for i in 1..20u32 {
        e.moved(200.0, 60.0 + i as f32 * 4.0, 0.9, (0.0, 0.0), i * 5);
    }
    e.up();
    e.tick(&mut s, Instant::now());
    let left = tools::lines_tool::strokes_of(&mut e, layer);
    assert_eq!(
        left.len(),
        1,
        "the erased stroke became pixels, the other's still a stroke"
    );
    s.tool = Tool::Brush;
    assert!(
        hold_on(&mut e, &mut s, 230.0, 455.0),
        "the other is still picked up"
    );
    assert!(
        !hold_on(&mut e, &mut s, 100.0, 102.0),
        "the erased one isn't"
    );
}

/// Snap shapes: a wobbly loop held still at its end becomes a clean circle (its points all
/// the same distance from its middle); a scribble held still stays as drawn.
#[test]
fn a_wobbly_circle_held_at_its_end_snaps_to_a_circle() {
    let (mut e, mut s) = engine(None);
    s.settings.editable_strokes = 200;
    brushes::pick(&mut s, "deevad-2b-pencil");
    let (cx, cy, r) = (400.0f32, 300.0f32, 150.0f32);
    let at = |i: u32| {
        let t = i as f32 / 72.0 * std::f32::consts::TAU;
        let rr = r + (t * 7.0).sin() * 6.0;
        (cx + rr * t.cos(), cy + rr * t.sin())
    };
    let (x, y) = at(0);
    e.down(&s, x, y, 0.7, (0.0, 0.0), 0);
    for i in 1..=72u32 {
        let (x, y) = at(i);
        e.moved(x, y, 0.7, (0.0, 0.0), i * 8);
    }
    // the pen rests at the end
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    e.up();
    e.tick(&mut s, Instant::now());
    let layer = e.painter.active_layer();
    let list = tools::lines_tool::strokes_of(&mut e, layer);
    let st = list.last().expect("the stroke");
    let d: Vec<f32> = st
        .pts
        .chunks(6)
        .map(|p| (p[0] - cx).hypot(p[1] - cy))
        .collect();
    let (lo, hi) = d
        .iter()
        .fold((f32::MAX, 0.0f32), |a, &v| (a.0.min(v), a.1.max(v)));
    eprintln!("snapped radius {lo:.1}–{hi:.1} ({} points)", d.len());
    assert!(hi - lo < 3.0, "a clean circle ({lo:.1}–{hi:.1})");
}

/// Edit Shape: after a stroke snaps to a rectangle, dragging a corner moves that corner (one
/// undo step); undo puts it back.
#[test]
fn a_snapped_rectangle_s_corner_drags() {
    let (mut e, mut s) = engine(None);
    s.settings.editable_strokes = 200;
    brushes::pick(&mut s, "deevad-2b-pencil");
    let corners = [
        (100.0f32, 100.0f32),
        (500.0, 100.0),
        (500.0, 350.0),
        (100.0, 350.0),
        (100.0, 102.0),
    ];
    let pt = |x: f32, y: f32, ms: u32| Sample {
        x,
        y,
        pressure: 0.7,
        tilt: (0.0, 0.0),
        ms,
    };
    e.pointer(&mut s, Phase::Down, pt(100.0, 100.0, 0));
    let mut ms = 0;
    for w in corners.windows(2) {
        for k in 1..=20 {
            let t = k as f32 / 20.0;
            ms += 8;
            e.pointer(
                &mut s,
                Phase::Move,
                pt(
                    w[0].0 + (w[1].0 - w[0].0) * t,
                    w[0].1 + (w[1].1 - w[0].1) * t,
                    ms,
                ),
            );
        }
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    e.pointer(&mut s, Phase::Up, pt(100.0, 102.0, ms + 700));
    e.tick(&mut s, Instant::now());
    assert_eq!(
        s.tooling.shape_handles.len(),
        8,
        "a rectangle's four corners, and its sides' middles"
    );
    let c = s.tooling.shape_handles[2];
    // drag the far corner out by (60, 40)
    e.pointer(&mut s, Phase::Down, pt(c.0, c.1, ms + 800));
    for k in 1..=6 {
        e.pointer(
            &mut s,
            Phase::Move,
            pt(
                c.0 + 10.0 * k as f32,
                c.1 + 40.0 / 6.0 * k as f32,
                ms + 800 + k * 8,
            ),
        );
        e.tick(&mut s, Instant::now());
    }
    e.pointer(&mut s, Phase::Up, pt(c.0 + 60.0, c.1 + 40.0, ms + 900));
    e.tick(&mut s, Instant::now());
    let layer = e.painter.active_layer();
    let st = tools::lines_tool::strokes_of(&mut e, layer).pop().unwrap();
    let far = st
        .pts
        .chunks(6)
        .map(|p| (p[0], p[1]))
        .fold((0.0f32, 0.0f32), |a, p| (a.0.max(p.0), a.1.max(p.1)));
    assert!(
        (far.0 - (c.0 + 60.0)).abs() < 4.0 && (far.1 - (c.1 + 40.0)).abs() < 4.0,
        "the corner moved: {far:?}"
    );
    e.apply(&mut s, &crate::state::Action::Undo);
    let st = tools::lines_tool::strokes_of(&mut e, layer).pop().unwrap();
    let far = st
        .pts
        .chunks(6)
        .map(|p| (p[0], p[1]))
        .fold((0.0f32, 0.0f32), |a, p| (a.0.max(p.0), a.1.max(p.1)));
    assert!(
        (far.0 - c.0).abs() < 4.0 && (far.1 - c.1).abs() < 4.0,
        "undo put it back: {far:?}"
    );
}

#[test]
fn the_history_lists_the_steps_and_keeps_as_many_as_set() {
    let (mut e, mut s) = engine(None);
    for k in 0..3 {
        stroke(&mut e, &s, 100.0 + k as f32 * 120.0, false);
    }
    e.tick(&mut s, Instant::now());
    assert_eq!(s.tooling.history_done, 3);
    assert_eq!(s.tooling.history, ["Stroke", "Stroke", "Stroke"]);
    // a click on the first step: undone back to just after it
    for _ in 0..2 {
        e.apply(&mut s, &crate::state::Action::Undo);
    }
    e.tick(&mut s, Instant::now());
    assert_eq!(s.tooling.history_done, 1);
    assert_eq!(
        s.tooling.history.len(),
        3,
        "the undone steps are still listed"
    );
    e.apply(&mut s, &crate::state::Action::Redo);
    e.tick(&mut s, Instant::now());
    assert_eq!(s.tooling.history_done, 2);
    // as many steps as the setting keeps
    s.settings.undo_steps = 10;
    for k in 0..14 {
        stroke(&mut e, &s, 60.0 + (k % 5) as f32 * 100.0, false);
        e.tick(&mut s, Instant::now());
    }
    assert_eq!(s.tooling.history.len(), 10, "{:?}", s.tooling.history);
    assert_eq!(s.tooling.history_done, 10);
}

#[test]
fn a_colour_painted_with_is_first_among_the_recent_ones() {
    let (mut e, mut s) = engine(None);
    s.settings.recent_colours = vec!["#00ff00".into()];
    s.colour = [1.0, 0.0, 0.0, 1.0];
    stroke(&mut e, &s, 100.0, false);
    e.tick(&mut s, Instant::now());
    assert_eq!(s.settings.recent_colours, ["#ff0000", "#00ff00"]);
    // again: not twice
    stroke(&mut e, &s, 200.0, false);
    e.tick(&mut s, Instant::now());
    assert_eq!(s.settings.recent_colours.len(), 2);
    // the eraser's isn't a colour painted with
    s.colour = [0.0, 0.0, 1.0, 1.0];
    s.tool = Tool::Eraser;
    stroke(&mut e, &s, 300.0, false);
    e.tick(&mut s, Instant::now());
    assert_eq!(s.settings.recent_colours[0], "#ff0000");
}

#[test]
fn an_adjustment_layer_is_made_changed_and_kept_as_one_step() {
    use super::adjust::{APPLY, CANCEL, CHANGE_LAYER, NEW_LAYER};
    let (mut e, mut s) = engine(None);
    let other = |e: &mut Engine, s: &mut State, n: &str| {
        e.apply(s, &crate::state::Action::Other(n.into()));
        e.tick(s, Instant::now());
    };
    let n0 = e.painter.layers().len();
    other(&mut e, &mut s, NEW_LAYER);
    assert_eq!(e.painter.layers().len(), n0 + 1);
    let id = s
        .adjust
        .as_ref()
        .and_then(|u| u.layer)
        .expect("the panel on it");
    s.adjust.as_mut().unwrap().hue = 90.0;
    e.tick(&mut s, Instant::now());
    let hue = |e: &Engine| {
        e.painter
            .layers()
            .iter()
            .find(|l| l.id == id)
            .and_then(|l| l.props.adjust.as_ref().map(|a| a.hue))
    };
    assert_eq!(hue(&e), Some(90.0), "shown as it changes");
    other(&mut e, &mut s, APPLY);
    assert!(s.adjust.is_none());
    assert_eq!(hue(&e), Some(90.0));
    // opened again: as it was kept
    s.active_layer = s.sheet.tracks.iter().position(|t| t.layer == id).unwrap();
    other(&mut e, &mut s, CHANGE_LAYER);
    assert_eq!(
        s.adjust.as_ref().map(|u| (u.layer, u.hue)),
        Some((Some(id), 90.0))
    );
    s.adjust.as_mut().unwrap().hue = -40.0;
    e.tick(&mut s, Instant::now());
    assert_eq!(hue(&e), Some(-40.0));
    other(&mut e, &mut s, CANCEL);
    assert_eq!(hue(&e), Some(90.0), "Cancel puts it back");
    // one undo: made and set, gone together
    e.apply(&mut s, &crate::state::Action::Undo);
    e.tick(&mut s, Instant::now());
    assert_eq!(e.painter.layers().len(), n0);
    // a new one cancelled: no layer, nothing to undo for it
    other(&mut e, &mut s, NEW_LAYER);
    assert_eq!(e.painter.layers().len(), n0 + 1);
    other(&mut e, &mut s, CANCEL);
    assert_eq!(e.painter.layers().len(), n0);
}

#[test]
fn a_layer_style_shows_as_it_changes_and_is_one_undo_step() {
    let (mut e, mut s) = engine(None);
    let id = e.painter.active_layer();
    let style = |e: &Engine| {
        e.painter
            .layers()
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .props
            .style
    };
    s.dialogs.style.show(id, "Layer 1");
    e.tick(&mut s, Instant::now());
    assert!(s.dialogs.style.loaded);
    s.dialogs.style.style.stroke.on = true;
    s.dialogs.style.style.stroke.size = 12.0;
    e.tick(&mut s, Instant::now());
    assert!(style(&e).stroke.on, "shown at once");
    s.dialogs.style.open = false;
    e.tick(&mut s, Instant::now());
    assert!(style(&e).stroke.on, "kept");
    e.apply(&mut s, &crate::state::Action::Undo);
    assert!(!style(&e).stroke.on, "one undo step");
    // Cancel: back as it was, nothing to undo
    s.dialogs.style.show(id, "Layer 1");
    e.tick(&mut s, Instant::now());
    s.dialogs.style.style.glow.on = true;
    e.tick(&mut s, Instant::now());
    assert!(style(&e).glow.on);
    s.dialogs.style.open = false;
    s.dialogs.style.cancelled = true;
    e.tick(&mut s, Instant::now());
    assert!(!style(&e).glow.on, "put back");
}

#[test]
fn a_stroke_dropped_for_a_pinch_paints_nothing_and_makes_no_step() {
    let (mut e, s) = engine(None);
    let before = e.painter.rgba().to_vec();
    let steps = e.painter.history_steps().0.len();
    e.down(&s, 100.0, 100.0, 0.8, (0.0, 0.0), 0);
    for i in 1..20 {
        e.moved(100.0 + i as f32 * 8.0, 100.0, 0.8, (0.0, 0.0), i * 8);
    }
    assert!(e.is_stroking());
    assert!(e.abandon_stroke());
    assert!(!e.is_stroking());
    e.painter.flush();
    assert_eq!(e.painter.rgba(), &before[..], "nothing painted");
    assert_eq!(e.painter.history_steps().0.len(), steps, "no step");
    assert!(!e.abandon_stroke(), "none under way");
}

/// Snap to ink with the GPU painting: the stroke drawn again to end on the ink (the first
/// one dropped after the GPU had shown part of it) lands as the painter paints it, nothing
/// of the dropped one left past the line; one step, and undo takes it.
fn snapped_end(gpu: Option<&Rc<Gpu>>) -> (Tiles, usize, usize) {
    hokusai::brushmodes::reset_get_color_rng();
    let (mut e, mut s) = engine(gpu);
    brushes::pick(&mut s, "deevad-2b-pencil");
    s.set_brush_px(4.0);
    s.settings.quick_shape = false;
    s.settings.hold_to_move = false;
    s.settings.hold_to_pick = false;
    s.view.zoom = 1.0;
    let press = |e: &mut Engine, s: &mut State, phase: Phase, x: f32, y: f32, ms: u32| {
        let p = Sample {
            x,
            y,
            pressure: 0.8,
            tilt: (0.0, 0.0),
            ms,
        };
        e.pointer(s, phase, p);
    };
    // a line down at x = 500
    press(&mut e, &mut s, Phase::Down, 500.0, 50.0, 0);
    for i in 1..=100u32 {
        press(
            &mut e,
            &mut s,
            Phase::Move,
            500.0,
            50.0 + i as f32 * 5.0,
            i * 5,
        );
        if i % 4 == 0 {
            frame(&mut e, &s);
        }
    }
    press(&mut e, &mut s, Phase::Up, 500.0, 550.0, 505);
    frame(&mut e, &s);
    // (its right edge, where a stroke from the left that runs past it joins)
    let l = e.painter.active_layer();
    let row = e.painter.alpha_before_stroke(l, 480, 300, 540, 301);
    let edge = 480 + row.iter().rposition(|&a| a >= 96).expect("the line") as i32;
    let before = ink_rows_from(&e, 290, 310, edge + 5);
    s.settings.ink_snap = true;
    let steps = e.painter.history_steps().0.len();
    // across to 8 px past its edge, a frame every few points (the GPU shows it as it goes)
    let end = (edge + 8) as f32;
    let n = ((end - 300.0) / 2.0).ceil() as u32;
    press(&mut e, &mut s, Phase::Down, 300.0, 300.0, 0);
    for i in 1..=n {
        let x = (300.0 + i as f32 * 2.0).min(end);
        press(&mut e, &mut s, Phase::Move, x, 300.0, i * 5);
        if i % 4 == 0 {
            frame(&mut e, &s);
        }
    }
    press(&mut e, &mut s, Phase::Up, end, 300.0, n * 5 + 5);
    frame(&mut e, &s);
    assert_eq!(e.painter.history_steps().0.len(), steps + 1, "one step");
    let past = ink_rows_from(&e, 290, 310, edge + 5);
    assert!(
        ink_rows_from(&e, 297, 303, 400) > ink_rows_from(&e, 297, 303, 490) + 50,
        "painted"
    );
    let t = tiles(&e);
    assert!(e.apply(&mut s, &crate::state::Action::Undo));
    frame(&mut e, &s);
    assert_eq!(
        ink_rows_from(&e, 290, 310, 300),
        ink_rows_from(&e, 290, 310, 480),
        "undo took it"
    );
    (t, before, past)
}

/// How much paint the active layer has in rows `y0..y1` from column `x0` on.
fn ink_rows_from(e: &Engine, y0: i32, y1: i32, x0: i32) -> usize {
    let id = e.painter.active_layer();
    e.painter
        .layer_tiles(id)
        .into_iter()
        .map(|((tx, ty), px)| {
            px.iter()
                .enumerate()
                .filter(|(r, _)| (y0..y1).contains(&(ty * 64 + *r as i32)))
                .map(|(_, row)| {
                    row.iter()
                        .enumerate()
                        .filter(|(c, p)| tx * 64 + *c as i32 >= x0 && p[3] > 8000)
                        .count()
                })
                .sum::<usize>()
        })
        .sum()
}

#[test]
fn a_stroke_snapped_to_ink_ends_on_it_on_the_gpu_as_on_the_cpu() {
    let (cpu, before, past) = snapped_end(None);
    assert_eq!(past, before, "the CPU: nothing past the line");
    let Some(g) = gpu() else { return };
    let (gp, before, past) = snapped_end(Some(&g));
    assert_eq!(
        past, before,
        "the GPU: nothing of the dropped stroke past the line"
    );
    let (most, over, painted) = apart(&cpu, &gp);
    eprintln!("snapped: {painted} px painted, {over} off by more than a level, at most {most}");
    assert!(over * 1000 <= painted, "{over} of {painted} pixels differ");
}

/// A stroke picked stays picked when the pen lifts (Vector select on a plain layer's
/// editable strokes, or one held on with the Brush): a press on one of its points drags that
/// point; with the Brush, a press elsewhere lets it go and paints.
#[test]
fn a_picked_stroke_stays_picked_and_its_points_drag() {
    use crate::shell::engine::tools::lines_tool;
    let (mut e, mut s) = engine(None);
    s.settings.editable_strokes = 200;
    brushes::pick(&mut s, "deevad-2b-pencil");
    s.brush_scale = 4.0;
    line(&mut e, &s, 60.0, 400.0, 100.0);
    let layer = e.painter.active_layer();
    let at = |x: f32, y: f32, ms: u32| Sample {
        x,
        y,
        pressure: 0.8,
        tilt: (0.0, 0.0),
        ms,
    };
    // Vector select picks it (a plain layer: not only a vector layer's)
    s.tool = Tool::Lines;
    e.pointer(&mut s, Phase::Down, at(200.0, 100.0, 1000));
    e.pointer(&mut s, Phase::Up, at(200.0, 100.0, 1010));
    assert!(s.tooling.line_sel.is_some(), "picked on a plain layer");
    // the Brush, the stroke picked from it: still picked
    s.tool = Tool::Brush;
    e.tools.lines.picked = true;
    let (id, _, pts) = lines_tool::point_handles(&mut e, &s).expect("its points");
    let before = lines_tool::strokes_of(&mut e, layer)
        .into_iter()
        .find(|x| x.id == id)
        .unwrap()
        .pts;
    let p = pts[pts.len() / 2];
    e.pointer(&mut s, Phase::Down, at(p.0, p.1, 1100));
    e.pointer(&mut s, Phase::Move, at(p.0, p.1 + 40.0, 1110));
    e.tick(&mut s, Instant::now());
    e.pointer(&mut s, Phase::Up, at(p.0, p.1 + 40.0, 1120));
    let after = lines_tool::strokes_of(&mut e, layer)
        .into_iter()
        .find(|x| x.id == id)
        .unwrap()
        .pts;
    assert_ne!(before, after, "the point moved the stroke");
    let b = lines_tool::sel_box(&mut e, &s).unwrap();
    assert!(b[2] < 420.0 && b[0] > 40.0, "not flung away: {b:?}");
    assert!(s.tooling.line_sel.is_some(), "still picked");
    // a press elsewhere: let go, and the brush paints there
    assert!(e.tools.lines.picked, "picked from the brush");
    e.pointer(&mut s, Phase::Down, at(500.0, 400.0, 1200));
    assert!(!e.tools.lines.picked, "let go");
    assert!(s.tooling.line_sel.is_none(), "nothing picked");
    assert!(!e.is_stroking(), "that press only lets it go");
    e.pointer(&mut s, Phase::Move, at(520.0, 400.0, 1205));
    e.pointer(&mut s, Phase::Up, at(520.0, 400.0, 1210));
    assert!(!e.is_stroking());
    // the next press draws
    e.pointer(&mut s, Phase::Down, at(500.0, 400.0, 1300));
    assert!(e.is_stroking(), "the brush paints");
    e.pointer(&mut s, Phase::Up, at(500.0, 400.0, 1310));
}

/// Shift pressed during a stroke the GPU is painting (a frame every few points, so it has
/// shown the wobble): the stroke goes straight from where it began, nothing of the wobble
/// left in the painter or on the GPU's picture; one step. Returns the painter's tiles.
fn straightened(gpu: Option<&Rc<Gpu>>) -> Tiles {
    hokusai::brushmodes::reset_get_color_rng();
    let (mut e, mut s) = engine(gpu);
    brushes::pick(&mut s, "deevad-2b-pencil");
    s.set_brush_px(6.0);
    s.settings.quick_shape = false;
    s.settings.hold_to_move = false;
    s.settings.hold_to_pick = false;
    s.view.zoom = 1.0;
    let steps = e.painter.history_steps().0.len();
    let press = |e: &mut Engine, s: &mut State, phase: Phase, x: f32, y: f32, ms: u32| {
        let p = Sample {
            x,
            y,
            pressure: 0.8,
            tilt: (0.0, 0.0),
            ms,
        };
        e.pointer(s, phase, p);
    };
    press(&mut e, &mut s, Phase::Down, 100.0, 300.0, 0);
    for i in 1..=40u32 {
        let (x, y) = (
            100.0 + i as f32 * 4.0,
            300.0 + 60.0 * (i as f32 / 6.0).sin(),
        );
        press(&mut e, &mut s, Phase::Move, x, y, i * 5);
        if i % 4 == 0 {
            frame(&mut e, &s);
        }
    }
    s.tooling.shift = true;
    for i in 41..=200u32 {
        press(
            &mut e,
            &mut s,
            Phase::Move,
            100.0 + i as f32 * 4.0,
            310.0,
            i * 5,
        );
        if i % 4 == 0 {
            frame(&mut e, &s);
        }
    }
    press(&mut e, &mut s, Phase::Up, 900.0, 310.0, 1005);
    s.tooling.shift = false;
    frame(&mut e, &s);
    frame(&mut e, &s);
    assert_eq!(e.painter.history_steps().0.len(), steps + 1, "one step");
    assert!(ink_rows_from(&e, 297, 303, 300) > 500, "the straight line");
    let wobble = ink_rows_from(&e, 315, 365, 0) + ink_rows_from(&e, 235, 285, 0);
    assert_eq!(wobble, 0, "nothing of the wobble in the painter");
    if let (Some(g), Some(link)) = (gpu, e.gpu_link.clone()) {
        let gp = link
            .comp
            .borrow_mut()
            .as_mut()
            .unwrap()
            .read_back(g)
            .unwrap();
        let dark = |y0: u32, y1: u32| {
            (y0..y1)
                .flat_map(|y| (100..300u32).map(move |x| (y * W + x) as usize * 4))
                .filter(|&i| gp[i] < 200)
                .count()
        };
        assert_eq!(
            dark(315, 365) + dark(235, 285),
            0,
            "nor on the GPU's picture"
        );
        assert!(dark(297, 304) > 100, "the line shows there");
    }
    tiles(&e)
}

#[test]
fn shift_during_a_stroke_on_the_gpu_straightens_it_as_on_the_cpu() {
    let cpu = straightened(None);
    let Some(g) = gpu() else { return };
    let gp = straightened(Some(&g));
    let (most, over, painted) = apart(&cpu, &gp);
    eprintln!(
        "straightened: {painted} px painted, {over} off by more than a level, at most {most}"
    );
    assert!(over * 1000 <= painted, "{over} of {painted} pixels differ");
}

/// Snap shapes with the GPU painting: a loop wobbling 12 px either way, held still at its
/// end, becomes a clean circle on the GPU's picture as in the painter (nothing of the
/// wobble left on either). (The shape was lost: painted on the GPU after the dropped
/// stroke's dabs, the next frame put the tiles back as they were, and the pen lifting read
/// them back blank.)
#[test]
fn a_loop_snapped_on_the_gpu_leaves_nothing_of_the_wobble() {
    let Some(g) = gpu() else { return };
    let (mut e, mut s) = engine(Some(&g));
    brushes::pick(&mut s, "deevad-2b-pencil");
    s.set_brush_px(4.0);
    s.settings.quick_shape = true;
    s.settings.hold_to_move = false;
    s.settings.hold_to_pick = false;
    s.view.zoom = 1.0;
    let (cx, cy, r) = (500.0f32, 300.0f32, 150.0f32);
    let at = |i: u32| {
        let t = i as f32 / 120.0 * std::f32::consts::TAU;
        let rr = r + (t * 9.0).sin() * 12.0;
        Sample {
            x: cx + rr * t.cos(),
            y: cy + rr * t.sin(),
            pressure: 0.8,
            tilt: (0.0, 0.0),
            ms: i * 5,
        }
    };
    e.pointer(&mut s, Phase::Down, at(0));
    for i in 1..=120u32 {
        e.pointer(&mut s, Phase::Move, at(i));
        if i % 4 == 0 {
            frame(&mut e, &s);
        }
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    frame(&mut e, &s);
    e.pointer(&mut s, Phase::Up, at(120));
    frame(&mut e, &s);
    frame(&mut e, &s);
    let gp = e
        .gpu_link
        .clone()
        .unwrap()
        .comp
        .borrow_mut()
        .as_mut()
        .unwrap()
        .read_back(&g)
        .unwrap();
    let l = e.painter.active_layer();
    let (mut screen, mut painter, mut ring) = (0, 0, 0);
    for y in 100..500u32 {
        for x in 300..700u32 {
            let d = (x as f32 - cx).hypot(y as f32 - cy) - r;
            let dark = gp[(y * W + x) as usize * 4] < 200;
            let a =
                e.painter
                    .alpha_before_stroke(l, x as i32, y as i32, x as i32 + 1, y as i32 + 1)[0];
            if d.abs() > 7.0 {
                screen += dark as u32;
                painter += (a > 40) as u32;
            } else if d.abs() < 2.0 {
                ring += dark as u32;
            }
        }
    }
    let pring = (0..360)
        .filter(|k| {
            let t = *k as f32 / 360.0 * std::f32::consts::TAU;
            let (x, y) = ((cx + r * t.cos()) as i32, (cy + r * t.sin()) as i32);
            e.painter
                .alpha_before_stroke(l, x - 1, y - 1, x + 2, y + 2)
                .iter()
                .any(|&a| a > 40)
        })
        .count();
    assert_eq!(pring, 360, "the circle all round in the painter");
    assert!(ring > 500, "and on the GPU's picture: {ring}");
    assert_eq!(painter, 0, "nothing of the wobble in the painter");
    assert_eq!(screen, 0, "nor on the GPU's picture");
}

/// The user's report: "if I let go and try to move points it stops working… on straight lines
/// it doesn't even show me the points… tested with multiple brushes". A Shift-straight line
/// (and a snapped one) on a plain layer kept editable, and on a vector layer, with a few
/// brushes: held on, it's picked; let go, its points show; its end drags (the other end
/// stays); one undo step puts it back.
#[test]
fn a_straight_line_held_on_shows_its_points_and_its_end_drags() {
    use crate::shell::engine::tools::lines_tool;
    for brush in [
        "deevad-2b-pencil",
        "deevad-liner",
        "pencilpilot-hair-strands",
    ] {
        for (line_layer, snapped) in [(false, false), (true, false), (false, true)] {
            let what = format!("{brush}, vector layer {line_layer}, snapped {snapped}");
            let (mut e, mut s) = engine(None);
            s.settings.editable_strokes = 200;
            s.settings.quick_shape = snapped;
            s.view.zoom = 1.0;
            brushes::pick(&mut s, brush);
            if line_layer {
                e.apply(&mut s, &crate::state::Action::NewLayer);
                let l = e.painter.active_layer();
                assert!(e.painter.set_lines_silent(l, true));
                e.tick(&mut s, Instant::now());
            }
            let layer = e.painter.active_layer();
            let at = |x: f32, y: f32, ms: u32| Sample {
                x,
                y,
                pressure: 0.8,
                tilt: (0.0, 0.0),
                ms,
            };
            // a straight line: Shift (or snapped, held still at its end)
            s.tooling.shift = !snapped;
            e.pointer(&mut s, Phase::Down, at(100.0, 200.0, 0));
            for i in 1..=75u32 {
                let y = if snapped {
                    200.0 + (i as f32 * 0.7).sin() * 2.0
                } else {
                    203.0
                };
                e.pointer(&mut s, Phase::Move, at(100.0 + i as f32 * 4.0, y, i * 8));
            }
            if snapped {
                e.tick(
                    &mut s,
                    Instant::now() + std::time::Duration::from_millis(700),
                );
            }
            e.pointer(&mut s, Phase::Up, at(400.0, 200.0, 700));
            s.tooling.shift = false;
            e.tick(&mut s, Instant::now());
            let list = lines_tool::strokes_of(&mut e, layer);
            assert_eq!(list.len(), 1, "{what}: one stroke");
            assert_eq!(list[0].shape.is_some(), snapped, "{what}");
            // held on: picked; let go: still picked, its points shown
            let t0 = Instant::now();
            e.pointer(&mut s, Phase::Down, at(250.0, 200.0, 2000));
            e.tick(&mut s, t0 + std::time::Duration::from_millis(600));
            assert!(s.tooling.line_sel.is_some(), "{what}: picked up");
            e.pointer(&mut s, Phase::Up, at(250.0, 200.0, 2600));
            e.tick(&mut s, Instant::now());
            assert!(s.tooling.line_sel.is_some(), "{what}: still picked");
            let pts = s
                .tooling
                .line_view
                .as_ref()
                .map(|v| v.points.clone())
                .unwrap_or_default();
            assert!(pts.len() >= 2, "{what}: its points show: {pts:?}");
            let end = *pts.iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            assert!((end.0 - 400.0).abs() < 6.0, "{what}: its end {end:?}");
            let steps = e.painter.history_steps().0.len();
            // its end dragged down 60
            e.pointer(&mut s, Phase::Down, at(end.0, end.1, 3000));
            for k in 1..=6u32 {
                e.pointer(
                    &mut s,
                    Phase::Move,
                    at(end.0, end.1 + 10.0 * k as f32, 3000 + k * 8),
                );
                e.tick(&mut s, Instant::now());
            }
            e.pointer(&mut s, Phase::Up, at(end.0, end.1 + 60.0, 3100));
            e.tick(&mut s, Instant::now());
            assert!(!e.is_stroking(), "{what}: nothing painted");
            let list = lines_tool::strokes_of(&mut e, layer);
            assert_eq!(list.len(), 1, "{what}: still one stroke");
            let p: Vec<(f32, f32)> = list[0].pts.chunks(6).map(|q| (q[0], q[1])).collect();
            let right = *p.iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            let left = *p.iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            assert!(
                (right.1 - (end.1 + 60.0)).abs() < 6.0,
                "{what}: the end moved down: {right:?}"
            );
            assert!(
                (left.1 - 200.0).abs() < 6.0,
                "{what}: the other end stayed: {left:?}"
            );
            assert_eq!(
                e.painter.history_steps().0.len(),
                steps + 1,
                "{what}: one step"
            );
            // and again (the user: "it stops working")
            let pts = s.tooling.line_view.as_ref().unwrap().points.clone();
            let end2 = *pts.iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            e.pointer(&mut s, Phase::Down, at(end2.0, end2.1, 4000));
            e.pointer(&mut s, Phase::Move, at(end2.0, end2.1 - 30.0, 4010));
            e.tick(&mut s, Instant::now());
            e.pointer(&mut s, Phase::Up, at(end2.0, end2.1 - 30.0, 4020));
            e.tick(&mut s, Instant::now());
            assert_eq!(
                e.painter.history_steps().0.len(),
                steps + 2,
                "{what}: dragged again"
            );
            assert!(e.apply(&mut s, &crate::state::Action::Undo));
            assert!(e.apply(&mut s, &crate::state::Action::Undo));
            let list = lines_tool::strokes_of(&mut e, layer);
            let p: Vec<(f32, f32)> = list[0].pts.chunks(6).map(|q| (q[0], q[1])).collect();
            let right = *p.iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            assert!(
                (right.1 - 200.0).abs() < 6.0,
                "{what}: undo: back {right:?}"
            );
        }
    }
}

/// A stroke picked with the Brush (held on), then another tool picked: it's let go (as the
/// current app's), so the Eraser's press on it erases instead of dragging it; picked with
/// Vector select and then Shift+V again, it stays.
#[test]
fn another_tool_lets_a_picked_stroke_go() {
    use crate::shell::engine::tools::lines_tool;
    let (mut e, mut s) = engine(None);
    s.settings.editable_strokes = 200;
    brushes::pick(&mut s, "deevad-2b-pencil");
    s.brush_scale = 4.0;
    line(&mut e, &s, 60.0, 400.0, 100.0);
    e.tick(&mut s, Instant::now());
    assert!(hold_on(&mut e, &mut s, 200.0, 100.0), "picked up");
    assert!(e.tools.lines.picked && s.tooling.line_sel.is_some());
    s.tool = Tool::Eraser;
    e.tick(&mut s, Instant::now());
    assert!(
        s.tooling.line_sel.is_none() && s.tooling.line_view.is_none(),
        "let go"
    );
    assert!(!e.tools.lines.picked);
    let at = |x: f32, ms: u32| Sample {
        x,
        y: 100.0,
        pressure: 0.8,
        tilt: (0.0, 0.0),
        ms,
    };
    e.pointer(&mut s, Phase::Down, at(200.0, 9000));
    assert!(e.is_stroking(), "the eraser erases");
    for k in 1..10 {
        e.pointer(
            &mut s,
            Phase::Move,
            at(200.0 + k as f32 * 3.0, 9000 + k * 8),
        );
    }
    e.pointer(&mut s, Phase::Up, at(230.0, 9100));
    // Vector select keeps its pick across its own ticks
    s.tool = Tool::Lines;
    e.tick(&mut s, Instant::now());
    let layer = e.painter.active_layer();
    let st = lines_tool::strokes_of(&mut e, layer);
    if let Some(x) = st.first() {
        let p = (x.pts[0], x.pts[1]);
        e.pointer(&mut s, Phase::Down, at(p.0, 9200));
        e.pointer(&mut s, Phase::Up, at(p.0, 9210));
        e.tick(&mut s, Instant::now());
        e.tick(&mut s, Instant::now());
        assert!(s.tooling.line_sel.is_some(), "Vector select's pick stays");
    }
}

/// The user's report: big smudging strokes (Concept pencil 2, at ~100 px) over others,
/// one picked up and dragged, froze the app: each move smudged every stroke under it again.
/// Now a smudging stroke lifts as a picture at once (the layer with it less the layer
/// without it), so the moves cost nothing; put down, it's drawn once.
fn smudge_hold_and_move(gpu: Option<&Rc<Gpu>>) {
    let id = "cd-draw-2";
    if !brushes::exists(id) {
        return;
    }
    let (mut e, mut s) = engine(gpu);
    s.settings.editable_strokes = 200;
    brushes::pick(&mut s, id);
    s.set_brush_px(98.0);
    for k in 0..6 {
        line(&mut e, &s, 60.0, 900.0, 120.0 + k as f32 * 40.0);
    }
    let any: usize = e
        .painter
        .layer_tiles(e.painter.active_layer())
        .into_iter()
        .map(|(_, px)| px.iter().flatten().filter(|p| p[3] > 0).count())
        .sum();
    assert!(any > 2000, "it painted ({any} px)");
    let t0 = Instant::now();
    e.pointer(
        &mut s,
        Phase::Down,
        Sample {
            x: 400.0,
            y: 320.0,
            pressure: 0.8,
            tilt: (0.0, 0.0),
            ms: 1000,
        },
    );
    e.tick(&mut s, t0 + std::time::Duration::from_millis(600));
    assert!(s.tooling.line_sel.is_some(), "picked up");
    let mut worst = 0.0f64;
    for i in 1..=20u32 {
        let t = Instant::now();
        e.pointer(
            &mut s,
            Phase::Move,
            Sample {
                x: 400.0 + i as f32 * 6.0,
                y: 320.0 + i as f32 * 8.0,
                pressure: 0.8,
                tilt: (0.0, 0.0),
                ms: 1000 + i * 8,
            },
        );
        e.tick(&mut s, Instant::now());
        // (the first move lifts it: the layer drawn once without it)
        if i > 1 {
            worst = worst.max(t.elapsed().as_secs_f64() * 1e3);
        }
    }
    eprintln!("smudge drag: worst move {worst:.1} ms");
    assert!(e.float.is_some(), "lifted as a picture");
    assert!(
        worst < 20.0,
        "each move after the lift is cheap ({worst:.1} ms)"
    );
    let t = Instant::now();
    e.pointer(
        &mut s,
        Phase::Up,
        Sample {
            x: 520.0,
            y: 480.0,
            pressure: 0.0,
            tilt: (0.0, 0.0),
            ms: 1300,
        },
    );
    e.tick(&mut s, Instant::now());
    frame(&mut e, &s);
    eprintln!(
        "smudge drag: put down in {:.0} ms",
        t.elapsed().as_secs_f64() * 1e3
    );
    assert!(e.float.is_none(), "put down");
}

#[test]
fn a_big_smudging_stroke_moves_without_freezing() {
    smudge_hold_and_move(None);
}

#[test]
fn a_big_smudging_stroke_moves_without_freezing_on_the_gpu() {
    let Some(g) = gpu() else { return };
    smudge_hold_and_move(Some(&g));
}

/// A stroke the GPU can't take part of the way (here: the compositor busy) is the painter's
/// from there: it shows as it's drawn, not only when the pen lifts, and ends as the painter
/// paints it alone.
#[test]
fn a_stroke_the_gpu_cant_take_still_shows_as_it_is_drawn() {
    let Some(g) = gpu() else { return };
    let pt = |i: u32| {
        (
            100.0 + i as f32 * 12.0,
            150.0 + (i as f32 * 0.3).sin() * 30.0,
        )
    };
    let run = |gpu: Option<&Rc<Gpu>>| {
        let (mut e, s) = engine(gpu);
        let (x, y) = pt(0);
        e.down(&s, x, y, 0.7, (0.0, 0.3), 0);
        for i in 1..20 {
            let (x, y) = pt(i);
            e.moved(x, y, 0.7, (0.0, 0.3), i * 4);
            if i % 4 == 0 {
                frame(&mut e, &s);
            }
        }
        if let Some(link) = e.gpu_link.clone() {
            assert!(e.painter.stroke_on_gpu(), "the GPU paints the stroke");
            // (busy: the GPU can't take these)
            let _busy = link.comp.borrow_mut();
            for i in 20..30 {
                let (x, y) = pt(i);
                e.moved(x, y, 0.7, (0.0, 0.3), i * 4);
            }
            // (they go to the GPU with the frame)
            e.pen_flush();
            assert!(
                !e.painter.stroke_on_gpu(),
                "the painter took the stroke over"
            );
        } else {
            for i in 20..30 {
                let (x, y) = pt(i);
                e.moved(x, y, 0.7, (0.0, 0.3), i * 4);
            }
        }
        for i in 30..60 {
            let (x, y) = pt(i);
            e.moved(x, y, 0.7, (0.0, 0.3), i * 4);
            if i % 4 == 0 {
                frame(&mut e, &s);
            }
        }
        let before_up = tiles(&e);
        e.up();
        frame(&mut e, &s);
        (before_up, tiles(&e))
    };
    let (live, gpu_end) = run(Some(&g));
    let (_, cpu_end) = run(None);
    assert!(
        live.len() * 2 >= gpu_end.len() && !live.is_empty(),
        "the stroke shows before the pen lifts ({} of {} tiles)",
        live.len(),
        gpu_end.len()
    );
    let (most, over, painted) = apart(&cpu_end, &gpu_end);
    assert!(painted > 500, "the stroke painted");
    assert!(
        over * 1000 <= painted,
        "{over} of {painted} pixels differ by more than a level (at most {most})"
    );
}

/// The picture the GPU shows against the painter's own (most a channel differs, pixels off
/// by more than 40).
fn screen_vs_painter(e: &mut Engine, s: &State) -> (u8, usize) {
    let link = e.gpu_link.clone().unwrap();
    frame(e, s);
    let gp = link
        .comp
        .borrow_mut()
        .as_mut()
        .unwrap()
        .read_back(&link.gpu)
        .unwrap();
    super::frames::catch_up(e, s);
    e.frames.full = true;
    frames::picture(e, s);
    let cp = e.painter.rgba().to_vec();
    let mut most = 0u8;
    let mut off = 0usize;
    for (a, b) in gp.chunks(4).zip(cp.chunks(4)) {
        let d = (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap();
        most = most.max(d);
        off += (d > 40) as usize;
    }
    (most, off)
}

/// A snapped circle moved by its middle handle: the screen shows it only where it's been
/// moved to, while it's dragged and after (no copy left where it was).
#[test]
fn a_snapped_circle_moved_by_its_middle_leaves_no_copy_on_screen() {
    let Some(g) = gpu() else { return };
    let (mut e, mut s) = engine(Some(&g));
    s.settings.editable_strokes = 200;
    brushes::pick(&mut s, "deevad-2b-pencil");
    s.brush_scale = 4.0;
    let (cx, cy, r) = (300.0f32, 300.0f32, 100.0f32);
    let at = |i: u32| {
        let t = i as f32 / 72.0 * std::f32::consts::TAU;
        let rr = r + (t * 7.0).sin() * 5.0;
        (cx + rr * t.cos(), cy + rr * t.sin())
    };
    let pt = |x: f32, y: f32, ms: u32| Sample {
        x,
        y,
        pressure: 0.7,
        tilt: (0.0, 0.0),
        ms,
    };
    let (x, y) = at(0);
    e.pointer(&mut s, Phase::Down, pt(x, y, 0));
    for i in 1..=72u32 {
        let (x, y) = at(i);
        e.pointer(&mut s, Phase::Move, pt(x, y, i * 8));
        if i % 4 == 0 {
            frame(&mut e, &s);
        }
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    let (x, y) = at(72);
    e.pointer(&mut s, Phase::Up, pt(x, y, 1300));
    e.tick(&mut s, Instant::now());
    frame(&mut e, &s);
    assert!(
        !s.tooling.shape_handles.is_empty(),
        "snapped, its handles shown"
    );
    let (_, off) = screen_vs_painter(&mut e, &s);
    assert!(off < 50, "snapped: the screen is the painter's picture");
    // drag from the middle 300 px right
    let mut ms = 2000;
    e.pointer(&mut s, Phase::Down, pt(cx, cy, ms));
    e.tick(&mut s, Instant::now());
    for k in 1..=30u32 {
        ms += 8;
        e.pointer(&mut s, Phase::Move, pt(cx + 10.0 * k as f32, cy, ms));
        e.tick(&mut s, Instant::now());
        frame(&mut e, &s);
    }
    let (_, off) = screen_vs_painter(&mut e, &s);
    e.pointer(&mut s, Phase::Up, pt(cx + 300.0, cy, ms + 8));
    e.tick(&mut s, Instant::now());
    frame(&mut e, &s);
    let (_, off2) = screen_vs_painter(&mut e, &s);
    // left where it was?
    let w = e.painter.width() as usize;
    let rgba = e.painter.rgba();
    let ink_old = (0..W as usize)
        .filter(|&x| x < 420)
        .filter(|&x| rgba[(300 * w + x) * 4] < 200)
        .count();
    assert!(off < 50 && off2 < 50, "the screen is the painter's picture");
    assert!(ink_old < 5, "nothing left where it was");
}

/// As the window keeps the picture without a compositor: only the rectangle the engine says
/// changed goes up. Moving a stroke (held, dragged, put down, clicked away) leaves the
/// screen as the painter's picture.
#[test]
fn moving_a_stroke_on_the_cpu_sends_up_every_pixel_it_changed() {
    let (mut e, mut s) = engine(None);
    s.settings.editable_strokes = 200;
    brushes::pick(&mut s, "deevad-2b-pencil");
    s.brush_scale = 4.0;
    let (w, h) = (W as usize, H as usize);
    let mut screen = vec![0u8; w * h * 4];
    let up = |e: &mut Engine, s: &State, screen: &mut Vec<u8>| {
        if let Some((rgba, [x, y, rw, rh])) = e.picture(s) {
            // (as `Canvas::upload`: the whole picture, the rectangle of it sent up)
            assert_eq!(rgba.len(), w * h * 4);
            let (x, y) = (x as usize, y as usize);
            let (x1, y1) = ((x + rw as usize).min(w), (y + rh as usize).min(h));
            for row in y..y1 {
                let (a, b) = ((row * w + x) * 4, (row * w + x1) * 4);
                screen[a..b].copy_from_slice(&rgba[a..b]);
            }
        }
    };
    up(&mut e, &s, &mut screen);
    line(&mut e, &s, 60.0, 400.0, 100.0);
    up(&mut e, &s, &mut screen);
    let smp = |x: f32, y: f32, ms: u32| Sample {
        x,
        y,
        pressure: 0.8,
        tilt: (0.0, 0.0),
        ms,
    };
    e.pointer(&mut s, Phase::Down, smp(200.0, 100.0, 1000));
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(600),
    );
    up(&mut e, &s, &mut screen);
    for i in 1..=12u32 {
        e.pointer(
            &mut s,
            Phase::Move,
            smp(200.0, 100.0 + i as f32 * 10.0, 1000 + i * 8),
        );
        e.tick(&mut s, Instant::now());
        up(&mut e, &s, &mut screen);
    }
    e.pointer(&mut s, Phase::Up, smp(200.0, 220.0, 1200));
    e.tick(&mut s, Instant::now());
    up(&mut e, &s, &mut screen);
    e.pointer(&mut s, Phase::Down, smp(900.0, 550.0, 3000));
    e.pointer(&mut s, Phase::Up, smp(900.0, 550.0, 3010));
    e.tick(&mut s, Instant::now());
    up(&mut e, &s, &mut screen);
    e.painter.flush();
    let truth = e.painter.rgba().to_vec();
    let off = screen
        .chunks(4)
        .zip(truth.chunks(4))
        .filter(|(a, b)| (0..3).any(|c| a[c].abs_diff(b[c]) > 40))
        .count();
    assert!(
        off < 50,
        "{off} px of the screen aren't the painter's picture"
    );
}

/// As in the window, in real time: an ellipse and a snapped circle drawn, the circle held
/// on (picked), dragged and let go, the engine ticked and a frame made every 16 ms. The
/// screen (the GPU's picture) is the painter's all along: no copy where it was.
#[test]
fn a_picked_circle_dragged_in_real_time_leaves_no_copy_on_screen() {
    picked_circle_dragged(false);
}

/// As the person did: held on (picked up), let go where it was, then pressed again and
/// dragged. What floated for the first pick-up mustn't stay on the screen as a copy.
#[test]
fn a_circle_picked_let_go_then_dragged_leaves_no_copy_on_screen() {
    picked_circle_dragged(true);
}

fn picked_circle_dragged(let_go_first: bool) {
    let Some(g) = gpu() else { return };
    let (mut e, mut s) = engine(Some(&g));
    s.settings.editable_strokes = 200;
    s.settings.quick_shape = true;
    s.settings.hold_to_move = true;
    brushes::pick(&mut s, "deevad-2b-pencil");
    let t0 = Instant::now();
    let ms = |t0: Instant| t0.elapsed().as_millis() as u32;
    let smp = |x: f32, y: f32, ms: u32| Sample {
        x,
        y,
        pressure: 0.6,
        tilt: (0.0, 0.0),
        ms,
    };
    let step = |e: &mut Engine, s: &mut State, ph: Option<(Phase, f32, f32)>| {
        if let Some((p, x, y)) = ph {
            e.pointer(s, p, smp(x, y, ms(t0)));
        }
        e.tick(s, Instant::now());
        frame(e, s);
        std::thread::sleep(std::time::Duration::from_millis(16));
    };
    let ring = |cx: f32, cy: f32, r: f32, i: u32, n: u32| {
        let t = i as f32 / n as f32 * std::f32::consts::TAU;
        (cx + r * t.cos(), cy + r * t.sin() * 1.02)
    };
    // the circle, held still at its end to snap
    for (cx, cy, r) in [(300.0f32, 330.0f32, 110.0f32), (520.0, 150.0, 50.0)] {
        let (x, y) = ring(cx, cy, r, 0, 60);
        step(&mut e, &mut s, Some((Phase::Down, x, y)));
        for i in 1..=60 {
            let (x, y) = ring(cx, cy, r, i, 60);
            step(&mut e, &mut s, Some((Phase::Move, x, y)));
        }
        for _ in 0..40 {
            step(&mut e, &mut s, None);
        }
        let (x, y) = ring(cx, cy, r, 60, 60);
        step(&mut e, &mut s, Some((Phase::Up, x, y)));
        for _ in 0..30 {
            step(&mut e, &mut s, None);
        }
    }
    // hold on the small circle's edge (between its handles), then drag it left
    let k = std::f32::consts::FRAC_1_SQRT_2;
    let (hx, hy) = (520.0 + 50.0 * k, 150.0 + 51.0 * k);
    step(&mut e, &mut s, Some((Phase::Down, hx, hy)));
    for _ in 0..45 {
        step(&mut e, &mut s, Some((Phase::Move, hx, hy)));
    }
    assert!(s.tooling.line_sel.is_some(), "the circle was picked up");
    if let_go_first {
        e.pointer(&mut s, Phase::Up, smp(hx, hy, ms(t0)));
        assert!(e.float.is_none(), "let go where it was: nothing floats");
        for _ in 0..10 {
            step(&mut e, &mut s, None);
        }
        assert!(e.float.is_none(), "let go where it was: nothing floats");
        let (_, off) = screen_vs_painter(&mut e, &s);
        assert!(
            off < 50,
            "let go where it was: the screen is the painter's ({off} px off)"
        );
        let w = e.painter.width() as usize;
        let rgba = e.painter.rgba();
        let ink = (500..640)
            .filter(|&x| rgba[(150 * w + x) * 4] < 200)
            .count();
        assert!(ink > 0, "the circle is still where it was");
        step(&mut e, &mut s, Some((Phase::Down, hx, hy)));
    }
    let mut worst = 0;
    for k in 1..=40 {
        step(&mut e, &mut s, Some((Phase::Move, hx - 6.0 * k as f32, hy)));
        if k % 5 == 0 {
            let (_, off) = screen_vs_painter(&mut e, &s);
            worst = worst.max(off);
        }
    }
    step(&mut e, &mut s, Some((Phase::Up, hx - 240.0, hy)));
    let mut after = Vec::new();
    for _ in 0..6 {
        step(&mut e, &mut s, None);
        after.push(screen_vs_painter(&mut e, &s).1);
    }
    assert!(e.float.is_none(), "nothing floats once it's put down");
    assert!(
        worst < 50 && after.iter().all(|&o| o < 50),
        "a copy shows where it was"
    );
}

/// The first stroke on an empty cel (a new layer, a new project) starts its drawing and is
/// kept editable as the ones after it: it can be picked up and moved.
#[test]
fn the_first_stroke_on_an_empty_cel_is_editable() {
    let (mut e, mut s) = engine(None);
    s.settings.editable_strokes = 200;
    brushes::pick(&mut s, "deevad-2b-pencil");
    // a new project, as Home's New makes one
    e.apply(
        &mut s,
        &crate::state::Action::File(format!("{}1000x600@24", files::NEW_SIZED)),
    );
    for a in std::mem::take(&mut s.actions) {
        e.apply(&mut s, &a);
    }
    e.tick(&mut s, Instant::now());
    let layer = e.painter.active_layer();
    assert_eq!(
        e.painter.layer_drawing(layer),
        0,
        "a new project shows an empty cel"
    );
    ticked_line(&mut e, &mut s, 100.0);
    assert_ne!(
        e.painter.layer_drawing(layer),
        0,
        "the stroke started a drawing"
    );
    let list = tools::lines_tool::strokes_of(&mut e, layer);
    assert_eq!(list.len(), 1, "the first stroke is kept editable");
    // and a second one joins it
    ticked_line(&mut e, &mut s, 300.0);
    assert_eq!(tools::lines_tool::strokes_of(&mut e, layer).len(), 2);
}

/// A straight stroke across at `y`, the engine ticked before each frame, as the window does.
fn ticked_line(e: &mut Engine, s: &mut State, y: f32) {
    let smp = |x: f32, ms: u32| Sample {
        x,
        y,
        pressure: 0.8,
        tilt: (0.0, 0.0),
        ms,
    };
    e.pointer(s, Phase::Down, smp(60.0, 0));
    for i in 1..60u32 {
        e.pointer(s, Phase::Move, smp(60.0 + 340.0 * i as f32 / 59.0, i * 5));
        e.tick(s, Instant::now());
        frame(e, s);
    }
    e.pointer(s, Phase::Up, smp(400.0, 300));
    e.tick(s, Instant::now());
    frame(e, s);
}

/// (timing, by hand: `cargo test --release … shape_drag_costs -- --ignored --nocapture`)
#[test]
#[ignore]
fn shape_drag_costs() {
    let g = gpu();
    let (mut e, mut s) = engine(g.as_ref());
    s.settings.editable_strokes = 200;
    s.settings.quick_shape = true;
    if let Ok(b) = std::env::var("PROBE_BRUSH") {
        brushes::pick(&mut s, &b);
        s.brush_scale = std::env::var("PROBE_SCALE").map_or(1.0, |v| v.parse().unwrap());
    }
    let smp = |x: f32, y: f32, ms: u32| Sample {
        x,
        y,
        pressure: 0.6,
        tilt: (0.0, 0.0),
        ms,
    };
    let ring = |i: u32| {
        let t = i as f32 / 90.0 * std::f32::consts::TAU;
        (500.0 + 180.0 * t.cos(), 300.0 + 170.0 * t.sin())
    };
    let (x, y) = ring(0);
    e.pointer(&mut s, Phase::Down, smp(x, y, 0));
    for i in 1..=90 {
        let (x, y) = ring(i);
        e.pointer(&mut s, Phase::Move, smp(x, y, i * 8));
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    // held: the pen drags the snapped shape (turn and grow)
    let mut held = Vec::new();
    for k in 0..30 {
        let (x, y) = ring(90);
        let t = Instant::now();
        e.shape.held_painted = None;
        e.follow_held(x + k as f32 * 2.0, y + k as f32);
        held.push(t.elapsed().as_secs_f64() * 1000.0);
        frame(&mut e, &s);
    }
    e.pointer(&mut s, Phase::Up, smp(560.0, 330.0, 2000));
    e.tick(&mut s, Instant::now());
    // Move: the shape dragged by its middle
    e.apply(&mut s, &crate::state::Action::Other("Shape: edit".into()));
    e.pointer(&mut s, Phase::Down, smp(500.0, 300.0, 3000));
    let mut moved = Vec::new();
    for k in 1..=30u32 {
        let t = Instant::now();
        e.tools.lines.reshape_last = None;
        e.pointer(
            &mut s,
            Phase::Move,
            smp(500.0 + k as f32 * 3.0, 300.0, 3000 + k * 8),
        );
        moved.push(t.elapsed().as_secs_f64() * 1000.0);
        frame(&mut e, &s);
    }
    let avg = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    eprintln!(
        "held repaint: avg {:.2} ms, max {:.2}",
        avg(&held),
        held.iter().cloned().fold(0.0, f64::max)
    );
    eprintln!(
        "move reshape: avg {:.2} ms, max {:.2}",
        avg(&moved),
        moved.iter().cloned().fold(0.0, f64::max)
    );
}

/// A ring drawn with `brush`, held still to snap, dragged while still held (it turns and
/// grows), then let go; or with `edit`, let go, Edit on, and dragged by its middle. `slide`:
/// a drag's drawing counts as slow at once (it slides as pixels), else never. The layer's
/// pixels at the end, the stroke's kept shape, whether pixels slid, and how many pixels
/// differ from its strokes drawn again.
fn drag_a_shape(
    gpu: Option<&Rc<Gpu>>,
    brush: &str,
    eraser: bool,
    edit: bool,
    slide: bool,
) -> (
    Vec<u8>,
    Option<crate::shell::engine::quickshape::EditShape>,
    bool,
    u32,
) {
    let (mut e, mut s) = engine(gpu);
    let place = SHAPE_PLACE.with(|c| c.get());
    FLOAT_SEEN.with(|c| c.set((0, f32::MAX)));
    if place == PLACE_SKETCH {
        sketch::start_new(&mut e, &mut s);
        sketch::picture(&mut e, &mut s, W, H);
        // (zoomed in and moved: the floating pixels are shown through the view)
        if let Some(sk) = e.sketch.as_mut() {
            sk.view.zoom = 2.0;
            sk.view.cx = 37.0;
            sk.view.cy = -21.0;
        }
    }
    s.settings.editable_strokes = if SHAPE_BLEND.with(|c| c.get()) == brush::Blend::Normal {
        200
    } else {
        // (a line stroke has no blend mode: a blend stroke's shape is a plain stroke's)
        0
    };
    s.settings.quick_shape = true;
    brushes::pick(&mut s, brush);
    s.brush_scale = 2.0;
    s.panel.paint_blend = SHAPE_BLEND.with(|c| c.get());
    // (a styled layer: an outer stroke (the GPU makes its look) or an inner shadow (the
    // painter does), #960)
    let style = SHAPE_STYLE.with(|c| c.get());
    if style != 0 {
        let layer = e.painter.active_layer();
        let mut props = e
            .painter
            .layers()
            .iter()
            .find(|l| l.id == layer)
            .map(|l| l.props.clone())
            .expect("the active layer");
        if style == 1 {
            props.style.stroke.on = true;
            props.style.stroke.size = 6.0;
            props.style.stroke.opacity = 1.0;
        } else {
            props.style.inner.shadow.on = true;
        }
        assert!(e.painter.set_layer_props(layer, props, true));
        shape_frame(&mut e, &mut s);
    }
    if place == PLACE_MASK {
        let layer = e.painter.active_layer();
        assert!(e.painter.add_mask(layer));
        assert!(e.painter.set_mask_editing(layer, true));
        shape_frame(&mut e, &mut s);
    }
    e.slide_after = if slide {
        std::time::Duration::ZERO
    } else {
        std::time::Duration::MAX
    };
    if eraser {
        // (something to erase)
        line(&mut e, &s, 200.0, 800.0, 300.0);
        s.tool = Tool::Eraser;
    }
    let smp = |x: f32, y: f32, ms: u32| Sample {
        x,
        y,
        pressure: 0.6,
        tilt: (0.0, 0.0),
        ms,
    };
    let ring = |i: u32| {
        let t = i as f32 / 90.0 * std::f32::consts::TAU;
        (500.0 + 180.0 * t.cos(), 300.0 + 170.0 * t.sin())
    };
    let (x, y) = ring(0);
    e.pointer(&mut s, Phase::Down, smp(x, y, 0));
    for i in 1..=90 {
        let (x, y) = ring(i);
        e.pointer(&mut s, Phase::Move, smp(x, y, i * 8));
        if i % 4 == 0 {
            shape_frame(&mut e, &mut s);
        }
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(1500),
    );
    shape_frame(&mut e, &mut s);
    let mut slid = false;
    let (ex, ey) = ring(90);
    if edit {
        e.pointer(&mut s, Phase::Up, smp(ex, ey, 1000));
        e.tick(&mut s, Instant::now());
        shape_frame(&mut e, &mut s);
        e.apply(&mut s, &crate::state::Action::Other("Shape: edit".into()));
        e.pointer(&mut s, Phase::Down, smp(500.0, 300.0, 2000));
        for k in 1..=20u32 {
            e.tools.lines.reshape_last = None;
            e.pointer(
                &mut s,
                Phase::Move,
                smp(500.0 + k as f32 * 6.0, 300.0 + k as f32 * 2.0, 2000 + k * 8),
            );
            e.tick(&mut s, Instant::now());
            shape_frame(&mut e, &mut s);
            slid |= e.float.is_some();
            note_float(&e);
            // (a slide on the GPU doesn't hand the stroke to the painter, #960; a
            // sketchbook's does)
            if gpu.is_some() && e.float.is_some() && place != PLACE_SKETCH {
                let by = e.painted_by();
                assert!(
                    !by.contains("held shape"),
                    "{brush}: slid on the GPU ({by})"
                );
            }
        }
        e.pointer(&mut s, Phase::Up, smp(620.0, 340.0, 2400));
    } else {
        for k in 1..=20u32 {
            e.pointer(
                &mut s,
                Phase::Move,
                smp(ex + k as f32 * 3.0, ey + k as f32 * 5.0, 1000 + k * 8),
            );
            e.tick(
                &mut s,
                Instant::now() + std::time::Duration::from_millis(50),
            );
            shape_frame(&mut e, &mut s);
            slid |= e.float.is_some();
            note_float(&e);
            // (a slide on the GPU doesn't hand the stroke to the painter, #960; a
            // sketchbook's does)
            if gpu.is_some() && e.float.is_some() && place != PLACE_SKETCH {
                let by = e.painted_by();
                assert!(
                    !by.contains("held shape"),
                    "{brush}: slid on the GPU ({by})"
                );
            }
        }
        e.pointer(&mut s, Phase::Up, smp(ex + 60.0, ey + 100.0, 1400));
    }
    e.tick(&mut s, Instant::now());
    shape_frame(&mut e, &mut s);
    assert!(e.float.is_none(), "nothing left floating once let go");
    let layer = e.painter.active_layer();
    let d = e.painter.layer_drawing(layer);
    let kept = tools::lines_tool::strokes_of_drawing(&mut e, d)
        .into_iter()
        .rev()
        .find_map(|x| x.shape);
    // (on a mask: the mask; in a sketchbook: the page under the card, W × H of it)
    let px = match place {
        PLACE_MASK => e.painter.painted_rgba_box(layer, 0, 0, W as i32, H as i32),
        PLACE_SKETCH => {
            let (x, y) = e
                .sketch
                .as_ref()
                .map(|sk| sk.view.to_doc(0.0, 0.0))
                .unwrap();
            let (x, y) = (x.floor() as i32, y.floor() as i32);
            e.painter
                .painted_rgba_box(layer, x, y, x + W as i32, y + H as i32)
        }
        _ => e.painter.layer_rgba(layer),
    };
    if style != 0 {
        let st = canvas_only(as_tiles(e.painter.layer_styled_tiles(layer)));
        LAST_STYLED.with(|c| *c.borrow_mut() = st);
    }
    let diff = tools::lines_tool::redraw_diff(&mut e, layer);
    (px, kept, slid, diff)
}

/// [`frame`], or a sketchbook's picture (its own compositor paints there).
fn shape_frame(e: &mut Engine, s: &mut State) {
    if e.sketch.is_some() {
        sketch::picture(e, s, W, H);
    } else {
        frame(e, s);
    }
}

/// What floats now, noted in [`FLOAT_SEEN`]: the most pixels seen floating, and how far
/// (card px) the middle of their paint shows from the ring's middle, (500, 300).
fn note_float(e: &Engine) {
    let Some(f) = e.float.as_ref() else { return };
    let (mut n, mut sx, mut sy) = (0u32, 0f64, 0f64);
    for (i, p) in f.rgba.as_chunks::<4>().0.iter().enumerate() {
        if p[3] > 0 {
            n += 1;
            sx += (i as u32 % f.w) as f64;
            sy += (i as u32 / f.w) as f64;
        }
    }
    if n == 0 {
        return;
    }
    let (cx, cy) = (
        f.at.0 + (sx / n as f64) as f32,
        f.at.1 + (sy / n as f64) as f32,
    );
    let m = f.m;
    let (x, y) = (m[0] * cx + m[2] * cy + m[4], m[1] * cx + m[3] * cy + m[5]);
    let off = (x - 500.0).hypot(y - 300.0);
    FLOAT_SEEN.with(|c| {
        let (most, near) = c.get();
        c.set((most.max(n), near.min(off)));
    });
}

/// Held shapes slide as pixels on a layer's mask (the slide read the colour there, so
/// nothing floated and the shape was gone until let go) and in a sketchbook (it read the
/// painter's own small canvas; and the card shows the page through the view, zoomed and
/// moved here): the shape floats where it was drawn, and is let go as painting it at every
/// move leaves it.
fn shapes_slide_on_masks_and_sketchbooks(gpu: Option<&Rc<Gpu>>) {
    let w = W as usize;
    let look = |v: &[u8]| {
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        for (i, p) in v.as_chunks::<4>().0.iter().enumerate() {
            if p[3] > 0 {
                xs.push(i % w);
                ys.push(i / w);
            }
        }
        let n = xs.len();
        if n == 0 {
            return (0, [0; 4]);
        }
        xs.sort_unstable();
        ys.sort_unstable();
        let (lo, hi) = (n / 200, n - 1 - n / 200);
        (n, [xs[lo], ys[lo], xs[hi], ys[hi]])
    };
    for (place, name) in [(PLACE_MASK, "a mask"), (PLACE_SKETCH, "a sketchbook")] {
        SHAPE_PLACE.with(|c| c.set(place));
        for brush in ["aotz-006-ink-maru", "aotz-039-chalk"] {
            let what = format!("{brush} on {name}");
            let (painted, _, slid_a, _) = drag_a_shape(gpu, brush, false, false, false);
            let (slid_px, _, slid_b, _) = drag_a_shape(gpu, brush, false, false, true);
            let (floated, off) = FLOAT_SEEN.with(|c| c.get());
            let ((na, ba), (nb, bb)) = (look(&painted), look(&slid_px));
            eprintln!("{what}: {floated} px floated, {off:.1} px off; {na} / {nb} px painted");
            assert!(!slid_a, "{what}: fast enough, drawn at every move");
            assert!(slid_b, "{what}: slow, slid as pixels");
            assert!(floated > 500, "{what}: the shape floats ({floated} px)");
            assert!(
                off < 12.0,
                "{what}: it floats where it is ({off:.1} px off)"
            );
            assert!(na > 500, "{what}: painted ({na} px)");
            // (dragged out, the shape let go is bigger than it floated at first, and whole:
            // in a sketchbook it was made its shape only where the painter's own small
            // canvas is, the stroke as drawn left everywhere else)
            assert!(
                nb * 5 > floated as usize * 6,
                "{what}: the shape let go as dragged, whole ({nb} px, {floated} floated)"
            );
            assert!(
                na.abs_diff(nb) < na / 10,
                "{what}: as much paint ({na} against {nb})"
            );
            assert!(
                ba.iter().zip(&bb).all(|(a, b)| a.abs_diff(*b) <= 8),
                "{what}: in the same place ({ba:?} against {bb:?})"
            );
        }
    }
    SHAPE_PLACE.with(|c| c.set(PLACE_PLAIN));
}

#[test]
fn held_shapes_slide_on_masks_and_in_sketchbooks() {
    shapes_slide_on_masks_and_sketchbooks(None);
}

#[test]
fn held_shapes_slide_on_masks_and_in_sketchbooks_on_the_gpu() {
    let Some(g) = gpu() else { return };
    shapes_slide_on_masks_and_sketchbooks(Some(&g));
}

/// Heavy brushes painted again at every move of a held or edited shape held the window up
/// (seconds with a big chalk: "not responding"). Slow ones slide as pixels instead, painted
/// once where they're let go: the same shape in the same place as painting at every move
/// (the grain differs: each stroke is seeded afresh), and the canvas exactly its stroke.
fn slow_shapes_slide(gpu: Option<&Rc<Gpu>>) {
    let w = W as usize;
    // how much paint, and where its bulk lies: the box holding all but the outermost 0.5% of
    // painted pixels on each side (a chalk's scattered specks are random, and one stray speck
    // could move a plain bounding box by 10 px: #744)
    let look = |v: &[u8]| {
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        for (i, p) in v.as_chunks::<4>().0.iter().enumerate() {
            if p[3] > 0 {
                xs.push(i % w);
                ys.push(i / w);
            }
        }
        let n = xs.len();
        if n == 0 {
            return (0, [0; 4]);
        }
        xs.sort_unstable();
        ys.sort_unstable();
        let (lo, hi) = (n / 200, n - 1 - n / 200);
        (n, [xs[lo], ys[lo], xs[hi], ys[hi]])
    };
    for brush in ["aotz-039-chalk", "aotz-006-ink-maru", "deevad-2b-pencil"] {
        for edit in [false, true] {
            let what = format!("{brush} (edit {edit})");
            let (painted, shape_a, slid_a, diff_a) = drag_a_shape(gpu, brush, false, edit, false);
            let (slid_px, shape_b, slid_b, diff_b) = drag_a_shape(gpu, brush, false, edit, true);
            eprintln!("{what}: off its strokes drawn: {diff_a} px at every move, {diff_b} px slid");
            // (the GPU's redraw is the painter's within a level on all but a few in a hundred
            // pixels; the painter's own exactly)
            let ((na, ba), (nb, bb)) = (look(&painted), look(&slid_px));
            let most = 50.max(if gpu.is_some() { na / 100 } else { 0 }) as u32;
            // (Edit Shape slides a smudging brush's at once, however fast)
            assert!(edit || !slid_a, "{what}: fast enough, drawn at every move");
            assert!(slid_b, "{what}: slow, slid as pixels");
            assert!(shape_a.is_some(), "{what}: still an editable shape");
            assert_eq!(shape_a, shape_b, "{what}: the same shape kept");
            assert!(
                diff_b < most,
                "{what}: the canvas is its strokes drawn ({diff_b} px off)"
            );
            assert!(
                diff_a < most,
                "{what}: ({diff_a} px off drawn at every move)"
            );
            assert!(na > 500, "{what}: painted ({na} px)");
            assert!(
                na.abs_diff(nb) < na / 10,
                "{what}: as much paint ({na} against {nb})"
            );
            assert!(
                ba.iter().zip(&bb).all(|(a, b)| a.abs_diff(*b) <= 8),
                "{what}: in the same place ({ba:?} against {bb:?})"
            );
        }
    }
    // the Eraser's never slides (its pixels are what it took away)
    let (_, _, slid, _) = drag_a_shape(gpu, "aotz-039-chalk", true, false, true);
    assert!(!slid, "an erasing shape is never slid");
}

#[test]
fn slow_held_and_edited_shapes_slide_as_pixels() {
    slow_shapes_slide(None);
}

#[test]
fn slow_held_and_edited_shapes_slide_as_pixels_on_the_gpu() {
    let Some(g) = gpu() else { return };
    slow_shapes_slide(Some(&g));
}

const PLACE_PLAIN: u8 = 0;
const PLACE_MASK: u8 = 1;
const PLACE_SKETCH: u8 = 2;

thread_local! {
    /// The style [`drag_a_shape`]'s layer has: 0 none, 1 an outer stroke, 2 an inner shadow;
    /// and its styled look as the drag left it.
    static SHAPE_STYLE: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    static LAST_STYLED: std::cell::RefCell<Tiles> = const { std::cell::RefCell::new(Vec::new()) };
    /// Where [`drag_a_shape`] draws: [`PLACE_PLAIN`], [`PLACE_MASK`], [`PLACE_SKETCH`].
    static SHAPE_PLACE: std::cell::Cell<u8> = const { std::cell::Cell::new(PLACE_PLAIN) };
    /// What [`note_float`] saw: the most pixels floating, the nearest their middle showed.
    static FLOAT_SEEN: std::cell::Cell<(u32, f32)> = const { std::cell::Cell::new((0, f32::MAX)) };
    /// The blend mode [`drag_a_shape`] paints in.
    static SHAPE_BLEND: std::cell::Cell<brush::Blend> = const { std::cell::Cell::new(brush::Blend::Normal) };
}

/// A held shape on a styled layer (#960): slid as pixels on the GPU, not handed to the
/// painter, whether the GPU makes the layer's look (an outer stroke) or the painter does (an
/// inner shadow); its pixels and its look as the painter's.
#[test]
fn shapes_on_a_styled_layer_slide_as_pixels_on_the_gpu() {
    let Some(g) = gpu() else { return };
    for style in [1u8, 2] {
        SHAPE_STYLE.with(|c| c.set(style));
        // (brushes with no grain: an editable stroke is seeded afresh in each engine)
        for (brush, edit) in [
            ("aotz-006-ink-maru", false),
            ("aotz-006-ink-maru", true),
            ("deevad-liner", false),
        ] {
            let what = format!("{brush} style {style} edit {edit}");
            let (c, _, c_slid, _) = drag_a_shape(None, brush, false, edit, true);
            let cs = LAST_STYLED.with(|c| c.borrow().clone());
            let (gp, _, g_slid, _) = drag_a_shape(Some(&g), brush, false, edit, true);
            let gs = LAST_STYLED.with(|c| c.borrow().clone());
            assert!(c_slid && g_slid, "{what}: slid as pixels");
            let px = |v: &[u8]| v.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count();
            let off = c
                .as_chunks::<4>()
                .0
                .iter()
                .zip(gp.as_chunks::<4>().0)
                .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 1))
                .count();
            let (_, sover, spainted) = apart(&cs, &gs);
            eprintln!(
                "{what}: {off} of {} px off; look {sover} of {spainted} off",
                px(&c)
            );
            assert!(px(&c) > 1000, "{what}: painted");
            assert!(off <= px(&c) / 100, "{what}: its pixels, {off} off");
            assert!(
                sover <= spainted / 100,
                "{what}: its look, {sover} of {spainted} off"
            );
        }
    }
    SHAPE_STYLE.with(|c| c.set(0));
}

/// A held shape in a blend mode (#960): a plain stroke (a line stroke has no blend mode),
/// slid as pixels on the GPU, not handed to the painter; as the painter slides it.
#[test]
fn shapes_in_a_blend_mode_slide_as_pixels_on_the_gpu() {
    let Some(g) = gpu() else { return };
    SHAPE_BLEND.with(|c| c.set(brush::Blend::Multiply));
    for brush in ["aotz-006-ink-maru", "deevad-2b-pencil"] {
        hokusai::brushmodes::reset_get_color_rng();
        let (c, _, c_slid, _) = drag_a_shape(None, brush, false, false, true);
        hokusai::brushmodes::reset_get_color_rng();
        let (gp, _, g_slid, _) = drag_a_shape(Some(&g), brush, false, false, true);
        assert!(c_slid && g_slid, "{brush}: slid as pixels");
        let off = c
            .as_chunks::<4>()
            .0
            .iter()
            .zip(gp.as_chunks::<4>().0)
            .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 1))
            .count();
        let painted = c.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count();
        eprintln!("{brush} in Multiply: {off} of {painted} px off");
        assert!(painted > 1000, "{brush}: painted");
        assert!(off <= painted / 100, "{brush}: {off} of {painted} px off");
    }
    SHAPE_BLEND.with(|c| c.set(brush::Blend::Normal));
}

/// A stroke whose brush was slow to paint as it was drawn doesn't snap to a shape when the
/// pen rests: snapping paints it all again at once, and a big chalk stroke froze the app.
#[test]
fn a_stroke_slow_to_paint_doesnt_snap_when_the_pen_rests() {
    for (budget, snaps) in [
        (std::time::Duration::MAX, true),
        (std::time::Duration::ZERO, false),
    ] {
        let (mut e, mut s) = engine(None);
        s.settings.quick_shape = true;
        e.snap_budget = budget;
        let smp = |x: f32, y: f32, ms: u32| Sample {
            x,
            y,
            pressure: 0.6,
            tilt: (0.0, 0.0),
            ms,
        };
        let ring = |i: u32| {
            let t = i as f32 / 90.0 * std::f32::consts::TAU;
            (500.0 + 180.0 * t.cos(), 300.0 + 170.0 * t.sin())
        };
        let (x, y) = ring(0);
        e.pointer(&mut s, Phase::Down, smp(x, y, 0));
        for i in 1..=90 {
            let (x, y) = ring(i);
            e.pointer(&mut s, Phase::Move, smp(x, y, i * 8));
        }
        e.tick(
            &mut s,
            Instant::now() + std::time::Duration::from_millis(1500),
        );
        assert_eq!(e.shape.snapped, snaps, "budget {budget:?}");
        let (ex, ey) = ring(90);
        e.pointer(&mut s, Phase::Up, smp(ex, ey, 1000));
    }
}

/// Every bundled brush: a ring drawn, held still to snap, then let go. Whatever the brush,
/// the shape shows on the GPU while it's held (the dropped stroke's tiles going up again
/// mustn't wipe it), the lift keeps it (not blank), and it snaps as the painter's own stroke
/// would. Prints which brushes the GPU paints and which the painter still does.
#[test]
fn every_brush_snaps_on_the_gpu_and_keeps_its_shape() {
    let Some(g) = gpu() else {
        return;
    };
    let smp = |x: f32, y: f32, ms: u32| Sample {
        x,
        y,
        pressure: 0.6,
        tilt: (0.0, 0.0),
        ms,
    };
    let ring = |i: u32| {
        let t = i as f32 / 40.0 * std::f32::consts::TAU;
        (500.0 + 120.0 * t.cos(), 300.0 + 110.0 * t.sin())
    };
    // (a layer's painted pixels: alpha above nothing)
    let painted = |e: &Engine| -> usize {
        let l = e.painter.active_layer();
        e.painter
            .layer_rgba_box(l, 0, 0, W as i32, H as i32)
            .chunks(4)
            .filter(|p| p[3] > 8)
            .count()
    };
    let mut on_gpu = Vec::new();
    let mut on_cpu = Vec::new();
    let mut bad = Vec::new();
    for b in brushes::brushes().iter() {
        // (erasers on an empty layer paint nothing to see)
        if b.category == "erasers" {
            continue;
        }
        let run = |gpu: Option<&Rc<Gpu>>| -> (bool, bool, bool, usize) {
            let (mut e, mut s) = engine(gpu);
            s.settings.quick_shape = true;
            brushes::pick(&mut s, b.id);
            // (each at half its size: a software GPU on CI paints a big smudging brush
            // slower than its 5 s wait)
            s.brush_scale = 0.5;
            let (x, y) = ring(0);
            e.pointer(&mut s, Phase::Down, smp(x, y, 0));
            for i in 1..=40 {
                let (x, y) = ring(i);
                e.pointer(&mut s, Phase::Move, smp(x, y, i * 8));
                if i % 8 == 0 {
                    frame(&mut e, &s);
                }
            }
            let gpu_stroke = e.painter.stroke_on_gpu();
            e.tick(
                &mut s,
                Instant::now() + std::time::Duration::from_millis(1500),
            );
            frame(&mut e, &s);
            let snapped = e.shape.snapped;
            // the shape on the GPU while held: something in its tiles
            let shows = match (&e.gpu_link, e.painter.stroke_on_gpu()) {
                (Some(link), true) => {
                    let keys = e.painter.gpu_stroke_keys();
                    let l = e.painter.active_layer();
                    let src = frames::gpu::source_of(e.painter.layer_drawing(l), l);
                    let mut c = link.comp.borrow_mut();
                    c.as_mut()
                        .unwrap()
                        .read_tiles(&link.gpu, src, &keys)
                        .unwrap()
                        .iter()
                        .any(|(_, t)| {
                            t.as_ref()
                                .is_some_and(|t| t.iter().flatten().any(|p| p[3] > 0))
                        })
                }
                // (the painter's: its stroke is in the layer as it's painted)
                _ => painted(&e) > 0,
            };
            let (ex, ey) = ring(40);
            e.pointer(&mut s, Phase::Up, smp(ex, ey, 400));
            e.tick(&mut s, Instant::now());
            frame(&mut e, &s);
            (gpu_stroke, snapped, shows, painted(&e))
        };
        eprintln!("brush {}", b.id);
        let (cpu_snaps, cpu_shows, cpu_px) = {
            let r = run(None);
            (r.1, r.2, r.3)
        };
        let (gpu_stroke, snapped, shows, px) = run(Some(&g));
        if gpu_stroke {
            on_gpu.push(b.id);
        } else {
            on_cpu.push(b.id);
        }
        if snapped != cpu_snaps {
            bad.push(format!(
                "{}: snapped {snapped}, the painter's {cpu_snaps}",
                b.id
            ));
        }
        // (a stamp shows when the pen lifts, a blender on an empty layer never: only what
        // the painter shows while held must show on the GPU too)
        if cpu_shows && !shows {
            bad.push(format!("{}: nothing on the GPU while held", b.id));
        }
        if cpu_px > 0 && px == 0 {
            bad.push(format!(
                "{}: blank after the lift (the painter's: {cpu_px} px)",
                b.id
            ));
        }
    }
    eprintln!(
        "GPU paints {} brushes; the painter still paints {}: {:?}",
        on_gpu.len(),
        on_cpu.len(),
        on_cpu
    );
    assert!(
        bad.is_empty(),
        "{} brushes wrong:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

/// A big smudging brush (Chalk chunks, its dabs hundreds of pixels across) stays on the GPU,
/// painted by its wide passes, and paints what the painter paints.
#[test]
fn a_big_smudging_brush_paints_the_same_on_the_gpu() {
    let Some(g) = gpu() else { return };
    START.with(|c| c.set(300.0));
    LEN.with(|c| c.set(400.0));
    let (over, painted, on, _) = big_smudge(&g, "dirty-chalk-chunks", 6.0);
    eprintln!("chalk chunks ×6: {over} of {painted} px off by more than a level, GPU: {on}");
    assert!(on, "a big smudging stroke is the GPU's");
    assert!(painted > 0);
    assert!(over * 1000 <= painted, "{over} of {painted} px differ");
}

/// A big scattering brush stroked past the canvas's edge, on the GPU: what it lays off the
/// canvas (the painter's to paint: the GPU holds the canvas only) is painted aside, so the
/// pen's lift doesn't wait for it (seconds for a big fur brush), nor the next press; once
/// in, it's the painter's own stroke, off the canvas as on it.
#[test]
fn paint_off_the_canvas_is_painted_aside() {
    let Some(g) = gpu() else { return };
    let id = "experimental-fur";
    START.with(|c| c.set(-60.0));
    LEN.with(|c| c.set(W as f32 + 120.0));
    let run = |gpu: Option<&Rc<Gpu>>| {
        hokusai::brushmodes::reset_get_color_rng();
        let (mut e, mut s) = engine(gpu);
        brushes::pick(&mut s, id);
        s.brush_scale *= 3.0;
        let n = STEPS.with(|c| c.get());
        let at = |i: u32| {
            let u = i as f32 / (n - 1) as f32;
            (
                START.with(|c| c.get()) + u * LEN.with(|c| c.get()),
                20.0 + (u * 9.0).sin() * 15.0,
            )
        };
        let (x, y) = at(0);
        e.down(&s, x, y, 0.8, (0.0, 0.3), 0);
        for i in 1..n {
            let (x, y) = at(i);
            e.moved(x, y, 0.8, (0.0, 0.3), i * 4);
            if i % 4 == 0 {
                frame(&mut e, &s);
            }
        }
        let on = e.painter.stroke_on_gpu();
        e.up();
        let aside = e.painter.off_canvas_pending();
        // (the next press doesn't wait for it: the GPU's stroke doesn't reach there)
        let (x, y) = at(0);
        e.down(&s, x, y + 200.0, 0.8, (0.0, 0.3), 0);
        let still = e.painter.off_canvas_pending();
        e.abandon_stroke();
        frame(&mut e, &s);
        (tiles(&e), on, aside, still)
    };
    let (c, _, _, _) = run(None);
    let (gp, on, aside, still) = run(Some(&g));
    assert!(on, "the GPU paints it");
    assert!(aside, "its paint off the canvas is painted aside");
    let off = |t: &Tiles| t.iter().filter(|(k, _)| k.1 < 0 || k.0 < 0).count();
    assert!(off(&c) > 0, "(the stroke reaches off the canvas)");
    eprintln!(
        "off-canvas tiles: painter {} GPU {}; still painting at the next press: {still}",
        off(&c),
        off(&gp)
    );
    let (most, over, painted) = apart(&c, &gp);
    eprintln!("{id}: {over} of {painted} px off (at most {most})");
    assert!(
        over <= painted / 1000,
        "{over} of {painted} px differ: what's off the canvas is the painter's stroke"
    );
}

/// Every smudging brush at four times its size: the GPU (its wide passes, where a dab is
/// wide) paints what the painter paints.
#[test]
#[ignore = "every smudging brush, big: a few minutes"]
fn every_smudging_brush_big_paints_the_same_on_the_gpu() {
    let Some(g) = gpu() else { return };
    START.with(|c| c.set(300.0));
    LEN.with(|c| c.set(400.0));
    let mut bad = Vec::new();
    let mut cpu = Vec::new();
    let mut edges = Vec::new();
    let mut n = 0;
    for b in brushes::brushes() {
        let Some(src) = brushes::parsed(b.id) else {
            continue;
        };
        let sm = src.get(hokusai::BrushSetting::Smudge);
        if sm.base_value == 0.0 && sm.inputs.is_empty() {
            continue;
        }
        if !repeatable(b.id) {
            continue;
        }
        n += 1;
        let (mut over, mut painted, mut on, edge) = big_smudge(&g, b.id, 4.0);
        // (paint up to the canvas's edge: smudging there reads paint off the canvas, which
        // the painter keeps and the GPU doesn't have; again at half the size, then left out)
        if over * 1000 > painted.max(1) && edge {
            let edge2;
            (over, painted, on, edge2) = big_smudge(&g, b.id, 2.0);
            if over * 1000 > painted.max(1) && edge2 {
                eprintln!("  {}: reaches the canvas's edge (left out)", b.id);
                edges.push(b.id);
                continue;
            }
        }
        if !on {
            cpu.push(b.id);
        }
        if over * 1000 > painted.max(1) {
            eprintln!("✗ {}: {over} of {painted} px off", b.id);
            bad.push(b.id);
        }
    }
    eprintln!(
        "{n} smudging brushes big; the painter painted {}: {cpu:?}; at the edge {}: {edges:?}",
        cpu.len(),
        edges.len()
    );
    assert!(bad.is_empty(), "{} differ: {bad:?}", bad.len());
}

/// Editable strokes of a smudging brush (Chalk chunks over a pencil line, one of them past
/// the canvas's edge too) drawn again whole (a vector layer's redraw, as after a snapped
/// stroke lifts or Edit Shape): the GPU redraws them, and what it makes is the painter's
/// own redraw of the same strokes. (In one engine: editable strokes are seeded afresh each
/// time they're drawn, so two engines' strokes aren't the same.)
#[test]
fn a_smudging_brushs_editable_strokes_are_redrawn_on_the_gpu() {
    let Some(g) = gpu() else { return };
    for (name, strokes) in [
        (
            "pencil then chalk",
            vec![
                ("deevad-2b-pencil", 3.0, 300.0),
                ("dirty-chalk-chunks", 2.0, 290.0),
            ],
        ),
        ("big chalk", vec![("dirty-chalk-chunks", 5.0, 300.0)]),
    ] {
        let (mut e, mut s) = engine(Some(&g));
        s.settings.editable_strokes = 200;
        for (id, scale, y) in strokes {
            brushes::pick(&mut s, id);
            s.brush_scale = scale;
            line(&mut e, &s, 320.0, 680.0, y);
        }
        frame(&mut e, &s);
        let layer = e.painter.active_layer();
        let before = brush::gpu_redraws();
        assert!(tools::lines_tool::redraw_whole(&mut e, layer), "redrawn");
        let on_gpu = brush::gpu_redraws() > before;
        frame(&mut e, &s);
        let painted = e
            .painter
            .layer_tiles(layer)
            .into_iter()
            .map(|(_, px)| px.iter().flatten().filter(|p| p[3] > 0).count())
            .sum::<usize>();
        // the painter's own redraw of the same strokes, against what the GPU's made
        let diff = tools::lines_tool::redraw_diff(&mut e, layer) as usize;
        eprintln!("{name}: {diff} of {painted} px differ from the painter's redraw, GPU: {on_gpu}");
        assert!(painted > 0);
        assert!(
            diff * 100 <= painted,
            "{name}: {diff} of {painted} px differ"
        );
    }
}

/// A selection: a hard-edged box (x 200–700, y 180–420), or that box feathered (its edge
/// softened over 24 px).
fn selection_box(feathered: bool) -> Vec<u8> {
    let mut m = vec![0u8; (W * H) as usize];
    for y in 180..420 {
        for x in 200..700 {
            m[(y * W + x) as usize] = 255;
        }
    }
    if feathered {
        let soft = |v: f32| (v / 24.0).clamp(0.0, 1.0);
        for y in 0..H {
            for x in 0..W {
                let dx = (x as f32 - 200.0).min(700.0 - x as f32);
                let dy = (y as f32 - 180.0).min(420.0 - y as f32);
                m[(y * W + x) as usize] = (soft(dx.min(dy)) * 255.0).round() as u8;
            }
        }
    }
    m
}

/// Paint at pixels the selection leaves out (none of it there), in `t`.
fn outside(t: &Tiles, sel: &[u8]) -> usize {
    t.iter()
        .map(|((tx, ty), px)| {
            px.iter()
                .enumerate()
                .filter(|(i, p)| {
                    let (x, y) = (tx * 64 + (i % 64) as i32, ty * 64 + (*i / 64) as i32);
                    let held = x >= 0
                        && y >= 0
                        && x < W as i32
                        && y < H as i32
                        && sel[(y as u32 * W + x as u32) as usize] > 0;
                    p[3] > 0 && !held
                })
                .count()
        })
        .sum()
}

/// A stroke in a selection, painted on the GPU: held in as it's drawn (nothing outside it
/// shows), and as the painter holds it when it ends, pixel for pixel. A feathered selection's
/// strokes are the GPU's too (#960): the stroke's painted whole and held in over the layer as
/// it began, as the painter holds it, so the soft edge comes out the same.
#[test]
fn a_stroke_in_a_selection_is_held_in_on_the_gpu() {
    let Some(g) = gpu() else { return };
    for (id, feathered) in [
        ("deevad-2b-pencil", false),
        ("dirty-chalk-chunks", false),
        ("deevad-2b-pencil", true),
        ("dirty-chalk-chunks", true),
    ] {
        let sel = selection_box(feathered);
        let run = |gpu: Option<&Rc<Gpu>>| {
            hokusai::brushmodes::reset_get_color_rng();
            let (mut e, mut s) = engine(gpu);
            brushes::pick(&mut s, id);
            assert!(e.painter.restore_selection(&sel));
            // (the live check: what the GPU has of the stroke halfway, read back)
            let n = STEPS.with(|c| c.get());
            let at = |i: u32| {
                let u = i as f32 / (n - 1) as f32;
                let x = START.with(|c| c.get()) + u * LEN.with(|c| c.get());
                (x, H as f32 * 0.5 + (u * 9.0).sin() * 160.0)
            };
            let (x, y) = at(0);
            e.down(&s, x, y, 0.8, (0.0, 0.3), 0);
            let mut live = None;
            for i in 1..n {
                let (x, y) = at(i);
                e.moved(x, y, 0.8, (0.0, 0.3), i * 4);
                if i % 4 == 0 {
                    frame(&mut e, &s);
                }
                if i == n / 2
                    && let (Some(link), true) = (&e.gpu_link, e.painter.stroke_on_gpu())
                {
                    let keys = e.painter.gpu_stroke_keys();
                    let l = e.painter.active_layer();
                    let src = frames::gpu::source_of(e.painter.layer_drawing(l), l);
                    let mut c = link.comp.borrow_mut();
                    let t: Tiles = c
                        .as_mut()
                        .unwrap()
                        .read_tiles(&link.gpu, src, &keys)
                        .unwrap()
                        .into_iter()
                        .filter_map(|(k, t)| {
                            t.map(|t| (k, t.iter().flatten().copied().collect::<Vec<_>>()))
                        })
                        .collect();
                    live = Some(t);
                }
            }
            let on = e.painter.stroke_on_gpu();
            e.up();
            frame(&mut e, &s);
            s.tool = Tool::Brush;
            (tiles(&e), on, live)
        };
        let (c, _, _) = run(None);
        let (gp, on, live) = run(Some(&g));
        assert!(on, "{id}: the GPU paints a stroke in a selection");
        let live = live.expect("the GPU's stroke read back halfway");
        assert!(!live.is_empty(), "{id}: the stroke shows as it's drawn");
        assert_eq!(
            outside(&live, &sel),
            0,
            "{id}: nothing shows outside the selection"
        );
        assert_eq!(
            outside(&gp, &sel),
            0,
            "{id}: nothing lands outside the selection"
        );
        assert_eq!(outside(&c, &sel), 0, "{id}: (the painter's own) held in");
        let (most, over, painted) = apart(&c, &gp);
        eprintln!("{id} feathered {feathered}: {over} of {painted} px off (at most {most})");
        assert!(painted > 1000, "{id}: the stroke painted");
        let allowed = painted / 1000;
        assert!(
            over <= allowed,
            "{id} feathered {feathered}: {over} of {painted} pixels differ by more than a level \
             (at most {most})"
        );
    }
}

/// The tiles on the canvas only (off it, a smudging GPU stroke paints nothing, by design).
fn canvas_only(t: Tiles) -> Tiles {
    let (tw, th) = (W.div_ceil(64) as i32, H.div_ceil(64) as i32);
    t.into_iter()
        .filter(|((x, y), _)| *x >= 0 && *y >= 0 && *x < tw && *y < th)
        .collect()
}

/// Pixels as [`Tiles`] (painted ones only, in order).
fn as_tiles(v: Vec<((i32, i32), &hokusai::TilePixels)>) -> Tiles {
    let mut t: Tiles = v
        .into_iter()
        .map(|(k, px)| (k, px.iter().flatten().copied().collect::<Vec<_>>()))
        .filter(|(_, px)| px.iter().any(|p| p[3] != 0))
        .collect();
    t.sort_by_key(|x| x.0);
    t
}

/// Where a stroke is painted that isn't a plain layer's colour: a mask being painted, an
/// adjustment layer's mask, a styled layer, and a styled layer's mask.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Target {
    Mask,
    Adjustment,
    Styled,
    StyledMask,
}

/// Strokes on masks, adjustment layers and styled layers, painted on the GPU: as the
/// painter paints them, pixel for pixel (the mask's, or the layer's own pixels and its styled
/// look); a styled layer's look follows the stroke as it's drawn; one undo step takes it.
#[test]
fn strokes_on_masks_adjustments_and_styled_layers_paint_on_the_gpu() {
    let Some(g) = gpu() else { return };
    for target in [
        Target::Mask,
        Target::Adjustment,
        Target::Styled,
        Target::StyledMask,
    ] {
        for id in ["deevad-2b-pencil", "dirty-chalk-chunks"] {
            let run = |gpu: Option<&Rc<Gpu>>| {
                hokusai::brushmodes::reset_get_color_rng();
                let (mut e, mut s) = engine(gpu);
                brushes::pick(&mut s, id);
                let mut layer = e.painter.active_layer();
                // (paint under the mask, for it to hide: with a brush that doesn't smudge, so
                // only the stroke on the target is measured)
                brushes::pick(&mut s, "deevad-2b-pencil");
                stroke(&mut e, &s, H as f32 * 0.4, gpu.is_some());
                brushes::pick(&mut s, id);
                if matches!(target, Target::Styled | Target::StyledMask) {
                    let mut props = e
                        .painter
                        .layers()
                        .iter()
                        .find(|l| l.id == layer)
                        .unwrap()
                        .props
                        .clone();
                    props.style.stroke.on = true;
                    props.style.stroke.size = 6.0;
                    props.style.stroke.opacity = 1.0;
                    assert!(e.painter.set_layer_props(layer, props, true));
                }
                match target {
                    Target::Mask | Target::StyledMask => {
                        assert!(e.painter.add_mask(layer));
                        assert!(e.painter.set_mask_editing(layer, true));
                    }
                    Target::Adjustment => {
                        let adj = brush::adjust::ColourAdjust {
                            hue: 40.0,
                            ..Default::default()
                        };
                        layer = e.painter.add_adjustment_layer("Hue", adj, "");
                        assert_ne!(layer, 0);
                        assert!(e.painter.is_editing_mask());
                    }
                    Target::Styled => {}
                }
                frame(&mut e, &s);
                let styled_before = styled_now(&e, layer);
                let steps = e.painter.history_steps().0.len();
                let n = STEPS.with(|c| c.get());
                let at = |i: u32| {
                    let u = i as f32 / (n - 1) as f32;
                    let x = START.with(|c| c.get()) + u * LEN.with(|c| c.get());
                    (x, H as f32 * 0.5 + (u * 9.0).sin() * 60.0)
                };
                let (x, y) = at(0);
                e.down(&s, x, y, 0.8, (0.0, 0.3), 0);
                let mut live = false;
                for i in 1..n {
                    let (x, y) = at(i);
                    e.moved(x, y, 0.8, (0.0, 0.3), i * 4);
                    if i % 4 == 0 {
                        frame(&mut e, &s);
                    }
                    if i == n / 2 {
                        live = styled_now(&e, layer) > styled_before;
                    }
                }
                let on = e.painter.stroke_on_gpu();
                e.up();
                frame(&mut e, &s);
                let painted = canvas_only(as_tiles(e.painter.painted_tiles(layer)));
                let styled = canvas_only(as_tiles(e.painter.layer_styled_tiles(layer)));
                let one_step = e.painter.history_steps().0.len() == steps + 1;
                e.apply(&mut s, &crate::state::Action::Undo);
                frame(&mut e, &s);
                let undone = canvas_only(as_tiles(e.painter.painted_tiles(layer)));
                (painted, styled, on, live, one_step, undone)
            };
            let (c, cs, _, _, _, cu) = run(None);
            let (gp, gs, on, live, one_step, gu) = run(Some(&g));
            let what = format!("{id} on {target:?}");
            assert!(on, "{what}: the GPU paints the stroke");
            assert!(one_step, "{what}: one step");
            let (umost, uover, upainted) = apart(&cu, &gu);
            eprintln!("{what} (undone): {uover} of {upainted} px off (at most {umost})");
            assert!(uover <= upainted / 1000, "{what}: undo takes it");
            let (most, over, painted) = apart(&c, &gp);
            eprintln!("{what}: {over} of {painted} px off (at most {most})");
            assert!(painted > 1000, "{what}: the stroke painted");
            assert!(
                over <= painted / 1000,
                "{what}: {over} of {painted} pixels differ by more than a level (at most {most})"
            );
            if matches!(target, Target::Styled | Target::StyledMask) {
                if target == Target::Styled {
                    assert!(
                        live,
                        "{what}: the layer's look follows the stroke as it's drawn"
                    );
                }
                let (most, over, painted) = apart(&cs, &gs);
                eprintln!("{what} (styled): {over} of {painted} px off (at most {most})");
                assert!(
                    over <= painted / 1000,
                    "{what}: its look, {over} of {painted} pixels off (at most {most})"
                );
            }
        }
    }
}

/// A sketchbook's strokes, painted on the GPU in its own window of the endless page: far
/// from the start, over each other, and one far enough away to move the window. As the
/// painter paints them, pixel for pixel; they show as they're drawn (read back batch by
/// batch); undo takes the last one.
#[test]
fn sketchbook_strokes_paint_on_the_gpu() {
    let Some(g) = gpu() else { return };
    // (smudging brushes too, #960: the tiles they read are put up in the window with those
    // they paint; the second stroke smudges the first)
    for id in [
        "deevad-2b-pencil",
        "deevad-liner",
        "aotz-006-ink-maru",
        "classic-blend-paint",
        "dirty-chalk-chunks",
    ] {
        let run = |gpu: Option<&Rc<Gpu>>| {
            hokusai::brushmodes::reset_get_color_rng();
            let (mut e, mut s) = engine(gpu);
            sketch::start_new(&mut e, &mut s);
            brushes::pick(&mut s, id);
            let mut on_all = true;
            let mut live = true;
            for (k, (ox, oy)) in [(-4000.0, 7000.0), (-3500.0, 7100.0), (30000.0, -12000.0)]
                .into_iter()
                .enumerate()
            {
                let n = 120u32;
                let at = |i: u32| {
                    let u = i as f32 / (n - 1) as f32;
                    (ox + u * 2500.0, oy + (u * 9.0).sin() * 200.0)
                };
                let before = tiles(&e).len();
                let (x, y) = at(0);
                e.down(&s, x, y, 0.8, (0.0, 0.3), 0);
                for i in 1..n {
                    let (x, y) = at(i);
                    e.moved(x, y, 0.8, (0.0, 0.3), i * 4);
                    if i % 4 == 0 {
                        sketch::picture(&mut e, &mut s, 800, 600);
                    }
                    if i == n / 2 && k != 1 {
                        live &= tiles(&e).len() > before;
                    }
                }
                on_all &= e.painter.stroke_on_gpu();
                e.up();
                sketch::picture(&mut e, &mut s, 800, 600);
            }
            let all = tiles(&e);
            e.apply(&mut s, &crate::state::Action::Undo);
            sketch::picture(&mut e, &mut s, 800, 600);
            (all, tiles(&e), on_all, live)
        };
        let (c, cu, _, _) = run(None);
        let (gp, gu, on, live) = run(Some(&g));
        assert!(on, "{id}: the GPU paints every sketchbook stroke");
        assert!(live, "{id}: the strokes show as they're drawn");
        let (most, over, painted) = apart(&c, &gp);
        eprintln!("{id} (sketchbook): {over} of {painted} px off (at most {most})");
        assert!(painted > 3000, "{id}: the strokes painted");
        assert!(
            over <= painted / 1000,
            "{id}: {over} of {painted} pixels differ by more than a level (at most {most})"
        );
        let (_, over, painted) = apart(&cu, &gu);
        assert!(
            over <= painted / 1000,
            "{id}: undo, {over} of {painted} off"
        );
    }
}

/// Clone strokes painted on the GPU: copying from the layer or from what you see, plain
/// or healed, as the painter paints them, pixel for pixel (on the canvas: off it, a GPU
/// clone stroke copies nothing, as a smudging one).
#[test]
fn clone_and_heal_strokes_paint_on_the_gpu() {
    let Some(g) = gpu() else { return };
    for (heal, all_layers) in [(false, false), (true, false), (false, true), (true, true)] {
        for id in ["deevad-2b-pencil", "dirty-chalk-chunks"] {
            let run = |gpu: Option<&Rc<Gpu>>| {
                hokusai::brushmodes::reset_get_color_rng();
                let (mut e, mut s) = engine(gpu);
                // (paint to copy: a thick coloured band, with a brush that doesn't smudge)
                brushes::pick(&mut s, "deevad-2b-pencil");
                s.colour = [0.9, 0.4, 0.1, 1.0];
                s.brush_scale *= 3.0;
                stroke(&mut e, &s, H as f32 * 0.3, gpu.is_some());
                brushes::pick(&mut s, id);
                s.tool = Tool::Clone;
                s.tooling.clone_heal = heal;
                s.tooling.clone_all_layers = all_layers;
                s.tooling.clone_aligned = true;
                s.tooling.clone_from = Some((300.0, H as f32 * 0.3));
                let save = (START.with(|c| c.get()), LEN.with(|c| c.get()));
                START.with(|c| c.set(200.0));
                LEN.with(|c| c.set(500.0));
                stroke(&mut e, &s, H as f32 * 0.7, gpu.is_some());
                START.with(|c| c.set(save.0));
                LEN.with(|c| c.set(save.1));
                frame(&mut e, &s);
                (canvas_only(tiles(&e)), ON_GPU.with(|c| c.get()))
            };
            let (c, _) = run(None);
            let (gp, on) = run(Some(&g));
            let what = format!("{id} heal {heal} all layers {all_layers}");
            assert!(on, "{what}: the GPU paints the clone stroke");
            let (most, over, painted) = apart(&c, &gp);
            eprintln!("{what}: {over} of {painted} px off (at most {most})");
            assert!(painted > 2000, "{what}: something painted");
            assert!(
                over <= painted / 1000,
                "{what}: {over} of {painted} pixels differ by more than a level (at most {most})"
            );
        }
    }
}

/// A clone stroke in a soft (feathered) selection (#960): the GPU copies from the picture
/// as the stroke began and holds the stroke in against the layer as it began, as the
/// painter does, pixel for pixel; it's the GPU's.
#[test]
fn a_clone_stroke_in_a_soft_selection_paints_on_the_gpu() {
    let Some(g) = gpu() else { return };
    let sel = selection_box(true);
    for heal in [false, true] {
        for id in ["deevad-2b-pencil", "dirty-chalk-chunks"] {
            let run = |gpu: Option<&Rc<Gpu>>| {
                hokusai::brushmodes::reset_get_color_rng();
                let (mut e, mut s) = engine(gpu);
                // (paint to copy, and paint under the stroke for its edge to hold against)
                brushes::pick(&mut s, "deevad-2b-pencil");
                s.colour = [0.9, 0.4, 0.1, 1.0];
                s.brush_scale *= 3.0;
                stroke(&mut e, &s, H as f32 * 0.2, gpu.is_some());
                s.colour = [0.2, 0.5, 0.9, 1.0];
                stroke(&mut e, &s, H as f32 * 0.55, gpu.is_some());
                assert!(e.painter.restore_selection(&sel));
                brushes::pick(&mut s, id);
                s.brush_scale *= 2.0;
                s.tool = Tool::Clone;
                s.tooling.clone_heal = heal;
                s.tooling.clone_aligned = true;
                s.tooling.clone_from = Some((300.0, H as f32 * 0.2));
                // (across the selection's soft edge, left and right)
                let save = (START.with(|c| c.get()), LEN.with(|c| c.get()));
                START.with(|c| c.set(120.0));
                LEN.with(|c| c.set(700.0));
                stroke(&mut e, &s, H as f32 * 0.5, gpu.is_some());
                START.with(|c| c.set(save.0));
                LEN.with(|c| c.set(save.1));
                let by = e.painted_by();
                frame(&mut e, &s);
                (canvas_only(tiles(&e)), by)
            };
            let (c, _) = run(None);
            let (gp, by) = run(Some(&g));
            let what = format!("{id} heal {heal}");
            assert_eq!(by, "the GPU", "{what}: the GPU paints it");
            let (most, over, painted) = apart(&c, &gp);
            eprintln!("{what}: {over} of {painted} px off (at most {most})");
            assert!(painted > 2000, "{what}: something painted");
            assert!(
                over <= painted / 1000,
                "{what}: {over} of {painted} pixels differ by more than a level (at most {most})"
            );
        }
    }
}

/// Brush engines that read the paint as they go, painted on the GPU in its one-dab-at-a-time
/// pass: bristle smear (each hair dab's colour leans to the paint under it) and Deform (the
/// paint pushed, grown, shrunk, swirled or smeared). As the painter paints them, pixel for
/// pixel.
#[test]
fn smear_and_deform_strokes_paint_on_the_gpu() {
    let Some(g) = gpu() else { return };
    // (#961: a Deform step this size is over 96 px across, so it's moved over the whole GPU
    // in the wide passes; the bristle brush big too, its hairs still thin dabs)
    for (spec, big) in [
        "bristle hairs=10 spread=1 load=0.8 smear=0.7",
        "deform mode=push strength=0.8",
        "deform mode=grow strength=0.6",
        "deform mode=shrink strength=0.6",
        "deform mode=swirl strength=0.7",
        "deform mode=smear strength=0.6",
    ]
    .into_iter()
    .map(|s| (s, false))
    .chain([("bristle hairs=10 spread=1 load=0.8 smear=0.7", true)])
    {
        let run = |gpu: Option<&Rc<Gpu>>| {
            hokusai::brushmodes::reset_get_color_rng();
            let (mut e, mut s) = engine(gpu);
            // (paint to move: a thick band of colour, with a brush that doesn't smudge)
            brushes::pick(&mut s, "deevad-2b-pencil");
            s.colour = [0.2, 0.5, 0.9, 1.0];
            s.brush_scale *= 4.0;
            stroke(&mut e, &s, H as f32 * 0.5, gpu.is_some());
            brushes::pick(&mut s, "deevad-2b-pencil");
            s.colour = [0.9, 0.3, 0.1, 1.0];
            s.brush_scale *= if big { 8.0 } else { 3.0 };
            s.tooling.engine_try = Some(spec.into());
            let save = (START.with(|c| c.get()), LEN.with(|c| c.get()));
            // (big: well inside the canvas, the step's reach too: what Deform reads off the
            // canvas is the painter's only)
            START.with(|c| c.set(if big { 400.0 } else { 150.0 }));
            LEN.with(|c| c.set(if big { 300.0 } else { 600.0 }));
            stroke(&mut e, &s, H as f32 * 0.5, gpu.is_some());
            START.with(|c| c.set(save.0));
            LEN.with(|c| c.set(save.1));
            frame(&mut e, &s);
            (canvas_only(tiles(&e)), ON_GPU.with(|c| c.get()))
        };
        let spec = &format!("{spec}{}", if big { " (big)" } else { "" });
        let (c, _) = run(None);
        let wide = krayumi_gpu::wide_dabs();
        let (gp, on) = run(Some(&g));
        let wide = krayumi_gpu::wide_dabs() - wide;
        assert!(on, "{spec}: the GPU paints the stroke");
        let (most, over, painted) = apart(&c, &gp);
        eprintln!("{spec}: {over} of {painted} px off (at most {most}); {wide} wide dabs");
        assert!(
            !spec.starts_with("deform") || wide > 0,
            "{spec}: its steps went over the whole GPU (the wide passes)"
        );
        assert!(painted > 3000, "{spec}: something painted");
        assert!(
            over <= painted / 1000,
            "{spec}: {over} of {painted} pixels differ by more than a level (at most {most})"
        );
    }
}

/// A big brush's first touch and its pen lift on a 4K canvas, on the GPU: how long the press
/// and the first move take (with their frames), and how long the lift takes, for a first
/// stroke and for later ones. `KRAYUMI_BRUSHES`, `SIZE` as `gpu_strokes_speed`.
#[test]
#[ignore = "timing: run in release"]
fn big_brush_touch_and_lift() {
    let Some(g) = gpu() else { return };
    let ids: Vec<String> = std::env::var("KRAYUMI_BRUSHES")
        .map(|v| v.split(',').map(String::from).collect())
        .unwrap_or_else(|_| vec!["dirty-chalk-chunks".into(), "deevad-2b-pencil".into()]);
    let size: f32 = std::env::var("SIZE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8.0);
    let (w, h) = (3840u32, 2160u32);
    for id in &ids {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.settings.editable_strokes = 0;
        s.view.doc_w = w;
        s.view.doc_h = h;
        s.tool = Tool::Brush;
        let mut e = Engine::new(w, h);
        frames::tick(&mut e, &mut s, Instant::now());
        let comp = Compositor::new(&g, w, h, brush::srgb_table(), 920 << 20).unwrap();
        let link = GpuLink {
            gpu: g.clone(),
            comp: Rc::new(RefCell::new(Some(comp))),
        };
        e.gpu_link = Some(link.clone());
        brushes::pick(&mut s, id);
        s.brush_scale = size;
        let frame = |e: &mut Engine, s: &State| {
            let mut c = link.comp.borrow_mut();
            let comp = c.as_mut().unwrap();
            let _ = frames::gpu::picture(e, s, &g, comp);
            comp.composite_pending(&g).unwrap();
        };
        frame(&mut e, &s);
        // (as the window does once its first frame is up: the brush passes made ahead)
        let t = Instant::now();
        link.comp
            .borrow_mut()
            .as_mut()
            .unwrap()
            .prepare_painting(&g)
            .unwrap();
        eprintln!(
            "{id}: brush passes made ahead in {:.1} ms",
            t.elapsed().as_secs_f64() * 1e3
        );
        let mut ms = 0u32;
        for k in 0..3 {
            let y = 500.0 + k as f32 * 500.0;
            let t = Instant::now();
            e.down(&s, 400.0, y, 0.8, (0.0, 0.0), ms);
            let down = t.elapsed().as_secs_f64() * 1e3;
            let t = Instant::now();
            ms += 6;
            e.moved(406.0, y, 0.8, (0.0, 0.0), ms);
            let moved = t.elapsed().as_secs_f64() * 1e3;
            let t = Instant::now();
            frame(&mut e, &s);
            let first_frame = t.elapsed().as_secs_f64() * 1e3;
            for i in 2..200u32 {
                ms += 6;
                e.moved(400.0 + i as f32 * 15.0, y, 0.8, (0.0, 0.0), ms);
                frame(&mut e, &s);
            }
            let on = e.painter.stroke_on_gpu();
            let t = Instant::now();
            e.up();
            let up = t.elapsed().as_secs_f64() * 1e3;
            let t = Instant::now();
            frame(&mut e, &s);
            let lift_frame = t.elapsed().as_secs_f64() * 1e3;
            eprintln!(
                "{id} size {size} stroke {k} (GPU {on}): down {down:.1}, first move {moved:.1}, \
                 first frame {first_frame:.1}, up {up:.1}, frame after {lift_frame:.1} ms"
            );
        }
    }
}

/// The brush passes can be made ahead of the first stroke (the window does, once its first
/// frame is up), and a stroke then paints with them.
#[test]
fn brush_passes_are_made_ahead() {
    let Some(g) = gpu() else { return };
    let (mut e, s) = engine(Some(&g));
    {
        let link = e.gpu_link.clone().unwrap();
        let mut c = link.comp.borrow_mut();
        let c = c.as_mut().unwrap();
        assert!(!c.painting_ready(), "not until asked for");
        c.prepare_painting(&g).unwrap();
        assert!(c.painting_ready());
    }
    stroke(&mut e, &s, H as f32 * 0.5, true);
    assert!(ON_GPU.with(|c| c.get()), "the GPU paints the stroke");
    assert!(!tiles(&e).is_empty(), "it painted");
}

/// A long GPU stroke is read back as it goes: the tiles the brush has left are the painter's
/// before the pen lifts (so the lift has only the rest to read), and the stroke still ends
/// as the painter paints it, pixel for pixel, one undo step.
#[test]
fn a_long_stroke_is_read_back_as_it_goes() {
    let Some(g) = gpu() else { return };
    let run = |gpu: Option<&Rc<Gpu>>| {
        let (mut e, mut s) = engine(gpu);
        brushes::pick(&mut s, "deevad-2b-pencil");
        s.brush_scale *= 3.0;
        let n = 160u32;
        let at = |i: u32| {
            let u = i as f32 / (n - 1) as f32;
            (
                -20.0 + u * (W as f32 + 40.0),
                H as f32 * 0.5 + (u * 7.0).sin() * 150.0,
            )
        };
        let (x, y) = at(0);
        e.down(&s, x, y, 0.8, (0.0, 0.3), 0);
        let mut mid = 0;
        for i in 1..n {
            let (x, y) = at(i);
            e.moved(x, y, 0.8, (0.0, 0.3), i * 4);
            if i % 4 == 0 {
                frame(&mut e, &s);
            }
            if i == n - 10 {
                mid = canvas_only(tiles(&e)).len();
            }
        }
        let steps = e.painter.history_steps().0.len();
        e.up();
        frame(&mut e, &s);
        let one = e.painter.history_steps().0.len() == steps + 1;
        (canvas_only(tiles(&e)), mid, one)
    };
    let (c, _, _) = run(None);
    let (gp, mid, one) = run(Some(&g));
    assert!(one, "one undo step");
    assert!(
        mid > gp.len() / 2,
        "most of it read back before the lift ({mid} of {} tiles)",
        gp.len()
    );
    let (most, over, painted) = apart(&c, &gp);
    assert!(painted > 3000, "it painted");
    assert!(
        over <= painted / 1000,
        "{over} of {painted} pixels differ (at most {most})"
    );
}

/// Blend strokes painted on the GPU: the stroke's dabs into a buffer of its own, laid over
/// the layer as it was before it, as the painter lays them: brush blend modes, a glaze, alpha
/// lock, a dual brush. Pixel for pixel; it shows as it's drawn; undo takes it.
#[test]
fn blend_strokes_paint_on_the_gpu() {
    use crate::shell::engine::brushes as br;
    let Some(g) = gpu() else { return };
    let home = crate::paths::test_root().join(format!("blend-{:?}", std::thread::current().id()));
    crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home));
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Case {
        Mode(brush::Blend),
        Glaze,
        AlphaLock,
        Dual,
    }
    let cases = [
        Case::Mode(brush::Blend::Multiply),
        Case::Mode(brush::Blend::Color),
        Case::Mode(brush::Blend::Overlay),
        Case::Mode(brush::Blend::Screen),
        Case::Glaze,
        Case::AlphaLock,
        Case::Dual,
    ];
    for case in cases {
        // (a dual brush is kept app-wide, in My brushes: on a brush no other check paints
        // with, as they run side by side)
        let id = if case == Case::Dual {
            "classic-pencil"
        } else {
            "deevad-2b-pencil"
        };
        let run = |gpu: Option<&Rc<Gpu>>| {
            let (mut e, mut s) = engine(gpu);
            // (paint under it, in another colour)
            br::pick(&mut s, id);
            s.colour = [0.2, 0.5, 0.9, 1.0];
            s.brush_scale *= 3.0;
            stroke(&mut e, &s, H as f32 * 0.5, gpu.is_some());
            s.colour = [0.9, 0.4, 0.1, 1.0];
            match case {
                Case::Mode(m) => s.panel.paint_blend = m,
                Case::Glaze => br::set_glaze(&mut s, true),
                Case::AlphaLock => {
                    s.panel.paint_blend = brush::Blend::Multiply;
                    let l = e.painter.active_layer();
                    let mut p = e
                        .painter
                        .layers()
                        .iter()
                        .find(|x| x.id == l)
                        .unwrap()
                        .props
                        .clone();
                    p.alpha_lock = true;
                    assert!(e.painter.set_layer_props(l, p, false));
                }
                Case::Dual => {
                    let mut t = br::texture(id);
                    t.dual_brush = Some(br::DualBrush {
                        id: "studio-stipple".into(),
                        ..br::DualBrush::default()
                    });
                    br::mine::set_texture_of(id, Some(t));
                }
            }
            let n = STEPS.with(|c| c.get());
            let at = |i: u32| {
                let u = i as f32 / (n - 1) as f32;
                (
                    START.with(|c| c.get()) + u * LEN.with(|c| c.get()),
                    H as f32 * 0.5 + (u * 9.0).sin() * 60.0,
                )
            };
            let (x, y) = at(0);
            e.down(&s, x, y, 0.8, (0.0, 0.3), 0);
            let mut live = None;
            for i in 1..n {
                let (x, y) = at(i);
                e.moved(x, y, 0.8, (0.0, 0.3), i * 4);
                if i % 4 == 0 {
                    frame(&mut e, &s);
                }
                if i == n / 2
                    && let (Some(link), true) = (&e.gpu_link, e.painter.stroke_on_gpu())
                {
                    let l = e.painter.active_layer();
                    let src = frames::gpu::source_of(e.painter.layer_drawing(l), l);
                    let keys = e.painter.gpu_stroke_keys();
                    let mut c = link.comp.borrow_mut();
                    let back = c
                        .as_mut()
                        .unwrap()
                        .read_tiles(&link.gpu, src, &keys)
                        .unwrap();
                    live = Some(back.iter().filter(|(_, t)| t.is_some()).count());
                }
            }
            let on = e.painter.stroke_on_gpu();
            e.up();
            frame(&mut e, &s);
            let painted = canvas_only(tiles(&e));
            e.apply(&mut s, &crate::state::Action::Undo);
            frame(&mut e, &s);
            let undone = canvas_only(tiles(&e));
            if case == Case::Dual {
                br::mine::set_texture_of(id, None);
            }
            if case == Case::Glaze {
                br::set_glaze(&mut s, false);
            }
            (painted, undone, on, live)
        };
        let (c, cu, _, _) = run(None);
        let (gp, gu, on, live) = run(Some(&g));
        let what = format!("{case:?}");
        assert!(on, "{what}: the GPU paints the stroke");
        assert!(
            live.is_some_and(|n| n > 0),
            "{what}: it shows as it's drawn"
        );
        let (most, over, painted) = apart(&c, &gp);
        eprintln!("{what}: {over} of {painted} px off (at most {most})");
        assert!(painted > 3000, "{what}: it painted");
        assert!(
            over <= painted / 1000,
            "{what}: {over} of {painted} pixels differ by more than a level (at most {most})"
        );
        let (_, uover, upainted) = apart(&cu, &gu);
        assert!(uover <= upainted / 1000, "{what}: undo takes it");
    }
    crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
}

/// Smudging blend strokes painted on the GPU (#960): a smudging brush in a blend mode or a
/// glaze smudges the stroke's own buffer, as the painter's does, laid over the layer as it
/// was. Pixel for pixel; it shows as it's drawn; undo takes it.
#[test]
fn smudging_blend_strokes_paint_on_the_gpu() {
    use crate::shell::engine::brushes as br;
    let Some(g) = gpu() else { return };
    // (inside the canvas, the brush's reach too: smudging reads what's there, and paint off
    // the canvas is the painter's only)
    START.with(|c| c.set(250.0));
    LEN.with(|c| c.set(500.0));
    let home =
        crate::paths::test_root().join(format!("smudge-blend-{:?}", std::thread::current().id()));
    crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home));
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Case {
        Mode(brush::Blend),
        Glaze,
        Dual,
    }
    let cases = [
        Case::Mode(brush::Blend::Multiply),
        Case::Mode(brush::Blend::Screen),
        Case::Glaze,
    ];
    // (a dual brush is kept app-wide, in My brushes: on a smudging brush no other check
    // paints with, as they run side by side)
    for (case, id) in cases
        .into_iter()
        .flat_map(|c| ["classic-blend-paint", "classic-blending-knife"].map(|id| (c, id)))
        .chain([(Case::Dual, "classic-modelling2")])
    {
        let run = |gpu: Option<&Rc<Gpu>>| {
            let (mut e, mut s) = engine(gpu);
            hokusai::brushmodes::reset_get_color_rng();
            // (paint under it, in another colour, for it to smudge: with a brush that doesn't)
            br::pick(&mut s, "deevad-2b-pencil");
            s.colour = [0.2, 0.5, 0.9, 1.0];
            s.brush_scale *= 3.0;
            stroke(&mut e, &s, H as f32 * 0.5, gpu.is_some());
            s.colour = [0.9, 0.4, 0.1, 1.0];
            br::pick(&mut s, id);
            match case {
                Case::Mode(m) => s.panel.paint_blend = m,
                Case::Glaze => br::set_glaze(&mut s, true),
                Case::Dual => {
                    let mut t = br::texture(id);
                    t.dual_brush = Some(br::DualBrush {
                        id: "studio-stipple".into(),
                        ..br::DualBrush::default()
                    });
                    br::mine::set_texture_of(id, Some(t));
                }
            }
            let n = STEPS.with(|c| c.get());
            let at = |i: u32| {
                let u = i as f32 / (n - 1) as f32;
                (
                    START.with(|c| c.get()) + u * LEN.with(|c| c.get()),
                    H as f32 * 0.5 + (u * 9.0).sin() * 60.0,
                )
            };
            let (x, y) = at(0);
            e.down(&s, x, y, 0.8, (0.0, 0.3), 0);
            let mut live = None;
            for i in 1..n {
                let (x, y) = at(i);
                e.moved(x, y, 0.8, (0.0, 0.3), i * 4);
                if i % 4 == 0 {
                    frame(&mut e, &s);
                }
                if i == n / 2
                    && let (Some(link), true) = (&e.gpu_link, e.painter.stroke_on_gpu())
                {
                    let l = e.painter.active_layer();
                    let src = frames::gpu::source_of(e.painter.layer_drawing(l), l);
                    let keys = e.painter.gpu_stroke_keys();
                    let mut c = link.comp.borrow_mut();
                    let back = c
                        .as_mut()
                        .unwrap()
                        .read_tiles(&link.gpu, src, &keys)
                        .unwrap();
                    live = Some(back.iter().filter(|(_, t)| t.is_some()).count());
                }
            }
            let on = e.painter.stroke_on_gpu();
            e.up();
            frame(&mut e, &s);
            let painted = canvas_only(tiles(&e));
            e.apply(&mut s, &crate::state::Action::Undo);
            frame(&mut e, &s);
            let undone = canvas_only(tiles(&e));
            if case == Case::Dual {
                br::mine::set_texture_of(id, None);
            }
            if case == Case::Glaze {
                br::set_glaze(&mut s, false);
            }
            (painted, undone, on, live)
        };
        let (c, cu, _, _) = run(None);
        let (gp, gu, on, live) = run(Some(&g));
        let what = format!("{id} {case:?}");
        assert!(on, "{what}: the GPU paints the stroke");
        assert!(
            live.is_some_and(|n| n > 0),
            "{what}: it shows as it's drawn"
        );
        let (most, over, painted) = apart(&c, &gp);
        eprintln!("{what}: {over} of {painted} px off (at most {most})");
        assert!(painted > 3000, "{what}: it painted");
        assert!(
            over <= painted / 1000,
            "{what}: {over} of {painted} pixels differ by more than a level (at most {most})"
        );
        let (_, uover, upainted) = apart(&cu, &gu);
        assert!(uover <= upainted / 1000, "{what}: undo takes it");
    }
    crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
}

/// Groups with a blend mode of their own are put together on the GPU: nested, with their
/// opacities, a layer clipped inside one and an adjustment layer inside one, the GPU's
/// picture the painter's to within a level or two; and they're the GPU's to make (not the
/// painter's), as they change.
#[test]
fn groups_with_their_own_blend_composite_on_the_gpu() {
    let Some(g) = gpu() else { return };
    let (mut e, mut s) = engine(Some(&g));
    brushes::pick(&mut s, "deevad-2b-pencil");
    s.brush_scale *= 6.0;
    let base = e.painter.active_layer();
    let paint = |e: &mut Engine, s: &mut State, id: u32, colour: [f32; 3], y: f32| {
        assert!(e.painter.set_active_layer(id));
        s.colour = [colour[0], colour[1], colour[2], 1.0];
        stroke(e, s, y, true);
        frame(e, s);
    };
    paint(&mut e, &mut s, base, [0.2, 0.4, 0.9], H as f32 * 0.5);
    let a = e.painter.add_layer("A");
    paint(&mut e, &mut s, a, [0.9, 0.3, 0.2], H as f32 * 0.45);
    let b = e.painter.add_layer("B");
    paint(&mut e, &mut s, b, [0.2, 0.8, 0.3], H as f32 * 0.55);
    let c = e.painter.add_layer("C");
    paint(&mut e, &mut s, c, [0.95, 0.85, 0.1], H as f32 * 0.5);
    // B clipped to A
    let mut p = e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == b)
        .unwrap()
        .props
        .clone();
    p.clip = true;
    assert!(e.painter.set_layer_props(b, p, false));
    // an adjustment layer over them
    assert!(e.painter.set_active_layer(b));
    let adj = e.painter.add_adjustment_layer(
        "Hue",
        brush::adjust::ColourAdjust {
            hue: 60.0,
            ..Default::default()
        },
        "",
    );
    assert_ne!(adj, 0);
    e.painter.set_mask_editing(adj, false);
    // inner: A, B and the adjustment, Multiply at 80 %; outer: those and C, Screen
    let inner = e.painter.group_layers(&[a, b, adj]);
    assert_ne!(inner, 0);
    assert!(
        e.painter
            .set_group_blend(inner, Some(brush::Blend::Multiply))
    );
    assert!(e.painter.set_group(inner, "Inner", true, 0.8, false));
    let outer = e.painter.group_layers(&[c]);
    assert_ne!(outer, 0);
    assert!(e.painter.set_group_parent(inner, outer));
    assert!(e.painter.set_group_blend(outer, Some(brush::Blend::Screen)));
    assert!(e.painter.has_isolated_groups());
    let plan = e
        .painter
        .composite_plan(krayumi_gpu::MAX_GROUP_DEPTH)
        .expect("a plan");
    let starts = plan
        .iter()
        .filter(|c| matches!(c, brush::Composite::GroupStart(_)))
        .count();
    assert_eq!(starts, 2, "two groups put together on their own: {plan:?}");
    let check = |e: &mut Engine, s: &State, what: &str| {
        frame(e, s);
        let link = e.gpu_link.clone().unwrap();
        let gp = link
            .comp
            .borrow_mut()
            .as_mut()
            .unwrap()
            .read_back(&g)
            .unwrap();
        super::frames::catch_up(e, s);
        e.frames.full = true;
        frames::picture(e, s);
        let cp = e.painter.rgba().to_vec();
        let most = gp
            .iter()
            .zip(&cp)
            .enumerate()
            .filter(|(i, _)| i % 4 != 3)
            .map(|(_, (x, y))| x.abs_diff(*y))
            .max()
            .unwrap();
        assert!(most <= 2, "{what}: the GPU's picture differs by {most}");
    };
    check(&mut e, &s, "nested groups");
    // a stroke inside the inner group, then the outer group's mode changed
    paint(&mut e, &mut s, a, [0.6, 0.1, 0.8], H as f32 * 0.4);
    check(&mut e, &s, "after a stroke in a group");
    assert!(
        e.painter
            .set_group_blend(outer, Some(brush::Blend::Difference))
    );
    check(&mut e, &s, "the outer group's mode changed");
    assert!(e.painter.set_group(inner, "Inner", false, 0.8, false));
    check(&mut e, &s, "the inner group hidden");
}

/// How many of layer `layer`'s styled tiles have paint, as the picture shows them now: the
/// GPU's (it may style a stroke as it's drawn), or the painter's.
fn styled_now(e: &Engine, layer: u32) -> usize {
    if let Some(link) = &e.gpu_link
        && e.painter.stroke_on_gpu()
    {
        let d = e.painter.layer_drawing(layer);
        let src = frames::gpu::styled_of(d, layer);
        let keys: Vec<(i32, i32)> = (0..W.div_ceil(64) as i32)
            .flat_map(|x| (0..H.div_ceil(64) as i32).map(move |y| (x, y)))
            .collect();
        let mut c = link.comp.borrow_mut();
        if let Ok(back) = c.as_mut().unwrap().read_tiles(&link.gpu, src, &keys) {
            return back.iter().filter(|(_, t)| t.is_some()).count();
        }
    }
    e.painter
        .layer_styled_tiles(layer)
        .iter()
        .filter(|(_, t)| t.iter().flatten().any(|p| p[3] != 0))
        .count()
}

/// A styled layer's look made on the GPU as a stroke is drawn on it (stroke, drop shadow,
/// outer glow; a mask): the GPU styles it (nothing read back for the painter to restyle as
/// it's drawn), and its styled pixels, and its own, end as the painter makes them.
#[test]
fn styled_layers_are_styled_on_the_gpu() {
    let Some(g) = gpu() else { return };
    use brush::style::StrokePosition;
    for (pos, shadow, glow, masked) in [
        (StrokePosition::Outside, true, false, false),
        (StrokePosition::Inside, false, true, false),
        (StrokePosition::Centre, true, true, true),
    ] {
        let run = |gpu: Option<&Rc<Gpu>>| {
            let (mut e, mut s) = engine(gpu);
            brushes::pick(&mut s, "deevad-2b-pencil");
            s.brush_scale *= 3.0;
            let layer = e.painter.active_layer();
            stroke(&mut e, &s, H as f32 * 0.35, gpu.is_some());
            let mut props = e
                .painter
                .layers()
                .iter()
                .find(|l| l.id == layer)
                .unwrap()
                .props
                .clone();
            let st = &mut props.style;
            st.stroke.on = true;
            st.stroke.size = 8.0;
            st.stroke.position = pos;
            st.stroke.colour = [0.9, 0.2, 0.1];
            st.shadow.on = shadow;
            st.shadow.distance = 12.0;
            st.shadow.blur = 9.0;
            st.shadow.opacity = 0.7;
            st.glow.on = glow;
            st.glow.size = 14.0;
            st.glow.opacity = 0.8;
            assert!(e.painter.set_layer_props(layer, props, true));
            if masked {
                assert!(e.painter.add_mask(layer));
            }
            frame(&mut e, &s);
            let before = styled_now(&e, layer);
            let n = STEPS.with(|c| c.get());
            let at = |i: u32| {
                let u = i as f32 / (n - 1) as f32;
                (
                    START.with(|c| c.get()) + u * LEN.with(|c| c.get()),
                    H as f32 * 0.6 + (u * 9.0).sin() * 60.0,
                )
            };
            let (x, y) = at(0);
            e.down(&s, x, y, 0.8, (0.0, 0.3), 0);
            let (mut live, mut styled_by_gpu) = (false, false);
            for i in 1..n {
                let (x, y) = at(i);
                e.moved(x, y, 0.8, (0.0, 0.3), i * 4);
                if i % 4 == 0 {
                    frame(&mut e, &s);
                }
                if i == n / 2 {
                    live = styled_now(&e, layer) > before;
                    styled_by_gpu = e.painter.stroke_on_gpu() && !e.painter.gpu_stroke_live();
                }
            }
            e.up();
            frame(&mut e, &s);
            (
                canvas_only(as_tiles(e.painter.painted_tiles(layer))),
                canvas_only(as_tiles(e.painter.layer_styled_tiles(layer))),
                live,
                styled_by_gpu,
            )
        };
        let (c, cs, _, _) = run(None);
        let (gp, gs, live, by_gpu) = run(Some(&g));
        let what = format!("{pos:?} shadow {shadow} glow {glow} masked {masked}");
        assert!(by_gpu, "{what}: the GPU styles it as it's drawn");
        assert!(live, "{what}: its look follows the stroke");
        let (most, over, painted) = apart(&c, &gp);
        assert!(
            over <= painted / 1000,
            "{what}: its pixels, {over} of {painted} off (at most {most})"
        );
        let (most, over, painted) = apart(&cs, &gs);
        eprintln!("{what} (styled): {over} of {painted} px off (at most {most})");
        assert!(painted > 3000, "{what}: styled");
        assert!(
            over <= painted / 1000,
            "{what}: its look, {over} of {painted} pixels off (at most {most})"
        );
    }
}

/// A fast pen's samples between two frames go to the GPU together, once a frame (#958),
/// and the stroke ends as the painter's would.
#[test]
fn a_fast_pen_is_handed_to_the_gpu_once_a_frame() {
    let Some(g) = gpu() else { return };
    let run = |gpu: Option<&Rc<Gpu>>| {
        let (mut e, mut s) = engine(gpu);
        brushes::pick(&mut s, "deevad-2b-pencil");
        // (a 1000 Hz pen at 60 frames a second: about 16 samples a frame)
        let (n, per_frame) = (320u32, 16u32);
        let at = |i: u32| {
            let u = i as f32 / (n - 1) as f32;
            (
                20.0 + u * (W as f32 - 40.0),
                H as f32 * 0.5 + (u * 9.0).sin() * 80.0,
            )
        };
        let (x, y) = at(0);
        e.down(&s, x, y, 0.8, (0.0, 0.3), 0);
        frame(&mut e, &s);
        let before = e.gpu_handoffs;
        let mut frames = 0;
        for i in 1..n {
            let (x, y) = at(i);
            e.moved(x, y, 0.8, (0.0, 0.3), i);
            if i % per_frame == 0 {
                frame(&mut e, &s);
                frames += 1;
            }
        }
        let handoffs = e.gpu_handoffs - before;
        let on = e.painter.stroke_on_gpu();
        e.up();
        frame(&mut e, &s);
        (tiles(&e), on, handoffs, frames)
    };
    let (c, _, _, _) = run(None);
    let (gp, on, handoffs, frames) = run(Some(&g));
    assert!(on, "the GPU paints the stroke");
    assert!(
        handoffs <= frames,
        "{handoffs} hand-offs to the GPU in {frames} frames"
    );
    let (most, over, painted) = apart(&c, &gp);
    assert!(painted > 3000, "it painted");
    assert!(
        over <= painted / 1000,
        "{over} of {painted} pixels differ by more than a level (at most {most})"
    );
}

/// While the pen is down nothing waits for the GPU to read tiles back (#967): the tiles the
/// brush has left come back with the frames as they're made, and the stroke ends as the
/// painter's would.
#[test]
fn nothing_waits_for_a_read_while_the_pen_is_down() {
    let Some(g) = gpu() else { return };
    let run = |gpu: Option<&Rc<Gpu>>| {
        let (mut e, mut s) = engine(gpu);
        brushes::pick(&mut s, "deevad-2b-pencil");
        s.brush_scale *= 3.0;
        let n = 200u32;
        let at = |i: u32| {
            let u = i as f32 / (n - 1) as f32;
            (
                20.0 + u * (W as f32 - 40.0),
                H as f32 * 0.5 + (u * 9.0).sin() * 80.0,
            )
        };
        let waited = |e: &Engine| {
            e.gpu_link
                .as_ref()
                .and_then(|l| l.comp.borrow().as_ref().map(|c| c.reads_waited))
                .unwrap_or(0)
        };
        let (x, y) = at(0);
        e.down(&s, x, y, 0.8, (0.0, 0.3), 0);
        let before = waited(&e);
        for i in 1..n {
            let (x, y) = at(i);
            e.moved(x, y, 0.8, (0.0, 0.3), i * 4);
            if i % 4 == 0 {
                frame(&mut e, &s);
            }
        }
        let during = waited(&e) - before;
        let on = e.painter.stroke_on_gpu();
        let landed = tiles(&e).len();
        e.up();
        frame(&mut e, &s);
        (tiles(&e), on, during, landed)
    };
    let (c, _, _, _) = run(None);
    let (gp, on, during, landed) = run(Some(&g));
    assert!(on, "the GPU paints the stroke");
    assert_eq!(during, 0, "reads waited for while the pen was down");
    assert!(
        landed > 0,
        "the tiles the brush left come back as it's drawn"
    );
    let (most, over, painted) = apart(&c, &gp);
    assert!(painted > 3000, "it painted");
    assert!(
        over <= painted / 1000,
        "{over} of {painted} pixels differ by more than a level (at most {most})"
    );
}

/// Wrap-around (#960): a stroke over the canvas's edges is the GPU's, its copies land on the
/// far side, nothing is kept off the canvas, and it comes out as the painter paints it.
#[test]
fn a_wrapping_stroke_is_painted_on_the_gpu() {
    let Some(g) = gpu() else { return };
    let run = |gpu: Option<&Rc<Gpu>>| {
        hokusai::brushmodes::reset_get_color_rng();
        let (mut e, mut s) = engine(gpu);
        brushes::pick(&mut s, "deevad-2b-pencil");
        s.brush_scale *= 2.0;
        e.painter.set_wrap(true);
        // (across the right edge and back over the bottom one)
        let n = 160u32;
        let at = |i: u32| {
            let u = i as f32 / (n - 1) as f32;
            (
                W as f32 - 150.0 + u * 300.0,
                H as f32 - 120.0 + (u * 7.0).sin() * 60.0 + u * 160.0,
            )
        };
        let (x, y) = at(0);
        e.down(&s, x, y, 0.8, (0.0, 0.3), 0);
        for i in 1..n {
            let (x, y) = at(i);
            e.moved(x, y, 0.8, (0.0, 0.3), i * 4);
            if i % 4 == 0 {
                frame(&mut e, &s);
            }
        }
        let on = e.painter.stroke_on_gpu();
        e.up();
        frame(&mut e, &s);
        (tiles(&e), on)
    };
    let (c, _) = run(None);
    let (gp, on) = run(Some(&g));
    assert!(on, "the GPU paints a wrapping stroke");
    let (tw, th) = (W.div_ceil(64) as i32, H.div_ceil(64) as i32);
    let off = |t: &Tiles| {
        t.iter()
            .filter(|((x, y), _)| *x < 0 || *y < 0 || *x >= tw || *y >= th)
            .count()
    };
    assert_eq!(off(&gp), 0, "nothing kept off the canvas");
    assert_eq!(off(&c), 0, "(the painter's own) nothing off the canvas");
    // (its copies: paint near the left edge and the top, where the pen never went)
    let near = |t: &Tiles, f: &dyn Fn(i32, i32) -> bool| {
        t.iter()
            .filter(|(k, _)| f(k.0, k.1))
            .map(|(_, px)| px.iter().filter(|p| p[3] > 0).count())
            .sum::<usize>()
    };
    assert!(
        near(&gp, &|x, _| x == 0) > 50,
        "the copy over the left edge"
    );
    assert!(near(&gp, &|_, y| y == 0) > 50, "the copy over the top edge");
    let (most, over, painted) = apart(&c, &gp);
    eprintln!("wrapping: {over} of {painted} px off (at most {most})");
    assert!(painted > 3000, "it painted");
    assert!(
        over <= painted / 1000,
        "{over} of {painted} pixels differ by more than a level (at most {most})"
    );
}

/// Which library brushes the painter paints instead of the GPU, and why (#960, step 1):
/// every brush at its size and at 3× on a plain layer, then at its size in Multiply and in
/// a sketchbook, a stroke each. The tally goes to the test's output; a brush on the painter
/// on a plain layer at its own size fails it.
#[test]
#[ignore = "every brush in the library, four ways: a few minutes"]
fn which_brushes_the_painter_paints_and_why() {
    let Some(g) = gpu() else { return };
    let mut why: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    let mut n = 0;
    let mut plain = Vec::new();
    for (place, size) in [
        ("plain", 1.0f32),
        ("plain", 3.0),
        ("Multiply", 1.0),
        ("sketchbook", 1.0),
    ] {
        for b in brushes::brushes() {
            let (mut e, mut s) = engine(Some(&g));
            if place == "sketchbook" {
                sketch::start_new(&mut e, &mut s);
            }
            brushes::pick(&mut s, b.id);
            s.brush_scale *= size;
            if place == "Multiply" {
                s.panel.paint_blend = brush::Blend::Multiply;
            }
            stroke(&mut e, &s, H as f32 * 0.5, place != "sketchbook");
            n += 1;
            let by = e.painted_by();
            if by != "the GPU" {
                let what = format!("{} ×{size} {place}", b.id);
                if place == "plain" && size == 1.0 {
                    plain.push(what.clone());
                }
                why.entry(by).or_default().push(what);
            }
        }
    }
    for (by, ids) in &why {
        eprintln!("{by}: {} of {n}: {}", ids.len(), ids.join(", "));
    }
    eprintln!(
        "on the GPU: {} of {n}",
        n - why.values().map(Vec::len).sum::<usize>()
    );
    assert!(
        plain.is_empty(),
        "painted by the painter on a plain layer: {plain:?}"
    );
}

/// The pen's lift doesn't wait for the GPU (#959): the stroke's last tiles are read with
/// the next frame, not as the pen lifts; it's recorded for undo at once; and once they're in
/// it's the painter's, pixel for pixel, and undoes and redoes as before.
#[test]
fn the_pen_lift_doesnt_wait_for_the_gpu() {
    let Some(g) = gpu() else { return };
    let run = |gpu: Option<&Rc<Gpu>>| {
        let (mut e, mut s) = engine(gpu);
        brushes::pick(&mut s, "deevad-2b-pencil");
        s.brush_scale *= 3.0;
        let waited = |e: &Engine| {
            e.gpu_link
                .as_ref()
                .and_then(|l| l.comp.borrow().as_ref().map(|c| c.reads_waited))
                .unwrap_or(0)
        };
        e.down(&s, 30.0, 200.0, 0.8, (0.0, 0.3), 0);
        for i in 1..120 {
            e.moved(
                30.0 + i as f32 * 7.0,
                200.0 + (i as f32 * 0.2).sin() * 60.0,
                0.8,
                (0.0, 0.3),
                i * 4,
            );
            if i % 4 == 0 {
                frame(&mut e, &s);
            }
        }
        let before = waited(&e);
        let steps = e.painter.history_steps().0.len();
        e.up();
        let lift = waited(&e) - before;
        assert_eq!(
            e.painter.history_steps().0.len(),
            steps + 1,
            "recorded at once"
        );
        frame(&mut e, &s);
        let done = tiles(&e);
        e.apply(&mut s, &crate::state::Action::Undo);
        frame(&mut e, &s);
        let undone = tiles(&e);
        e.apply(&mut s, &crate::state::Action::Redo);
        frame(&mut e, &s);
        (done, undone, tiles(&e), lift)
    };
    let (c, cu, cr, _) = run(None);
    let (gp, gu, gr, lift) = run(Some(&g));
    assert_eq!(lift, 0, "the pen's lift waited for a read");
    for (what, a, b) in [
        ("painted", &c, &gp),
        ("undone", &cu, &gu),
        ("redone", &cr, &gr),
    ] {
        let (most, over, painted) = apart(a, b);
        assert!(
            over <= painted.max(1) / 1000,
            "{what}: {over} of {painted} pixels differ by more than a level (at most {most})"
        );
    }
    assert!(
        gu.iter().all(|(_, px)| px.iter().all(|p| p[3] == 0)),
        "undone: nothing left"
    );
}

/// A stroke drawn again (#960): Snap to ink ends it on the line close by, Shift draws it
/// straight; the one it replaces is put back on the GPU at once, so the new one is the GPU's
/// too, and comes out as the painter's.
#[test]
fn strokes_drawn_again_paint_on_the_gpu() {
    let Some(g) = gpu() else { return };
    let smp = |x: f32, y: f32, ms: u32| Sample {
        x,
        y,
        pressure: 0.7,
        tilt: (0.0, 0.0),
        ms,
    };
    for shift in [false, true] {
        let run = |gpu: Option<&Rc<Gpu>>| {
            hokusai::brushmodes::reset_get_color_rng();
            let (mut e, mut s) = engine(gpu);
            brushes::pick(&mut s, "deevad-2b-pencil");
            s.brush_scale *= 2.0;
            // (a line down at x = 600)
            let draw = |e: &mut Engine, s: &mut State, a: (f32, f32), b: (f32, f32)| {
                e.pointer(s, Phase::Down, smp(a.0, a.1, 0));
                for i in 1..=60u32 {
                    let t = i as f32 / 60.0;
                    let (x, y) = (
                        a.0 + (b.0 - a.0) * t,
                        a.1 + (b.1 - a.1) * t + (t * 9.0).sin() * 6.0,
                    );
                    if shift && i == 40 {
                        s.tooling.shift = true;
                    }
                    e.pointer(s, Phase::Move, smp(x, y, i * 8));
                    if i % 4 == 0 {
                        frame(e, s);
                    }
                }
                e.pointer(s, Phase::Up, smp(b.0, b.1, 500));
                s.tooling.shift = false;
                frame(e, s);
            };
            draw(&mut e, &mut s, (600.0, 60.0), (600.0, 540.0));
            // (one stopping 10 px short, with Snap to ink; or one drawn straight with Shift)
            s.settings.ink_snap = !shift;
            draw(&mut e, &mut s, (200.0, 300.0), (590.0, 320.0));
            let by = e.painted_by();
            frame(&mut e, &s);
            (canvas_only(tiles(&e)), by)
        };
        let (c, _) = run(None);
        let (gp, by) = run(Some(&g));
        let what = if shift { "Shift" } else { "Snap to ink" };
        assert_eq!(by, "the GPU", "{what}: the stroke drawn again is the GPU's");
        let (most, over, painted) = apart(&c, &gp);
        eprintln!("{what}: {over} of {painted} px off (at most {most})");
        assert!(painted > 3000, "{what}: it painted");
        assert!(
            over <= painted / 1000,
            "{what}: {over} of {painted} pixels differ by more than a level (at most {most})"
        );
    }
}

/// The user's report (12-19): a wavy stroke held still snapped to a curve, and the hand-drawn
/// stroke stayed beside it ("why did this happen when the image snapped?"; undo kept it).
/// Their settings: curves snap, editable strokes on, hold to move on. Nothing of the hand-drawn
/// wobble may stay: every painted pixel is near the curve it snapped to.
fn a_curve_snapped_leaves_no_copy(gpu: Option<&Rc<Gpu>>, way: u8) {
    // (the reporter's was the drills' pen, 4 px)
    for brush in ["deevad-2b-pencil", "ramon-thin-pen"] {
        a_curve_snapped_with(gpu, way, brush);
    }
}

fn a_curve_snapped_with(gpu: Option<&Rc<Gpu>>, way: u8, brush: &str) {
    use crate::shell::engine::tools::lines_tool;
    let (mut e, mut s) = engine(gpu);
    brushes::pick(&mut s, brush);
    s.set_brush_px(4.0);
    s.settings.quick_shape = true;
    s.settings.shape_curve = true;
    s.settings.hold_to_move = true;
    s.settings.editable_strokes = 200;
    s.view.zoom = 1.0;
    let layer = e.painter.active_layer();
    let at = |i: u32| {
        let t = i as f32 / 100.0;
        let x = 300.0 + t * 400.0;
        let y = 300.0 + (t * std::f32::consts::TAU).sin() * 90.0 + (t * 70.0).sin() * 5.0;
        Sample {
            x,
            y,
            pressure: 0.8,
            tilt: (0.0, 0.0),
            ms: i * 6,
        }
    };
    e.pointer(&mut s, Phase::Down, at(0));
    for i in 1..=100u32 {
        e.pointer(&mut s, Phase::Move, at(i));
        if i % 4 == 0 {
            frame(&mut e, &s);
        }
    }
    let t0 = Instant::now();
    e.tick(&mut s, t0 + std::time::Duration::from_millis(900));
    frame(&mut e, &s);
    let end = at(100);
    let mv = |x: f32, y: f32, ms: u32| Sample {
        x,
        y,
        pressure: 0.8,
        tilt: (0.0, 0.0),
        ms,
    };
    match way {
        // the pen trembles a little after it snapped
        1 => {
            for k in 1..=12u32 {
                let j = if k % 2 == 0 { 1.0 } else { -1.0 };
                e.pointer(&mut s, Phase::Move, mv(end.x + j, end.y - j, 600 + k * 8));
                if k % 3 == 0 {
                    frame(&mut e, &s);
                }
            }
        }
        // the pen stays down long after it snapped (hold to move picks the shape up),
        // then moves it a little
        2 => {
            e.tick(&mut s, t0 + std::time::Duration::from_millis(2600));
            frame(&mut e, &s);
            for k in 1..=10u32 {
                e.pointer(
                    &mut s,
                    Phase::Move,
                    mv(end.x, end.y + k as f32 * 4.0, 2600 + k * 10),
                );
                frame(&mut e, &s);
            }
        }
        _ => {}
    }
    let lift = if way == 2 {
        mv(end.x, end.y + 40.0, 2800)
    } else {
        end
    };
    e.pointer(&mut s, Phase::Up, lift);
    for _ in 0..3 {
        e.tick(&mut s, Instant::now());
        frame(&mut e, &s);
    }
    let list = lines_tool::strokes_of(&mut e, layer);
    let what = format!(
        "{} way {way} {brush}",
        if gpu.is_some() { "GPU" } else { "CPU" }
    );
    eprintln!(
        "{what}: {} strokes, shapes {:?}",
        list.len(),
        list.iter().map(|l| l.shape.is_some()).collect::<Vec<_>>()
    );
    let shape = list
        .iter()
        .find_map(|l| l.shape.clone())
        .expect("it snapped");
    let path = crate::shell::engine::quickshape::shape_path(&shape);
    let near = |x: f32, y: f32| {
        path.windows(2).any(|w| {
            let (a, b) = (w[0], w[1]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let l2 = (dx * dx + dy * dy).max(1e-6);
            let t = (((x - a.0) * dx + (y - a.1) * dy) / l2).clamp(0.0, 1.0);
            (a.0 + t * dx - x).hypot(a.1 + t * dy - y) < 8.0
        })
    };
    let rgba = e.painter.layer_rgba(layer);
    let mut off = 0;
    let mut on = 0;
    for y in 150..450u32 {
        for x in 250..750u32 {
            if rgba[((y * W + x) * 4 + 3) as usize] > 60 {
                if near(x as f32, y as f32) {
                    on += 1;
                } else {
                    off += 1;
                }
            }
        }
    }
    eprintln!("{what}: on the curve {on}, off it {off}");
    assert_eq!(list.len(), 1, "{what}: one stroke");
    assert!(on > 500, "{what}: the curve is painted: {on}");
    assert_eq!(off, 0, "{what}: nothing of the hand-drawn stroke");
    // one undo: the hand-drawn stroke back, alone
    e.apply(&mut s, &crate::state::Action::Undo);
    e.tick(&mut s, Instant::now());
    frame(&mut e, &s);
    let after = lines_tool::strokes_of(&mut e, layer);
    eprintln!("{what}: after undo {} strokes", after.len());
    assert!(
        after.len() <= 1,
        "{what}: undo leaves at most the drawn stroke"
    );
}

#[test]
fn a_curve_snapped_leaves_no_copy_on_the_cpu() {
    for way in 0..3 {
        a_curve_snapped_leaves_no_copy(None, way);
    }
}

#[test]
fn a_curve_snapped_leaves_no_copy_on_the_gpu() {
    let Some(g) = gpu() else { return };
    for way in 0..3 {
        a_curve_snapped_leaves_no_copy(Some(&g), way);
    }
}

/// The reporter again (beta.4), with a thick brush: after a wavy stroke snapped to a curve,
/// a block of the hand-drawn stroke stayed beside the curve, cut square along the tiles,
/// and undo kept it. A long, thick stroke drawn with a frame at every move (so the tiles the
/// brush has left are read back while it's drawn), held still to snap: nothing of the
/// hand-drawn stroke may stay, now or after undo and redo.
#[test]
fn a_thick_curve_snapped_after_its_tiles_came_back_leaves_no_copy() {
    use crate::shell::engine::tools::lines_tool;
    let Some(g) = gpu() else { return };
    for size in [24.0f32, 48.0] {
        let (mut e, mut s) = engine(Some(&g));
        brushes::pick(&mut s, "deevad-liner");
        s.set_brush_px(size);
        s.settings.quick_shape = true;
        s.settings.shape_curve = true;
        s.settings.hold_to_move = true;
        s.settings.editable_strokes = 200;
        s.view.zoom = 1.0;
        let layer = e.painter.active_layer();
        let at = |i: u32| {
            let t = i as f32 / 240.0;
            Sample {
                x: 220.0 + t * 520.0 + (t * 90.0).sin() * 4.0,
                y: 120.0 + (t * std::f32::consts::PI).sin() * 300.0 + (t * 60.0).cos() * 6.0,
                pressure: 0.9,
                tilt: (0.0, 0.0),
                ms: i * 8,
            }
        };
        e.pointer(&mut s, Phase::Down, at(0));
        for i in 1..=240u32 {
            e.pointer(&mut s, Phase::Move, at(i));
            frame(&mut e, &s);
        }
        e.tick(
            &mut s,
            Instant::now() + std::time::Duration::from_millis(900),
        );
        frame(&mut e, &s);
        frame(&mut e, &s);
        e.pointer(&mut s, Phase::Up, at(240));
        for _ in 0..4 {
            e.tick(&mut s, Instant::now());
            frame(&mut e, &s);
        }
        let what = format!("{size} px");
        let list = lines_tool::strokes_of(&mut e, layer);
        let Some(shape) = list.iter().find_map(|l| l.shape.clone()) else {
            eprintln!("{what}: didn't snap");
            continue;
        };
        let path = crate::shell::engine::quickshape::shape_path(&shape);
        let reach = size / 2.0 + 4.0;
        let near = |x: f32, y: f32| {
            path.windows(2).any(|w| {
                let (a, b) = (w[0], w[1]);
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let l2 = (dx * dx + dy * dy).max(1e-6);
                let t = (((x - a.0) * dx + (y - a.1) * dy) / l2).clamp(0.0, 1.0);
                (a.0 + t * dx - x).hypot(a.1 + t * dy - y) < reach
            })
        };
        let off = |e: &Engine| {
            let rgba = e.painter.layer_rgba(layer);
            let mut n = 0;
            for y in 40..520u32 {
                for x in 160..820u32 {
                    if rgba[((y * W + x) * 4 + 3) as usize] > 60 && !near(x as f32, y as f32) {
                        n += 1;
                    }
                }
            }
            n
        };
        let gpu_off = |e: &Engine| {
            let gp = e
                .gpu_link
                .clone()
                .unwrap()
                .comp
                .borrow_mut()
                .as_mut()
                .unwrap()
                .read_back(&g)
                .unwrap();
            let mut n = 0;
            for y in 40..520u32 {
                for x in 160..820u32 {
                    if gp[((y * W + x) * 4) as usize] < 180 && !near(x as f32, y as f32) {
                        n += 1;
                    }
                }
            }
            n
        };
        assert_eq!(list.len(), 1, "{what}: one stroke");
        assert_eq!(
            off(&e),
            0,
            "{what}: nothing of the hand-drawn stroke in the layer"
        );
        assert_eq!(gpu_off(&e), 0, "{what}: nor on screen");
        // undo, redo: the shape again, alone
        e.apply(&mut s, &crate::state::Action::Undo);
        e.tick(&mut s, Instant::now());
        frame(&mut e, &s);
        e.apply(&mut s, &crate::state::Action::Redo);
        e.tick(&mut s, Instant::now());
        frame(&mut e, &s);
        assert_eq!(off(&e), 0, "{what}: undo and redo bring no copy back");
        assert_eq!(gpu_off(&e), 0, "{what}: nor on screen after undo and redo");
    }
}

/// #1145: strokes drawn one right after another, the pen down again while the frame that
/// reads the last stroke's tiles may still be on the GPU: every stroke ends up in its layer
/// (none given up as lost while the frame finished, none dropped with the next stroke's
/// reads), and the screen and the layer agree.
#[test]
fn quick_strokes_all_land_in_their_layer() {
    let Some(g) = gpu() else { return };
    let (mut e, s) = engine(Some(&g));
    let link = e.gpu_link.clone().unwrap();
    let rows: Vec<f32> = (0..14).map(|i| 30.0 + i as f32 * 40.0).collect();
    let mut late = 0;
    for &y in &rows {
        e.down(&s, 40.0, y, 0.8, (0.0, 0.0), 0);
        for i in 1..40u32 {
            e.moved(40.0 + i as f32 * 22.0, y, 0.8, (0.0, 0.0), i * 5);
            if i % 4 == 0 {
                frame(&mut e, &s);
            }
        }
        e.up();
        late += usize::from(e.gpu_late.is_some());
        // a frame sent off as the window sends one (not waited for, nothing landed after
        // it): the read of the last tiles goes with it
        {
            let mut c = link.comp.borrow_mut();
            let comp = c.as_mut().unwrap();
            let _ = frames::gpu::picture(&mut e, &s, &g, comp);
            comp.composite_pending(&g).unwrap();
        }
        // (the next stroke's pen comes down at once)
    }
    frame(&mut e, &s);
    e.gpu_late_now();
    eprintln!(
        "{late} of {} strokes ended with their tiles to come",
        rows.len()
    );
    for &y in &rows {
        let y = y as i32;
        let ink = ink_rows(&e, y - 6, y + 6);
        assert!(ink > 300, "the stroke at y {y} is in its layer ({ink} px)");
    }
}

/// #1105: pen pressure shapes the stroke, on the CPU and on the GPU: with a brush whose
/// size follows the pressure, a hard line puts down clearly more ink than a light one.
fn pressure_shapes_the_stroke(gpu: Option<&Rc<Gpu>>) {
    let (mut e, mut s) = engine(gpu);
    let id = ["deevad-liner", brushes::DEFAULT_BRUSH]
        .into_iter()
        .find(|id| {
            brushes::exists(id)
                && brushes::pressure_size(id, 1.0) > brushes::pressure_size(id, 0.15) * 1.3
        });
    let Some(id) = id else {
        panic!("a bundled brush whose size follows the pressure");
    };
    brushes::pick(&mut s, id);
    s.colour = [0.0, 0.0, 0.0, 1.0];
    s.brush_scale = 8.0;
    let line = |e: &mut Engine, s: &State, y: f32, p: f32| {
        e.down(s, 100.0, y, p, (0.0, 0.0), 0);
        for i in 1..80u32 {
            e.moved(100.0 + i as f32 * 8.0, y, p, (0.0, 0.0), i * 8);
            if i % 8 == 0 {
                frame(e, s);
            }
        }
        e.up();
        frame(e, s);
    };
    line(&mut e, &s, 150.0, 0.15);
    line(&mut e, &s, 420.0, 1.0);
    e.tick(&mut s, Instant::now());
    frame(&mut e, &s);
    let light = ink_rows(&e, 100, 200);
    let hard = ink_rows(&e, 370, 470);
    assert!(light > 0, "the light line painted");
    assert!(
        hard as f32 > light as f32 * 1.3,
        "pressure makes it bigger: light {light}, hard {hard}"
    );
}

#[test]
fn pressure_shapes_the_stroke_on_the_cpu() {
    pressure_shapes_the_stroke(None);
}

#[test]
fn pressure_shapes_the_stroke_on_the_gpu() {
    let Some(g) = gpu() else { return };
    pressure_shapes_the_stroke(Some(&g));
}

/// The user's report: a curve drawn next to a square and held till it snapped wiped the
/// square's lines out in the tiles the curve crossed, as soon as the shape's bar showed,
/// and the curve broke at those tiles' edges too; only on the square's own layer. A line,
/// then an arc beside it on the same layer, snapped: the line is all there after, in the
/// painter and on the GPU's picture, and the arc is whole.
fn snapped_beside(gpu: Option<&Rc<Gpu>>) -> (usize, usize, usize) {
    let (mut e, mut s) = engine(gpu);
    // (as the app starts: the newest strokes on any layer kept editable)
    s.settings.editable_strokes = 200;
    brushes::pick(&mut s, "deevad-2b-pencil");
    s.set_brush_px(3.0);
    s.settings.quick_shape = true;
    s.settings.hold_to_move = false;
    s.settings.hold_to_pick = false;
    s.view.zoom = 1.0;
    // the square's sides, each drawn a little wobbly and held till it snapped to a line,
    // as the user drew them: x 600, y 100–500 the one beside the arc
    for (a, b) in [
        ((600.0f32, 100.0f32), (600.0f32, 500.0f32)),
        ((300.0, 100.0), (600.0, 100.0)),
        ((300.0, 500.0), (600.0, 500.0)),
    ] {
        let p = |i: u32| {
            let u = i as f32 / 59.0;
            let w = (u * 11.0).sin() * 1.5;
            Sample {
                x: a.0 + (b.0 - a.0) * u + if a.0 == b.0 { w } else { 0.0 },
                y: a.1 + (b.1 - a.1) * u + if a.1 == b.1 { w } else { 0.0 },
                pressure: 0.8,
                tilt: (0.0, 0.0),
                ms: i * 5,
            }
        };
        e.pointer(&mut s, Phase::Down, p(0));
        for i in 1..60u32 {
            e.pointer(&mut s, Phase::Move, p(i));
            if i % 4 == 0 {
                frame(&mut e, &s);
            }
        }
        e.tick(
            &mut s,
            Instant::now() + std::time::Duration::from_millis(700),
        );
        frame(&mut e, &s);
        e.pointer(&mut s, Phase::Up, p(59));
        e.tick(&mut s, Instant::now());
        frame(&mut e, &s);
    }
    brushes::pick(&mut s, "studio-pointed-nib");
    s.set_brush_px(8.0);
    // an arc beside it, bulging right, from (630, 110) to (630, 490), held at its end
    let at = |i: u32| {
        let t = i as f32 / 120.0 * std::f32::consts::PI;
        Sample {
            x: 630.0 + 110.0 * t.sin() + (t * 7.0).sin() * 3.0,
            y: 300.0 - 190.0 * t.cos(),
            pressure: 0.8,
            tilt: (0.0, 0.0),
            ms: i * 5,
        }
    };
    e.pointer(&mut s, Phase::Down, at(0));
    for i in 1..=120u32 {
        e.pointer(&mut s, Phase::Move, at(i));
        if i % 4 == 0 {
            frame(&mut e, &s);
        }
    }
    // the pen resting: frames go on, as the window makes them, before and after it snaps
    for k in 0..50u64 {
        e.tick(
            &mut s,
            Instant::now() + std::time::Duration::from_millis(16 * k),
        );
        frame(&mut e, &s);
    }
    assert!(e.shape.snapped, "it snapped");
    frame(&mut e, &s);
    e.pointer(&mut s, Phase::Up, at(120));
    e.tick(&mut s, Instant::now());
    for _ in 0..4 {
        frame(&mut e, &s);
    }
    // the shape's bar put away: a stroke somewhere else
    let far = |i: u32| Sample {
        x: 100.0 + i as f32,
        y: 560.0,
        pressure: 0.8,
        tilt: (0.0, 0.0),
        ms: 2000 + i * 5,
    };
    e.pointer(&mut s, Phase::Down, far(0));
    for i in 1..30u32 {
        e.pointer(&mut s, Phase::Move, far(i));
    }
    e.pointer(&mut s, Phase::Up, far(29));
    e.tick(&mut s, Instant::now());
    for _ in 0..4 {
        frame(&mut e, &s);
    }
    e.painter.flush();
    let l = e.painter.active_layer();
    let inked = |x: i32, y: i32, r: i32| {
        e.painter
            .alpha_before_stroke(l, x - r, y - r, x + r + 1, y + r + 1)
            .iter()
            .any(|&a| a > 40)
    };
    // the line, every 4 px down; the arc, every few degrees
    let line = (100..500).step_by(4).filter(|&y| inked(600, y, 1)).count();
    let arc = (0..=60)
        .filter(|k| {
            let t = *k as f32 / 60.0 * std::f32::consts::PI;
            inked(
                (630.0 + 110.0 * t.sin()) as i32,
                (300.0 - 190.0 * t.cos()) as i32,
                6,
            )
        })
        .count();
    let screen = match e.gpu_link.clone() {
        Some(link) => {
            let gp = link
                .comp
                .borrow_mut()
                .as_mut()
                .unwrap()
                .read_back(&link.gpu)
                .unwrap();
            (100..500u32)
                .step_by(4)
                .filter(|&y| (598..=602u32).any(|x| gp[(y * W + x) as usize * 4] < 200))
                .count()
        }
        None => 100,
    };
    (line, arc, screen)
}

#[test]
fn a_shape_snapped_beside_a_drawing_on_its_layer_leaves_it_whole() {
    let (line, arc, _) = snapped_beside(None);
    assert_eq!((line, arc), (100, 61), "on the CPU");
    let Some(g) = gpu() else { return };
    let (line, arc, screen) = snapped_beside(Some(&g));
    assert_eq!(line, 100, "the line in the painter");
    assert_eq!(arc, 61, "the arc in the painter");
    assert_eq!(screen, 100, "the line on the GPU's picture");
}

/// #1145, as the user met it: a stroke's last tiles, asked for with the next frame after
/// the pen lifted, were lost; the layer kept its pixels from before the stroke while the
/// screen still showed it, and a shape snapped beside it later put the layer's tiles back
/// on the GPU, wiping that part of the drawing. Lost now, they're read from the GPU there
/// and then: the layer has the stroke.
#[test]
fn a_strokes_last_tiles_lost_with_the_frame_are_read_again() {
    let Some(g) = gpu() else { return };
    let (mut e, mut s) = engine(Some(&g));
    brushes::pick(&mut s, "deevad-2b-pencil");
    s.set_brush_px(4.0);
    s.settings.quick_shape = false;
    s.settings.hold_to_move = false;
    s.settings.hold_to_pick = false;
    s.view.zoom = 1.0;
    e.down(&s, 200.0, 300.0, 0.8, (0.0, 0.0), 0);
    for i in 1..60u32 {
        e.moved(200.0 + i as f32 * 8.0, 300.0, 0.8, (0.0, 0.0), i * 5);
        if i % 4 == 0 {
            frame(&mut e, &s);
        }
    }
    e.up();
    assert!(
        e.gpu_late.is_some(),
        "the lift didn't wait: its last tiles come later"
    );
    // the read lost, as the user's log has it ("flush false, reads waiting false")
    e.gpu_link
        .clone()
        .unwrap()
        .comp
        .borrow_mut()
        .as_mut()
        .unwrap()
        .drop_reads();
    e.gpu_late_now();
    assert!(e.gpu_late.is_none());
    let l = e.painter.active_layer();
    let inked = (200..660)
        .step_by(10)
        .filter(|&x| {
            e.painter
                .alpha_before_stroke(l, x, 297, x + 1, 304)
                .iter()
                .any(|&a| a > 40)
        })
        .count();
    assert_eq!(inked, 46, "the whole stroke in the layer");
}

/// #1145 in Draw together (the owner's log, 12-21: "lost (flush true, reads waiting
/// false)" eight times in one session): a stroke's last tiles were read by the GPU, but
/// its layer's copy there was let go before they were taken (a frame showing another
/// drawing, the layer moved off the GPU and back), and the finished read went with it.
/// The drawer's lines vanished from their own screen, and the others got them with
/// holes. A finished read stays now: the whole stroke lands.
#[test]
fn a_strokes_last_tiles_survive_its_layer_let_go_on_the_gpu() {
    let Some(g) = gpu() else { return };
    let (mut e, mut s) = engine(Some(&g));
    brushes::pick(&mut s, "deevad-2b-pencil");
    s.set_brush_px(4.0);
    s.settings.quick_shape = false;
    s.settings.hold_to_move = false;
    s.settings.hold_to_pick = false;
    s.view.zoom = 1.0;
    e.down(&s, 200.0, 300.0, 0.8, (0.0, 0.0), 0);
    for i in 1..60u32 {
        e.moved(200.0 + i as f32 * 8.0, 300.0, 0.8, (0.0, 0.0), i * 5);
        if i % 4 == 0 {
            frame(&mut e, &s);
        }
    }
    e.up();
    let (src, _, _) = e.gpu_late.clone().expect("its last tiles come later");
    {
        let link = e.gpu_link.clone().unwrap();
        let mut c = link.comp.borrow_mut();
        let c = c.as_mut().unwrap();
        // the GPU reads them (done, not taken yet), then the layer's copy is let go
        c.flush_reads(&link.gpu).unwrap();
        c.forget(src);
    }
    e.gpu_late_now();
    assert!(e.gpu_late.is_none());
    let l = e.painter.active_layer();
    let inked = (200..660)
        .step_by(10)
        .filter(|&x| {
            e.painter
                .alpha_before_stroke(l, x, 297, x + 1, 304)
                .iter()
                .any(|&a| a > 40)
        })
        .count();
    assert_eq!(inked, 46, "the whole stroke in the layer");
}

/// The check a moment after a stroke: the painter lost the stroke's end (as #1145 left it,
/// for whatever reason), the GPU still shows it; the painter's copy is put right from the
/// GPU's, so what's saved and sent is what showed. A stroke kept whole is left alone.
#[test]
fn a_strokes_end_the_painter_lost_is_put_right_from_what_shows() {
    let Some(g) = gpu() else { return };
    let (mut e, mut s) = engine(Some(&g));
    brushes::pick(&mut s, "deevad-2b-pencil");
    s.set_brush_px(4.0);
    s.settings.quick_shape = false;
    s.settings.hold_to_move = false;
    s.settings.hold_to_pick = false;
    s.view.zoom = 1.0;
    let draw = |e: &mut Engine, s: &State, y: f32| {
        e.down(s, 200.0, y, 0.8, (0.0, 0.0), 0);
        for i in 1..60u32 {
            e.moved(200.0 + i as f32 * 8.0, y, 0.8, (0.0, 0.0), i * 5);
            if i % 4 == 0 {
                frame(e, s);
            }
        }
        e.up();
    };
    let inked = |e: &Engine, y: i32| {
        let l = e.painter.active_layer();
        (200..660)
            .step_by(10)
            .filter(|&x| {
                e.painter
                    .alpha_before_stroke(l, x, y - 3, x + 1, y + 4)
                    .iter()
                    .any(|&a| a > 40)
            })
            .count()
    };
    let later = |ms: u64| Instant::now() + std::time::Duration::from_millis(ms);

    // a stroke kept whole: nothing to put right
    draw(&mut e, &s, 200.0);
    e.gpu_late_now();
    frame(&mut e, &s);
    e.tick(&mut s, later(1200));
    assert_eq!(inked(&e, 200), 46);
    assert_eq!(e.gpu_mended, 0, "nothing differed");

    // the end lost: the painter keeps what it had, the GPU shows the stroke
    draw(&mut e, &s, 300.0);
    assert!(e.gpu_late.is_some());
    e.painter.gpu_late_lost();
    e.gpu_late = None;
    assert!(inked(&e, 300) < 46, "the painter lost its end");
    // (a frame and a tick as the app goes on)
    frame(&mut e, &s);
    e.tick(&mut s, Instant::now());
    e.tick(&mut s, later(1200));
    assert!(e.gpu_mended > 0, "the check put it right");
    assert_eq!(inked(&e, 300), 46, "the whole stroke in the layer");

    // a stroke undone before its check: the check stands down, nothing comes back
    let mended = e.gpu_mended;
    draw(&mut e, &s, 400.0);
    frame(&mut e, &s);
    e.tick(&mut s, Instant::now());
    e.apply(&mut s, &crate::state::Action::Undo);
    frame(&mut e, &s);
    e.tick(&mut s, later(1200));
    frame(&mut e, &s);
    assert_eq!(e.gpu_mended, mended, "nothing put back");
    assert_eq!(inked(&e, 400), 0, "the undone stroke stays gone");
}

/// The user's recording: a stroke snapped to a shape, undone once, came back as drawn with
/// the shape still there too (double lines); a second undo took both. With the pen's lift
/// the snapped stroke is painted again as drawn (that's the step undo gives back): the
/// shape's paint on the GPU went with it, so the drawn step kept the shape. Undone once
/// now: the stroke as drawn only, in the painter and on the screen.
fn undo_after_snap(gpu: Option<&Rc<Gpu>>) -> (usize, usize, usize) {
    let (mut e, mut s) = engine(gpu);
    s.settings.editable_strokes = 200;
    brushes::pick(&mut s, "deevad-2b-pencil");
    s.set_brush_px(3.0);
    s.settings.quick_shape = true;
    s.settings.hold_to_move = false;
    s.settings.hold_to_pick = false;
    s.view.zoom = 1.0;
    // a line from (200, 300) to (800, 300), wobbling 14 px either way
    let at = |i: u32| Sample {
        x: 200.0 + i as f32 * 5.0,
        y: 300.0 + (i as f32 * std::f32::consts::PI / 12.0).sin() * 14.0,
        pressure: 0.8,
        tilt: (0.0, 0.0),
        ms: i * 5,
    };
    e.pointer(&mut s, Phase::Down, at(0));
    for i in 1..=120u32 {
        e.pointer(&mut s, Phase::Move, at(i));
        if i % 4 == 0 {
            frame(&mut e, &s);
        }
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    frame(&mut e, &s);
    assert!(e.shape.snapped, "it snapped");
    e.pointer(&mut s, Phase::Up, at(120));
    e.tick(&mut s, Instant::now());
    for _ in 0..4 {
        frame(&mut e, &s);
    }
    e.apply(&mut s, &crate::state::Action::Undo);
    e.tick(&mut s, Instant::now());
    for _ in 0..4 {
        frame(&mut e, &s);
    }
    e.painter.flush();
    let l = e.painter.active_layer();
    // where the wobble is furthest off the straight line (the shape's), x = 200 + 5·(6 + 12k)
    let far: Vec<i32> = (0..10).map(|k| 200 + 5 * (6 + 12 * k)).collect();
    let shape_left = far
        .iter()
        .filter(|&&x| {
            e.painter
                .alpha_before_stroke(l, x - 1, 298, x + 2, 303)
                .iter()
                .any(|&a| a > 40)
        })
        .count();
    let drawn = far
        .iter()
        .enumerate()
        .filter(|(k, x)| {
            let y = if k % 2 == 0 { 314 } else { 286 };
            e.painter
                .alpha_before_stroke(l, **x - 2, y - 3, **x + 3, y + 4)
                .iter()
                .any(|&a| a > 40)
        })
        .count();
    let screen = match e.gpu_link.clone() {
        Some(link) => {
            let gp = link
                .comp
                .borrow_mut()
                .as_mut()
                .unwrap()
                .read_back(&link.gpu)
                .unwrap();
            far.iter()
                .filter(|&&x| (298..=302u32).any(|y| gp[(y * W + x as u32) as usize * 4] < 200))
                .count()
        }
        None => 0,
    };
    (shape_left, drawn, screen)
}

#[test]
fn undoing_a_snap_gives_the_stroke_back_without_the_shape() {
    let (shape, drawn, _) = undo_after_snap(None);
    assert_eq!((shape, drawn), (0, 10), "on the CPU");
    let Some(g) = gpu() else { return };
    let (shape, drawn, screen) = undo_after_snap(Some(&g));
    assert_eq!(drawn, 10, "the stroke as drawn, back");
    assert_eq!(shape, 0, "none of the shape left in the painter");
    assert_eq!(screen, 0, "nor on the GPU's picture");
}

/// (By hand, #1122: Smudge across colour stripes at small and large sizes, CPU and GPU,
/// timed, the results saved: SMUDGE_OUT=folder cargo test … -- --ignored smudge_sizes.)
#[test]
#[ignore]
fn smudge_sizes() {
    let Ok(out) = std::env::var("SMUDGE_OUT") else {
        return;
    };
    let g = gpu();
    let push = std::env::var("SMUDGE_PUSH").ok();
    for (way, gpu) in [("cpu", None), ("gpu", g.as_ref())] {
        if way == "gpu" && gpu.is_none() {
            continue;
        }
        let way = if push.is_some() {
            format!("{way}-push")
        } else {
            way.to_string()
        };
        for size in [30.0f32, 200.0, 600.0] {
            let (mut e, mut s) = engine(gpu);
            let (w, h) = (W as usize, H as usize);
            let mut px = vec![0u8; w * h * 4];
            let cols = [
                [230, 60, 50],
                [250, 200, 40],
                [60, 160, 90],
                [50, 90, 220],
                [150, 60, 170],
            ];
            for y in 0..h {
                for x in 0..w {
                    let c = cols[(x / 60) % cols.len()];
                    px[(y * w + x) * 4..(y * w + x) * 4 + 4]
                        .copy_from_slice(&[c[0], c[1], c[2], 255]);
                }
            }
            frames::take_layer(&mut e, &mut s, "Stripes", &px);
            frame(&mut e, &s);
            s.tool = Tool::Smudge;
            if let Some(p) = &push {
                s.tool = Tool::Brush;
                s.tooling.engine_try = Some(p.clone());
            }
            s.set_brush_px(size);
            let y = 300.0;
            let t0 = Instant::now();
            let mut worst = 0.0f64;
            e.pointer(
                &mut s,
                Phase::Down,
                Sample {
                    x: 100.0,
                    y,
                    pressure: 0.8,
                    tilt: (0.0, 0.0),
                    ms: 0,
                },
            );
            let mut x = 100.0;
            let mut ms = 0;
            while x < 900.0 {
                x += 6.0;
                ms += 8;
                let t = Instant::now();
                e.pointer(
                    &mut s,
                    Phase::Move,
                    Sample {
                        x,
                        y,
                        pressure: 0.8,
                        tilt: (0.0, 0.0),
                        ms,
                    },
                );
                frame(&mut e, &s);
                worst = worst.max(t.elapsed().as_secs_f64() * 1000.0);
            }
            e.pointer(
                &mut s,
                Phase::Up,
                Sample {
                    x,
                    y,
                    pressure: 0.8,
                    tilt: (0.0, 0.0),
                    ms,
                },
            );
            frame(&mut e, &s);
            let total = t0.elapsed().as_secs_f64() * 1000.0;
            e.painter.flush();
            let img = e.painter.layer_rgba(e.painter.active_layer());
            image::save_buffer(
                format!("{out}/smudge-{way}-{size}.png"),
                &img,
                W,
                H,
                image::ColorType::Rgba8,
            )
            .unwrap();
            eprintln!("{way} {size}px: {total:.0} ms in all, worst move {worst:.1} ms");
        }
    }
}
