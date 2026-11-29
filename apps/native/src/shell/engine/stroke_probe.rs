//! A heavy brush's long stroke through the engine, a tick every frame as the window ticks:
//! where each frame's time goes, by thirds of the stroke (it should stay flat).
//! `cargo test --release -p pencilpilot-native --lib stroke_probe -- --ignored --nocapture`

use std::time::{Duration, Instant};

use super::{Engine, Phase, Sample};
use crate::state::{State, Tool};

#[test]
#[ignore]
fn stroke_probe() {
    let id = std::env::var("BRUSH").unwrap_or("aotz-073-surface-sketch".into());
    let mut s = State::demo();
    s.view.doc_w = 3840;
    s.view.doc_h = 2160;
    let mut e = Engine::new(3840, 2160);
    e.tick(&mut s, Instant::now());
    // (PROJECT: a project of the QA's, open)
    if let Ok(p) = std::env::var("PROJECT") {
        assert!(
            super::files::open_path(&mut e, &mut s, std::path::Path::new(&p)),
            "{}",
            s.project.note
        );
        e.tick(&mut s, Instant::now());
        eprintln!(
            "{} layers, {}×{}",
            s.layers.len(),
            e.painter.width(),
            e.painter.height()
        );
    }
    let gpu = pencilpilot_gpu::Gpu::new().expect("a GPU");
    let mut comp =
        pencilpilot_gpu::Compositor::new(&gpu, 3840, 2160, brush::srgb_table(), 920 << 20)
            .expect("compositor");
    let _ = e.picture_gpu(&s, &gpu, &mut comp);
    s.tool = Tool::Brush;
    s.brush_id = id.clone();
    e.tick(&mut s, Instant::now());
    // QA's strokes: one after another, 200 points 2 ms apart, ~2000 px each, the pen
    // lifted between
    let strokes: u32 = std::env::var("STROKES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(12);
    let (mut paint, mut tick, mut pic) = (Vec::new(), Vec::new(), Vec::new());
    let mut ups = Vec::new();
    let mut ms = 0u32;
    for k in 0..strokes {
        let y = 450.0 + (k % 25) as f32 * 40.0;
        let at = |i: u32, ms: u32| {
            let t = i as f32 / 199.0;
            Sample {
                x: 375.0 + t * 1675.0,
                y: y + t * 125.0,
                pressure: 0.5,
                tilt: (0.0, 0.0),
                ms,
            }
        };
        e.pointer(&mut s, Phase::Down, at(0, ms));
        let mut i = 1;
        while i < 200 {
            let t = Instant::now();
            for _ in 0..8 {
                if i < 200 {
                    ms += 2;
                    e.pointer(&mut s, Phase::Move, at(i, ms));
                    i += 1;
                }
            }
            paint.push(t.elapsed());
            let t = Instant::now();
            e.tick(&mut s, Instant::now());
            tick.push(t.elapsed());
            let t = Instant::now();
            let _ = e.picture_gpu(&s, &gpu, &mut comp);
            pic.push(t.elapsed());
        }
        let t = Instant::now();
        e.pointer(&mut s, Phase::Up, at(199, ms));
        e.tick(&mut s, Instant::now());
        let _ = e.picture_gpu(&s, &gpu, &mut comp);
        ups.push(t.elapsed());
        ms += 30;
    }
    eprintln!(
        "pen lifts (ms): {:?}",
        ups.iter()
            .map(|d| (d.as_secs_f64() * 1e3).round())
            .collect::<Vec<_>>()
    );
    let stroking = e.is_stroking();
    let layer = e.painter.active_layer();
    eprintln!(
        "stroking {stroking}, brush found {}, scale {}, tiles on the layer {}",
        super::brush_by_id(&id).is_some(),
        s.brush_scale,
        e.painter.layer_tiles(layer).len()
    );
    let third = |v: &[Duration]| {
        let k = v.len() / 3;
        let m = |g: &[Duration]| g.iter().sum::<Duration>().as_secs_f64() * 1e3 / g.len() as f64;
        format!(
            "{:.1} / {:.1} / {:.1}",
            m(&v[..k]),
            m(&v[k..2 * k]),
            m(&v[2 * k..])
        )
    };
    eprintln!(
        "{id}: painting {} ms, tick {} ms, picture {} ms a frame",
        third(&paint),
        third(&tick),
        third(&pic)
    );
}
