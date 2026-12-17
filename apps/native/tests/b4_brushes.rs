//! Phase 7 batch 4 ("Brushes") checks through the library.
//!
//! - `every_brush_paints_as_in_the_current_app` (`#[ignore]`: it needs the current app's
//!   strokes): every bundled brush, set up and stroked as the native app does it (the
//!   Engine's own path: the brush library, `brushes::setup`, the steady lines, the pressure
//!   curve), against what the current app's engine build paints for the same pen
//!   (`tools/native-qa/b4_brushes.mjs`, written to `PP_B4_REF`). Within ±1 a channel.
//! - `measure_every_brush_at_4k` (`#[ignore]`, release): each bundled brush on a 4K × 20
//!   layers project: what a display frame's worth of pen samples costs the frame they land
//!   in (165 Hz: one or two samples; 60 Hz: four), and the stroke's end. `PP_B4_OUT` gets
//!   the JSON.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::time::Instant;

use krayumi_native::shell::engine::brushes::{self, BUILT_BRUSHES as BRUSHES};
use krayumi_native::shell::engine::{Engine, Phase, Sample};
use krayumi_native::state::{State, Tool};

const W: u32 = 256;
const H: u32 = 160;

#[derive(Clone, Copy)]
struct Case {
    name: &'static str,
    scale: f32,
    opacity: f32,
    smoothing: f32,
    firmness: f32,
    eraser: bool,
}

const CASES: [Case; 3] = [
    Case {
        name: "plain",
        scale: 1.0,
        opacity: 1.0,
        smoothing: 0.0,
        firmness: 1.0,
        eraser: false,
    },
    Case {
        name: "tuned",
        scale: 2.5,
        opacity: 0.6,
        smoothing: 0.5,
        firmness: 0.55,
        eraser: false,
    },
    Case {
        name: "eraser",
        scale: 1.5,
        opacity: 1.0,
        smoothing: 0.0,
        firmness: 1.0,
        eraser: true,
    },
];

/// The pen's samples (as `b4_brushes.mjs`'s): x, y, pressure, ms.
fn samples() -> Vec<(f32, f32, f32, u32)> {
    let n = 90;
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let x = 24.0 + t * (W as f64 - 48.0);
            let y = H as f64 / 2.0 + (t * std::f64::consts::PI * 2.0).sin() * 38.0;
            let p = 0.12 + 0.83 * (t * std::f64::consts::PI).sin();
            (x as f32, y as f32, p as f32, i as u32 * 4)
        })
        .collect()
}

fn stroke(e: &mut Engine, s: &mut State, pts: &[(f32, f32, f32, u32)]) {
    for (i, &(x, y, p, ms)) in pts.iter().enumerate() {
        let phase = if i == 0 { Phase::Down } else { Phase::Move };
        e.pointer(
            s,
            phase,
            Sample {
                x,
                y,
                pressure: p,
                tilt: (0.0, 0.0),
                ms,
            },
        );
    }
    let &(x, y, p, ms) = pts.last().unwrap();
    e.pointer(
        s,
        Phase::Up,
        Sample {
            x,
            y,
            pressure: p,
            tilt: (0.0, 0.0),
            ms,
        },
    );
}

/// What the native app paints for `id` in case `c`: the coral base, then the brush's stroke.
fn native(id: &str, c: &Case) -> Vec<u8> {
    // (on a thread of its own: the engine's colour sampling draws from a per-thread random
    // sequence that carries on from stroke to stroke; a fresh thread starts it as a fresh
    // page of the current app does)
    let (id, c) = (id.to_string(), *c);
    std::thread::spawn(move || native_here(&id, &c))
        .join()
        .unwrap()
}

