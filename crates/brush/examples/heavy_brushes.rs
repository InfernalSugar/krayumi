//! (bench) the heaviest brushes on a 4K canvas: a fast stroke, its cost per display frame's
//! worth of pen samples; and a hash of what every brush paints (to prove a speed-up changes
//! no pixel). `cargo run --release -p krayumi-brush --example heavy_brushes [hashes.txt]`
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use brush::Painter;
use std::fs;
use std::time::Instant;

fn load(id: &str) -> hokusai::Brush {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/web/static/brushes")
        .join(format!("{id}.myb"));
    let mut b = hokusai::myb::from_str(&fs::read_to_string(p).unwrap()).unwrap();
    brush::set_brush_rgb(&mut b, 150, 60, 40);
    b
}

/// a 0.6 s stroke across 2 400 px of a 4K canvas painted mid-grey first, samples 2 ms apart;
/// returns the p99 and max ms of 3-sample (165 Hz frame) groups and the stroke end
fn bench(id: &str) -> (f64, f64, f64) {
    let b = load(id);
    let flush = std::env::var_os("FLUSH").is_some();
    let mut p = Painter::new(3840, 2160);
    let mut base = load("deevad-2b-pencil");
    brush::set_brush_rgb(&mut base, 120, 130, 140);
    p.begin_stroke();
    for i in 0..200 {
        let t = i as f32 / 199.0;
        p.stroke_to(&base, 500.0 + t * 2800.0, 1080.0, 1.0, 0.0, 0.0, 0.002);
    }
    p.end_stroke(&base);
    p.flush();
    p.begin_stroke();
    let mut groups = Vec::new();
    let mut t0 = Instant::now();
    for i in 0..300 {
        let t = i as f32 / 299.0;
        p.stroke_to(
            &b,
            700.0 + t * 2400.0,
            1080.0 + (t * 9.0).sin() * 120.0,
            0.4 + 0.5 * t,
            0.0,
            0.0,
            0.002,
        );
        if i % 3 == 2 {
            // (FLUSH: composited each frame, as the window does)
            if flush {
                p.flush();
            }
            groups.push(t0.elapsed().as_secs_f64() * 1e3);
            t0 = Instant::now();
        }
    }
    // the cost over the stroke, by thirds (it should stay flat)
    if std::env::var_os("THIRDS").is_some() {
        let n = groups.len() / 3;
        let mean = |g: &[f64]| g.iter().sum::<f64>() / g.len().max(1) as f64;
        println!(
            "  {id} thirds: {:.1} / {:.1} / {:.1} ms a frame",
            mean(&groups[..n]),
            mean(&groups[n..2 * n]),
            mean(&groups[2 * n..])
        );
    }
    let e = Instant::now();
    p.end_stroke(&b);
    let end = e.elapsed().as_secs_f64() * 1e3;
    groups.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (
        groups[groups.len() * 99 / 100],
        groups[groups.len() - 1],
        end,
    )
}

fn hash_of(id: &str) -> u64 {
    let b = load(id);
    let mut p = Painter::new(320, 200);
    let mut base = load("deevad-2b-pencil");
    brush::set_brush_rgb(&mut base, 30, 90, 200);
    p.begin_stroke();
    for i in 0..40 {
        p.stroke_to(&base, 20.0 + i as f32 * 7.0, 100.0, 1.0, 0.0, 0.0, 0.01);
    }
    p.end_stroke(&base);
    p.begin_stroke();
    for i in 0..80 {
        let t = i as f32 / 79.0;
        p.stroke_to(
            &b,
            20.0 + t * 280.0,
            100.0 + (t * 7.0).sin() * 50.0,
            0.3 + 0.6 * t,
            0.2,
            0.1,
            0.008,
        );
    }
    p.end_stroke(&b);
    p.flush();
    // FNV-1a: the same on every machine and Rust version
    p.rgba().iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ *b as u64).wrapping_mul(0x100_0000_01b3)
    })
}

fn main() {
    let heavy = [
        "aotz-011-oilbrush",
        "aotz-073-surface-sketch",
        "dirty-fx-wet-line",
        "dirty-dirty-knife",
        "aotz-020-water",
        "aotz-016-gouache",
        "experimental-fur",
    ];
    let only = std::env::var("ONLY").ok();
    let hash_only = std::env::var_os("HASH_ONLY").is_some();
    for id in heavy {
        if hash_only {
            break;
        }
        if only.as_deref().is_some_and(|o| o != id) {
            continue;
        }
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/web/static/brushes")
            .join(format!("{id}.myb"));
        if !path.exists() {
            println!("{id}: not found");
            continue;
        }
        let runs: Vec<_> = (0..3).map(|_| bench(id)).collect();

        println!(
            "{id}: frame p99 {:.1}/{:.1}/{:.1} ms, max {:.1}, end {:.1}",
            runs[0].0, runs[1].0, runs[2].0, runs[0].1, runs[0].2
        );
    }
    if let Some(out) = std::env::args().nth(1) {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/web/static/brushes");
        let mut ids: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| {
                let p = e.unwrap().path();
                (p.extension()? == "myb")
                    .then(|| p.file_stem().unwrap().to_string_lossy().into_owned())
            })
            .collect();
        ids.sort();
        // (each brush twice: brushes that sample colour at random differ run to run)
        let s: String = ids
            .iter()
            .map(|id| format!("{id} {} {}\n", hash_of(id), hash_of(id)))
            .collect();
        fs::write(out, s).unwrap();
    }
}
