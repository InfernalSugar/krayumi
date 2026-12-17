//! Performance budgets (S11-T02, #212): `krayumi --perf-check` builds a heavy animated project
//! in memory (1920 × 1080, 32 painted layers, a quarter of each covered, some see-through,
//! a few with blend modes; the top [`ANIMATED`] layers show another drawing every frame),
//! then makes its frames one after another on the CPU, as fast playback and exports do
//! (the unchanged bottom layers kept between frames: `brush::FrameKeep`), and measures:
//!
//! - **Frame time:** the median must fit 24 frames a second ([`FRAME_BUDGET_MS`]) and the
//!   slowest frame within four frames or two whole frames (the first makes the kept layers).
//! - **Memory:** what the project and its frames took (the process's resident memory, on
//!   Linux) must fit [`MEMORY_BUDGET_MB`], what a 4 GB tablet can give a drawing app.
//!
//! Steady on shared machines (CI's runners): the frames are made in [`ROUNDS`] rounds and the
//! best round counts (another job on the same machine only ever makes a round slower), and
//! a fixed piece of work that's none of the app's code ([`machine_ms`]) is timed the same
//! way, so a release can be compared with the last one for the machine's speed
//! (`relative`: frame time ÷ machine time), not by milliseconds on whichever runner it got.
//!
//! It prints what it measured (and writes it as JSON with `--json <file>`), and fails (exit
//! code 1) when a budget is missed. CI runs it on every release build (`native.yml`).
//! Measured on the CPU, which is what exports and fast playback use; the canvas itself
//! is drawn on the graphics card, which is faster.

use std::time::Instant;

/// The project measured.
pub const WIDTH: u32 = 1920;
pub const HEIGHT: u32 = 1080;
pub const LAYERS: u32 = 32;
/// How many frames are timed.
pub const FRAMES: usize = 48;
/// The top layers that animate (a new drawing every frame).
pub const ANIMATED: u32 = 4;
/// 24 frames a second.
pub const FRAME_BUDGET_MS: f64 = 1000.0 / 24.0;
/// Rounds of frames made: the best counts.
pub const ROUNDS: usize = 5;
/// A 4 GB tablet's share for a drawing app.
pub const MEMORY_BUDGET_MB: f64 = 1536.0;

/// What was measured.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub width: u32,
    pub height: u32,
    pub layers: usize,
    pub frames: usize,
    pub median_ms: f64,
    pub slowest_ms: f64,
    /// a frame made whole, every layer composited again (for comparison)
    pub whole_ms: f64,
    pub frame_budget_ms: f64,
    /// resident memory the project and its frames took (None: not measured here)
    pub memory_mb: Option<f64>,
    pub memory_budget_mb: f64,
    pub threads: usize,
    /// each round's median frame time (the best is `median_ms`)
    pub round_medians_ms: Vec<f64>,
    /// how long the machine took over the fixed reference work ([`machine_ms`], the best of
    /// [`ROUNDS`]), and the frame time as a share of it: what compares across machines
    pub machine_ms: f64,
    pub relative: f64,
}

impl Report {
    /// The budgets missed, in words.
    pub fn missed(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.median_ms > self.frame_budget_ms {
            out.push(format!(
                "a frame takes {:.1} ms (median), over {:.1} ms (24 frames a second)",
                self.median_ms, self.frame_budget_ms
            ));
        }
        // (the slowest frame is the first that makes the kept layers: about one whole
        // frame on this machine; it makes those and the frame: up to two whole frames, or four)
        let most = (4.0 * self.frame_budget_ms).max(2.0 * self.whole_ms);
        if self.slowest_ms > most {
            out.push(format!(
                "the slowest frame takes {:.1} ms, over {most:.1} ms",
                self.slowest_ms
            ));
        }
        if let Some(m) = self.memory_mb
            && m > self.memory_budget_mb
        {
            out.push(format!(
                "the project takes {m:.0} MB, over {:.0} MB",
                self.memory_budget_mb
            ));
        }
        out
    }
}

/// The process's resident memory, in MB (Linux; elsewhere None).
fn resident_mb() -> Option<f64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: f64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    Some(pages * 4096.0 / (1024.0 * 1024.0))
}