fn native_here(id: &str, c: &Case) -> Vec<u8> {
    let mut s = State::blank(Default::default());
    s.view.zoom = 1.0;
    let mut e = Engine::new(W, H);
    e.tick(&mut s, Instant::now());
    // the base: the same for every brush
    s.tool = Tool::Brush;
    s.brush_id = "classic-marker-fat".into();
    s.brush_scale = 2.0;
    s.panel.opacity = 100.0;
    s.colour = krayumi_ui::theme::hex(0xE8492F);
    let base: Vec<_> = (0..=40)
        .map(|i| {
            let t = i as f64 / 40.0;
            let x = 20.0 + t * (W as f64 - 40.0);
            let y = H as f64 / 2.0 + 10.0 * (t * 9.0).cos();
            (x as f32, y as f32, 0.9, i as u32 * 4)
        })
        .collect();
    stroke(&mut e, &mut s, &base);
    // the brush's stroke
    s.tool = if c.eraser { Tool::Eraser } else { Tool::Brush };
    s.brush_id = id.into();
    s.eraser_id = id.into();
    s.brush_scale = c.scale;
    s.panel.opacity = c.opacity * 100.0;
    s.colour = krayumi_ui::theme::hex(0x16161A);
    s.settings.smoothing.brush = c.smoothing;
    s.settings.smoothing.eraser = c.smoothing;
    // (the shell puts the pen's pressure through Pen feel's curve)
    let pts: Vec<_> = samples()
        .into_iter()
        .map(|(x, y, p, ms)| (x, y, brushes::pressure_curve(p, c.firmness), ms))
        .collect();
    stroke(&mut e, &mut s, &pts);
    e.painter.flush();
    e.painter.rgba().to_vec()
}

#[test]
#[ignore = "needs the current app's strokes: PP_B4_REF (tools/native-qa/b4_brushes.mjs)"]
fn every_brush_paints_as_in_the_current_app() {
    let Some(dir) = std::env::var_os("PP_B4_REF").map(PathBuf::from) else {
        eprintln!("PP_B4_REF isn't set");
        return;
    };
    let diff = |a: &[u8], b: &[u8]| -> (u8, usize) {
        let max = a
            .iter()
            .zip(b)
            .map(|(x, y)| x.abs_diff(*y))
            .max()
            .unwrap_or(0);
        (max, a.iter().zip(b).filter(|(x, y)| x != y).count())
    };
    // For each case and brush:
    // 1. the native app's path (the Engine, as the canvas drives it) paints exactly what the
    //    engine (its native build) paints for the same pen, as the current app's code feeds
    //    it (`direct`);
    // 2. where the engine's native build paints what its WebAssembly build (the current
    //    app's) paints, within ±1, the native app must too. Where they don't, the two builds
    //    differ in the last bits of the platforms' maths (exp, pow, sin… in WebAssembly's
    //    own library and the system's), which brushes with random, direction, speed or
    //    smudging inputs carry on along the stroke: counted, not failed.
    let mut report = Vec::new();
    let mut bad = Vec::new();
    for c in CASES {
        let d = dir.join(c.name);
        if !d.exists() {
            continue;
        }
        let (mut agree, mut within, mut identical, mut worst, mut path_same) = (0, 0, 0, 0u8, 0);
        for b in BRUSHES {
            let want = std::fs::read(d.join(format!("{}.rgba", b.id)))
                .unwrap_or_else(|e| panic!("{}: {e}", b.id));
            let got = native(b.id, &c);
            let eng = direct(b.id, &c);
            if got == eng {
                path_same += 1;
            } else {
                bad.push(format!(
                    "{} {}: the app's path {:?} from the engine's",
                    c.name,
                    b.id,
                    diff(&got, &eng)
                ));
            }
            let (max, n) = diff(&want, &got);
            identical += (max == 0) as usize;
            within += (max <= 1) as usize;
            if diff(&eng, &want).0 > 1 {
                eprintln!(
                    "  {} {}: the engine's builds differ by up to {}",
                    c.name,
                    b.id,
                    diff(&eng, &want).0
                );
            }
            if diff(&eng, &want).0 <= 1 {
                agree += 1;
                worst = worst.max(max);
                if max > 1 {
                    bad.push(format!("{} {}: up to {max} ({n} channels)", c.name, b.id));
                }
            }
        }
        eprintln!(
            "{}: the app's path as the engine's {path_same} of {}; within ±1 of the current app {within} ({identical} identical); the engine's two builds agree on {agree} (worst there {worst})",
            c.name,
            BRUSHES.len()
        );
        report.push(serde_json::json!({
            "case": c.name, "brushes": BRUSHES.len(), "appPathAsEngine": path_same,
            "withinOne": within, "identical": identical, "buildsAgree": agree,
            "worstWhereBuildsAgree": worst,
        }));
    }
    if let Some(out) = std::env::var_os("PP_B4_OUT") {
        let p = PathBuf::from(out).join("pixels.json");
        std::fs::write(&p, serde_json::to_string_pretty(&report).unwrap()).unwrap();
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

// ---- every brush at 4K × 20 layers ----

fn pct(v: &[f64], p: f64) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    if v.is_empty() {
        return 0.0;
    }
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}

/// One stroke with brush `id` across the 4K picture, the pen's samples 2 ms apart (as the
/// window checks' pen), drawn a display frame at a time at `hz`: for each frame, what its
/// samples and the picture's making cost (ms), and what the stroke's end cost.
fn frames_of(
    e: &mut Engine,
    s: &mut State,
    gpu: &krayumi_gpu::Gpu,
    comp: &mut krayumi_gpu::Compositor,
    hz: f64,
    y: f32,
) -> (Vec<f64>, f64) {
    let n = 300u32; // 0.6 s
    let pts: Vec<(f32, f32, f32, u32)> = (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            (
                600.0 + t * 2400.0,
                y + (t * std::f32::consts::TAU).sin() * 120.0,
                0.25 + 0.7 * (t * std::f32::consts::PI).sin(),
                i * 2,
            )
        })
        .collect();
    let frame_ms = 1000.0 / hz;
    let mut work = Vec::new();
    let mut i = 0usize;
    let mut k = 1.0;
    while i < pts.len() {
        let t = Instant::now();
        while i < pts.len() && (pts[i].3 as f64) < k * frame_ms {
            let (x, y, p, ms) = pts[i];
            let phase = if i == 0 { Phase::Down } else { Phase::Move };
            e.pointer(
                s,
                phase,
                Sample {
                    x,
                    y,
                    pressure: p,
                    tilt: (0.0, 0.0),
                    ms,
                },
            );
            i += 1;
        }
        e.tick(s, Instant::now());
        let _ = e.picture_gpu(s, gpu, comp);
        work.push(t.elapsed().as_secs_f64() * 1e3);
        k += 1.0;
    }
    let &(x, y, p, ms) = pts.last().unwrap();
    let t = Instant::now();
    e.pointer(
        s,
        Phase::Up,
        Sample {
            x,
            y,
            pressure: p,
            tilt: (0.0, 0.0),
            ms,
        },
    );
    e.tick(s, Instant::now());
    let _ = e.picture_gpu(s, gpu, comp);
    let end = t.elapsed().as_secs_f64() * 1e3;
    (work, end)
}

#[test]
#[ignore = "timing: PP_B4_PROJECT=<4K × 20 layers .ppstudio> cargo test --release --test b4_brushes -- --ignored measure --nocapture"]
fn measure_every_brush_at_4k() {
    use krayumi_native::shell::engine::files;
    use krayumi_native::state::Action;
    unsafe {
        std::env::set_var("KRAYUMI_NO_SYSTEM_WINDOWS", "1");
        std::env::set_var("KRAYUMI_NO_SOUND", "1");
        std::env::set_var("KRAYUMI_RELAY", "off");
    }
    let Some(project) = std::env::var_os("PP_B4_PROJECT").map(PathBuf::from) else {
        eprintln!("PP_B4_PROJECT isn't set");
        return;
    };
    let Ok(gpu) = krayumi_gpu::Gpu::new() else {
        eprintln!("skipped: no GPU");
        return;
    };
    let only: Option<Vec<String>> = std::env::var("PP_B4_ONLY")
        .ok()
        .map(|v| v.split(',').map(str::to_string).collect());
    let mut s = State::demo();
    s.onion = false;
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    e.tick(&mut s, Instant::now());
    assert!(
        files::open_path(&mut e, &mut s, &project),
        "{}",
        s.project.note
    );
    for _ in 0..10 {
        e.tick(&mut s, Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let (w, h) = (e.painter.width(), e.painter.height());
    assert_eq!((w, h), (3840, 2160));
    let mut comp =
        krayumi_gpu::Compositor::new(&gpu, w, h, brush::srgb_table(), 920 << 20).unwrap();
    let _ = e.picture_gpu(&s, &gpu, &mut comp);
    // the top layer that takes paint
    s.tool = Tool::Brush;
    s.view.zoom = 0.3;
    let mut rows = Vec::new();
    for (bi, b) in BRUSHES.iter().enumerate() {
        if only.as_ref().is_some_and(|o| !o.iter().any(|x| x == b.id)) {
            continue;
        }
        s.brush_id = b.id.into();
        s.brush_scale = 1.0;
        let mut row = serde_json::json!({"id": b.id, "name": b.name, "category": b.category});
        for hz in [165.0, 60.0] {
            let (work, end) = frames_of(
                &mut e,
                &mut s,
                &gpu,
                &mut comp,
                hz,
                700.0 + (bi % 5) as f32 * 160.0,
            );
            row[format!("p99_{hz}")] =
                serde_json::json!((pct(&work, 0.99) * 100.0).round() / 100.0);
            row[format!("max_{hz}")] = serde_json::json!((pct(&work, 1.0) * 100.0).round() / 100.0);
            row[format!("p50_{hz}")] = serde_json::json!((pct(&work, 0.5) * 100.0).round() / 100.0);
            row[format!("end_{hz}")] = serde_json::json!((end * 100.0).round() / 100.0);
            // (the next brush on the picture as it was)
            e.apply(&mut s, &Action::Undo);
            e.tick(&mut s, Instant::now());
            let _ = e.picture_gpu(&s, &gpu, &mut comp);
        }
        eprintln!("{row}");
        rows.push(row);
    }
    if let Some(out) = std::env::var_os("PP_B4_OUT") {
        let tag = std::env::var("PP_B4_TAG").unwrap_or_else(|_| "1".into());
        let p = PathBuf::from(out).join(format!("brush-work-{tag}.json"));
        std::fs::write(&p, serde_json::to_string_pretty(&rows).unwrap()).unwrap();
    }
}

/// The same stroke straight on a painter, as `b4_brushes.mjs` does it (no Engine): tells a
/// difference in the native app's path from one in the engine's own build.
fn direct(id: &str, c: &Case) -> Vec<u8> {
    let (id, c) = (id.to_string(), *c);
    std::thread::spawn(move || direct_here(&id, &c))
        .join()
        .unwrap()
}

fn direct_here(id: &str, c: &Case) -> Vec<u8> {
    let mut p = brush::Painter::new(W, H);
    let base = brushes::setup(
        &brushes::parsed("classic-marker-fat").unwrap(),
        2.0,
        1.0,
        [0xe8, 0x49, 0x2f],
        false,
    );
    p.begin_stroke();
    for i in 0..=40 {
        let t = i as f64 / 40.0;
        p.stroke_to(
            &base,
            (20.0 + t * (W as f64 - 40.0)) as f32,
            (H as f64 / 2.0 + 10.0 * (t * 9.0).cos()) as f32,
            0.9,
            0.0,
            0.0,
            if i > 0 { 0.004 } else { 0.0 },
        );
    }
    p.end_stroke(&base);
    let b = brushes::setup(
        &brushes::parsed(id).unwrap(),
        c.scale,
        c.opacity,
        [0x16, 0x16, 0x1a],
        c.eraser,
    );
    // (Hair strands paints strands, as the current app sets it up)
    if id == "pencilpilot-hair-strands" {
        p.set_strands(6, 24.0, 0.3, 0.7);
    }
    p.begin_stroke();
    // (as `b4_brushes.mjs`: the pressure through the curve, the stabilizer, dt since the
    // last painted point, the catch-up)
    let mut st = brushes::stabilizer::Stabilizer::default();
    st.length = brushes::stabilizer::string_length(c.smoothing);
    let mut last = 0u32;
    for (x, y, pr, ms) in samples() {
        if let Some(tip) = st.push(x, y, brushes::pressure_curve(pr, c.firmness)) {
            p.stroke_to(
                &b,
                tip.x,
                tip.y,
                tip.p,
                0.0,
                0.0,
                (ms - last) as f64 / 1000.0,
            );
            last = ms;
        }
    }
    for q in st.catch_up(4.0) {
        p.stroke_to(&b, q.x, q.y, q.p, 0.0, 0.0, 0.004);
    }
    p.end_stroke(&b);
    p.flush();
    p.rgba().to_vec()
}