/// Layer `i` of `n`'s picture (`w` × `h` RGBA): a band a quarter of the canvas high, its
/// own colour, a soft-edged circle cut out of it, every fourth layer half see-through.
pub fn layer_picture(i: u32, n: u32, w: u32, h: u32) -> Vec<u8> {
    let mut px = vec![0u8; (w * h * 4) as usize];
    let band = (h / 4).max(1);
    let top = (i * h.saturating_sub(band)) / n.max(1);
    let colour = [
        (37 + i * 53) as u8,
        (91 + i * 29) as u8,
        (160 + i * 71) as u8,
    ];
    let alpha = if i % 4 == 3 { 128 } else { 255 };
    let (cx, cy, r) = (
        (w as f32) * ((i as f32 * 0.37) % 1.0),
        (top + band / 2) as f32,
        band as f32 * 0.4,
    );
    for y in top..(top + band).min(h) {
        for x in 0..w {
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            let a = if d < r { 0.0 } else { ((d - r) / 6.0).min(1.0) };
            let o = ((y * w + x) * 4) as usize;
            px[o..o + 3].copy_from_slice(&colour);
            px[o + 3] = (alpha as f32 * a) as u8;
        }
    }
    px
}

/// Builds the project and measures it (`w` × `h`, `layers`, `frames` timed).
pub fn measure(w: u32, h: u32, layers: u32, frames: usize) -> Result<Report, String> {
    let before = resident_mb();
    let mut p = brush::Painter::new(w, h);
    let blends = [
        brush::Blend::Multiply,
        brush::Blend::Screen,
        brush::Blend::Overlay,
    ];
    let mut made = p.layers().len();
    for i in 0..layers {
        let id = p.add_layer(&format!("Layer {}", i + 1));
        if id == 0 {
            return Err(format!("only {made} layers could be made"));
        }
        if !p.replace_layer_rgba(id, &layer_picture(i, layers, w, h), false) {
            return Err(format!("layer {} couldn't be painted", i + 1));
        }
        if i % 8 == 7
            && let Some(mut props) = p
                .layers()
                .iter()
                .find(|l| l.id == id)
                .map(|l| l.props.clone())
        {
            props.blend = blends[(i / 8) as usize % blends.len()];
            p.set_layer_props(id, props, false);
        }
        made += 1;
    }
    p.ensure_drawings();
    // the top layers animate: a second drawing each, shown every other frame
    let ids: Vec<u32> = p.layers().iter().map(|l| l.id).collect();
    let top: Vec<u32> = ids.iter().rev().take(ANIMATED as usize).copied().collect();
    let first: Vec<u32> = top.iter().map(|l| p.layer_drawing(*l)).collect();
    let second: Vec<u32> = first.iter().map(|d| p.copy_drawing(*d)).collect();
    let pairs = |f: usize| -> Vec<u32> {
        top.iter()
            .zip(if f.is_multiple_of(2) { &first } else { &second })
            .flat_map(|(l, d)| [*l, *d])
            .collect()
    };
    // (a frame made whole, for comparison)
    let t = Instant::now();
    std::hint::black_box(p.render_frame(&pairs(0), 1, &[]));
    let whole_ms = t.elapsed().as_secs_f64() * 1000.0;
    // the frames one after another, as playback and exports make them (the first few make
    // the kept bottom layers: they count too); in rounds, each starting afresh, the best
    // round counting (its median and its slowest)
    let mut medians = Vec::with_capacity(ROUNDS);
    let mut slowest = f64::MAX;
    let mut n = 0;
    for _ in 0..ROUNDS {
        let mut keep = brush::FrameKeep::new();
        let mut times = Vec::with_capacity(frames);
        for f in 0..frames.max(1) {
            let t = Instant::now();
            let px = p.render_frame_kept(&mut keep, &pairs(f), 1, &[], &[]);
            std::hint::black_box(&px);
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        n = times.len();
        medians.push(times[times.len() / 2]);
        slowest = slowest.min(*times.last().unwrap_or(&0.0));
    }
    let after = resident_mb();
    let median_ms = medians.iter().copied().fold(f64::MAX, f64::min);
    let machine = machine_ms();
    Ok(Report {
        width: w,
        height: h,
        layers: made,
        frames: n,
        median_ms,
        slowest_ms: slowest,
        whole_ms,
        frame_budget_ms: FRAME_BUDGET_MS,
        memory_mb: before.zip(after).map(|(b, a)| (a - b).max(0.0)),
        memory_budget_mb: MEMORY_BUDGET_MB,
        threads: threads(),
        round_medians_ms: medians,
        machine_ms: machine,
        relative: if machine > 0.0 {
            median_ms / machine
        } else {
            0.0
        },
    })
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// How fast this machine is, in ms: a fixed piece of work that's none of the app's code (so
/// it doesn't change when the app does), shaped as compositing is (a 1080p picture's worth
/// of 16-bit channels mixed over another, several times, split over every thread, as the
/// frames are), the best of [`ROUNDS`].
pub fn machine_ms() -> f64 {
    const PASSES: usize = 12;
    let n = (WIDTH * HEIGHT * 4) as usize;
    let src: Vec<u16> = (0..n)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 17) as u16)
        .collect();
    let mut dst: Vec<u16> = (0..n).map(|i| (i as u16).wrapping_mul(31)).collect();
    let k = threads();
    let chunk = n.div_ceil(k).max(4);
    let mut best = f64::MAX;
    for _ in 0..ROUNDS {
        let t = Instant::now();
        std::thread::scope(|sc| {
            for (d, s) in dst.chunks_mut(chunk).zip(src.chunks(chunk)) {
                sc.spawn(move || {
                    for pass in 0..PASSES {
                        let a = 0x4000 + pass as u32 * 0x300;
                        for (dv, sv) in d.iter_mut().zip(s) {
                            *dv = ((*sv as u32 * a + *dv as u32 * (0x8000 - a)) >> 15) as u16;
                        }
                    }
                });
            }
        });
        std::hint::black_box(&dst);
        best = best.min(t.elapsed().as_secs_f64() * 1000.0);
    }
    best
}

/// `krayumi --perf-check [--json <file>]`: measures, prints, writes the JSON; an error if a
/// budget is missed.
pub fn run(json: Option<String>) -> Result<(), String> {
    let r = measure(WIDTH, HEIGHT, LAYERS, FRAMES)?;
    println!(
        "Performance check: {} × {}, {} layers, {} frames on {} threads",
        r.width, r.height, r.layers, r.frames, r.threads
    );
    println!(
        "  frame: {:.1} ms median, {:.1} ms slowest (budget {:.1} ms: 24 frames a second)",
        r.median_ms, r.slowest_ms, r.frame_budget_ms
    );
    println!(
        "  (a frame made whole, every layer again: {:.1} ms)",
        r.whole_ms
    );
    println!(
        "  rounds: {} (the best counts); this machine: {:.1} ms for the reference work, a frame {:.2}× that",
        r.round_medians_ms
            .iter()
            .map(|m| format!("{m:.1}"))
            .collect::<Vec<_>>()
            .join(", "),
        r.machine_ms,
        r.relative
    );
    match r.memory_mb {
        Some(m) => println!("  memory: {m:.0} MB (budget {:.0} MB)", r.memory_budget_mb),
        None => println!("  memory: not measured on this system"),
    }
    if let Some(path) = json {
        let text = serde_json::to_string_pretty(&r).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| format!("{path}: {e}"))?;
    }
    let missed = r.missed();
    if missed.is_empty() {
        println!("  within budget");
        Ok(())
    } else {
        Err(format!("over budget: {}", missed.join("; ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_project_is_measured() {
        let r = measure(160, 90, 8, 6).expect("measured");
        assert!(r.layers >= 8);
        assert_eq!(r.frames, 6);
        assert!(r.median_ms >= 0.0 && r.slowest_ms >= r.median_ms);
        // the best of the rounds counts, and the machine's speed comes with it
        assert_eq!(r.round_medians_ms.len(), ROUNDS);
        assert!(r.round_medians_ms.iter().all(|m| *m >= r.median_ms));
        assert!(r.machine_ms > 0.0 && r.relative > 0.0);
    }

    #[test]
    fn layers_cover_a_band_each() {
        let px = layer_picture(0, 4, 40, 40);
        let painted = px.chunks(4).filter(|p| p[3] > 0).count();
        // (a quarter high, less the hole)
        assert!(painted > 40 * 10 / 2 && painted <= 40 * 10, "{painted}");
        let half = layer_picture(3, 4, 40, 40);
        assert!(half.chunks(4).all(|p| p[3] <= 128));
    }

    #[test]
    fn missed_budgets_are_said() {
        let mut r = Report {
            width: 1,
            height: 1,
            layers: 1,
            frames: 1,
            median_ms: 10.0,
            slowest_ms: 20.0,
            whole_ms: 100.0,
            frame_budget_ms: FRAME_BUDGET_MS,
            memory_mb: Some(100.0),
            memory_budget_mb: MEMORY_BUDGET_MB,
            threads: 1,
            round_medians_ms: vec![10.0],
            machine_ms: 5.0,
            relative: 2.0,
        };
        assert!(r.missed().is_empty());
        r.median_ms = 50.0;
        r.memory_mb = Some(4000.0);
        assert_eq!(r.missed().len(), 2);
    }
}
