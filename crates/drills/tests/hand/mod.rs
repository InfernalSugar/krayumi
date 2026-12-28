//! A hand that draws the drills as well as it's told to, with the drills' own brushes: what
//! the scores are checked with (`tests/fair.rs`, `examples/score_audit.rs`).
#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use drills::svg::{Pt, pt};
use drills::{Drill, Target, edges, render, score};
use grader::{Stroke, StrokePoint};

pub const W: usize = 800;
pub const H: usize = 600;

/// A small random generator (xorshift): the same drawing every time.
pub struct Dice(u32);

impl Dice {
    pub fn new(n: u32) -> Dice {
        Dice(n.wrapping_mul(2_654_435_761) | 1)
    }
    /// -1 to 1
    pub fn roll(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f64 / u32::MAX as f64 * 2.0 - 1.0
    }
}

/// What's drawn instead of, or done to, the answer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum How {
    /// about so many px off on average, each line on its own: put a little elsewhere, leaning,
    /// bending, and trembling
    Hand(f64),
    /// the answer's own picture
    Answer,
    /// a hand 2 px off, the whole drawing elsewhere, or smaller
    Moved,
    Small,
    /// a hand 2 px off, one part in three left out
    Missing,
    /// one line across, a scribble, everything black
    Line,
    Scribble,
    Black,
}

pub fn answer(t: &Target) -> Vec<u8> {
    render::gray(&t.answer, W as u32, H as u32).expect("an answer")
}

fn fine(l: &[Pt], step: f64) -> Vec<Pt> {
    let mut out = Vec::new();
    for w in l.windows(2) {
        let n = ((w[1].x - w[0].x).hypot(w[1].y - w[0].y) / step)
            .ceil()
            .max(1.0) as usize;
        for i in 0..n {
            let t = i as f64 / n as f64;
            out.push(pt(
                w[0].x + (w[1].x - w[0].x) * t,
                w[0].y + (w[1].y - w[0].y) * t,
            ));
        }
    }
    out.extend(l.last().copied());
    out
}

/// A line as a hand `off` px out draws it, and how far off it came, on average, px.
fn by_hand(l: &[Pt], off: f64, dice: &mut Dice) -> (Vec<Pt>, f64) {
    let p = fine(l, 5.0);
    let n = p.len() as f64;
    let (a, b) = (p[0], p[p.len() - 1]);
    let len = l
        .windows(2)
        .map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y))
        .sum::<f64>();
    let put = pt(dice.roll(), dice.roll());
    let (lean, bend, wave, phase) = (dice.roll(), dice.roll(), dice.roll(), dice.roll() * 3.0);
    let closed = (b.x - a.x).hypot(b.y - a.y) < 2.0;
    let raw: Vec<(Pt, Pt)> = (0..p.len())
        .map(|i| {
            let (q, r) = (p[i.saturating_sub(1)], p[(i + 1).min(p.len() - 1)]);
            let d = (r.x - q.x).hypot(r.y - q.y).max(1e-9);
            let t = i as f64 / n;
            let s = t * len;
            // (the tremble: any hand's, hardly more in one that misses more; shaking has a test
            // of its own, `edges.rs`)
            let trem = off.min(1.0)
                * (0.18 + 0.012 * off)
                * ((s / 7.0 + phase).sin() + 0.8 * (s / 11.0).cos());
            let across = if closed {
                1.1 * bend * (t * std::f64::consts::TAU * 2.0 + phase).sin()
                    + 0.5 * wave * (t * std::f64::consts::TAU * 3.0).cos()
            } else {
                1.3 * lean * (t - 0.5) * 2.0
                    + 1.3 * bend * (t * std::f64::consts::PI).sin()
                    + 0.7 * wave * (t * 3.0 * std::f64::consts::PI + phase).sin()
            };
            let k = across;
            (
                pt(
                    p[i].x + trem * -(r.y - q.y) / d,
                    p[i].y + trem * (r.x - q.x) / d,
                ),
                pt(
                    0.9 * put.x - (r.y - q.y) / d * k,
                    0.9 * put.y + (r.x - q.x) / d * k,
                ),
            )
        })
        .collect();
    // (sized so it's `off` on average, across the line)
    let mean = raw.iter().map(|(_, o)| o.x.hypot(o.y)).sum::<f64>() / n;
    let k = off / mean.max(0.05);
    let out: Vec<Pt> = raw
        .iter()
        .map(|(p, o)| pt(p.x + o.x * k, p.y + o.y * k))
        .collect();
    (out, off)
}

/// The drill's brush (`drills::brush_of` in the app), as it's set for the drills.
fn brush_of(kind: &str) -> hokusai::Brush {
    let (id, px): (&str, f32) = match kind {
        "pencil" => ("deevad-2b-pencil", 5.0),
        "marker" => ("classic-marker-fat", 24.0),
        _ => ("ramon-thin-pen", 4.0),
    };
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/brushes");
    let json = std::fs::read_to_string(dir.join(format!("{id}.myb"))).expect("the brush");
    let b = hokusai::myb::from_str(&json).expect("a brush");
    let natural = b.get(hokusai::BrushSetting::Radius).base_value;
    let scale = 2f32.powf((px / 2.0).ln() - natural);
    krayumi_brush_look::setup(&b, scale, 1.0, [22, 22, 26], false)
}

/// Strokes painted by the engine, grey on white.
pub fn painted(lines: &[(Vec<Pt>, bool)], brush: &str) -> (Vec<u8>, Vec<Stroke>) {
    let b = brush_of(brush);
    let mut p = brush::Painter::new(W as u32, H as u32);
    let mut strokes = Vec::new();
    for (l, thinning) in lines {
        let l = fine(l, 4.0);
        let n = l.len() as f64;
        p.begin_stroke();
        let mut points = Vec::new();
        for (i, q) in l.iter().enumerate() {
            let t = i as f64 / n;
            // (as a pen's pressed: up at the start, off at the end)
            let press = if *thinning {
                0.95 - 0.88 * t
            } else {
                0.62 * (t * 12.0 + 0.5).min(1.0) * ((1.0 - t) * 12.0 + 0.4).min(1.0)
            };
            p.stroke_to(&b, q.x as f32, q.y as f32, press as f32, 0.0, 0.0, 0.008);
            points.push(StrokePoint {
                x: q.x as f32,
                y: q.y as f32,
                pressure: press as f32,
                t: i as f64 * 8.0,
            });
        }
        p.end_stroke(&b);
        strokes.push(Stroke {
            brush_id: brush.into(),
            eraser: false,
            points,
        });
    }
    p.flush();
    let id = p.active_layer();
    (score::to_gray(&p.layer_rgba(id)), strokes)
}

/// The lines a drill's answer is made of (one line's own ends, where that's the target).
pub fn asked(t: &Target) -> Vec<Vec<Pt>> {
    if let Some((a, b)) = t.segment.or(t.taper) {
        return vec![vec![a, b]];
    }
    // (only what shows: a shape in front hides the lines behind it)
    let a = answer(t);
    let shows = |p: &Pt| {
        let (x, y) = (p.x.round() as i64, p.y.round() as i64);
        (-2..=2).any(|v| {
            (-2..=2).any(|u| {
                let (x, y) = (x + u, y + v);
                (0..W as i64).contains(&x)
                    && (0..H as i64).contains(&y)
                    && a[y as usize * W + x as usize] < 200
            })
        })
    };
    let mut out = Vec::new();
    for l in edges::lines_of(&t.answer) {
        let mut run: Vec<Pt> = Vec::new();
        for p in fine(&l, 3.0) {
            if shows(&p) {
                run.push(p);
            } else if run.len() > 5 {
                out.push(std::mem::take(&mut run));
            } else {
                run.clear();
            }
        }
        if run.len() > 5 {
            out.push(run);
        }
    }
    out
}

/// Whether a drill can be drawn line by line (else its answer's shapes are moved about).
pub fn is_lines(d: &Drill, t: &Target) -> bool {
    // (parts filled in, an iris or a mouth, are shapes as well as lines)
    // (and tubes, a white line down the middle of a thick one, are drawn round)
    let filled = t.answer.matches("fill=\"#").count() > 1 || t.answer.contains("stroke=\"#fff\"");
    // (hatching is lines, and drawn line by line)
    if d.id.contains("hatching") {
        return true;
    }
    d.kind != "values" && (t.taper.is_some() || (!asked(t).is_empty() && !filled))
}

/// The answer's picture with everything in it about `off` px out of place.
fn shoved(a: &[u8], how: How, seed: u32) -> Vec<u8> {
    let mut dice = Dice::new(seed);
    let f: Vec<f64> = (0..8).map(|_| dice.roll() * 3.0).collect();
    // (mean distance of this field at size 1: about 0.93)
    let off = match how {
        How::Hand(v) => v / 0.93,
        _ => 2.0,
    };
    let mut g = vec![255u8; W * H];
    for y in 0..H {
        for x in 0..W {
            let (u, v) = (x as f64, y as f64);
            let (mut u, mut v) = match how {
                How::Moved => (u - 45.0, v - 25.0),
                How::Small => (400.0 + (u - 400.0) / 0.8, 300.0 + (v - 300.0) / 0.8),
                _ => (u, v),
            };
            let (p, q) = (u, v);
            u += off
                * ((q / 67.0 + f[0]).sin()
                    + 0.6 * (p / 91.0 + f[1]).cos()
                    + 0.25 * (q / 23.0 + f[2]).sin());
            v += off
                * ((p / 73.0 + f[3]).sin()
                    + 0.6 * (q / 83.0 + f[4]).cos()
                    + 0.25 * (p / 29.0 + f[5]).sin());
            if how == How::Missing && x < W * 2 / 5 {
                continue;
            }
            let (u, v) = (u.round(), v.round());
            if u >= 0.0 && v >= 0.0 && (u as usize) < W && (v as usize) < H {
                g[y * W + x] = a[v as usize * W + u as usize];
            }
        }
    }
    g
}

/// A drill's round, drawn.
pub fn drawing(d: &Drill, t: &Target, how: How, seed: u32) -> (Vec<u8>, Vec<Stroke>) {
    let mut dice = Dice::new(seed + 17);
    match how {
        How::Line => {
            return painted(
                &[(vec![pt(90.0, 520.0), pt(700.0, 130.0)], false)],
                &d.brush,
            );
        }
        How::Scribble => {
            let p: Vec<Pt> = (0..1100)
                .map(|i| {
                    let a = i as f64 * 0.11;
                    pt(
                        400.0 + 270.0 * (a * 1.31).sin(),
                        300.0 + 210.0 * (a * 1.73).cos(),
                    )
                })
                .collect();
            return painted(&[(p, false)], &d.brush);
        }
        How::Black => {
            let (_, s) = painted(&[(vec![pt(10.0, 10.0), pt(700.0, 500.0)], false)], "pen");
            return (vec![22; W * H], s);
        }
        _ => {}
    }
    if how == How::Answer {
        let (_, s) = painted(
            &asked(t)
                .into_iter()
                .map(|l| (l, t.taper.is_some()))
                .collect::<Vec<_>>(),
            &d.brush,
        );
        return (answer(t), s);
    }
    if !is_lines(d, t) {
        return (shoved(&answer(t), how, seed), Vec::new());
    }
    let off = match how {
        How::Hand(v) => v,
        _ => 2.0,
    };
    let all = asked(t);
    let lines: Vec<(Vec<Pt>, bool)> = all
        .iter()
        .enumerate()
        .filter(|(i, _)| how != How::Missing || all.len() < 3 || i % 3 != 1)
        .map(|(_, l)| {
            let l = if how == How::Missing && all.len() < 3 {
                let f = fine(l, 5.0);
                f[..f.len() * 3 / 5].to_vec()
            } else {
                l.clone()
            };
            let (l, _) = by_hand(&l, off, &mut dice);
            let l = l
                .into_iter()
                .map(|p| match how {
                    How::Moved => pt(p.x + 45.0, p.y + 25.0),
                    How::Small => pt(400.0 + (p.x - 400.0) * 0.8, 300.0 + (p.y - 300.0) * 0.8),
                    _ => p,
                })
                .collect();
            (l, t.taper.is_some())
        })
        .collect();
    painted(&lines, &d.brush)
}

/// The mean score of `rounds` rounds of a drill drawn so.
pub fn scored(d: &Drill, how: How, rounds: u32) -> f64 {
    (0..rounds)
        .map(|i| {
            let t = drills::target(&d.id, 1000 + i * 7919, W as f64, H as f64).expect("a target");
            let (g, s) = drawing(d, &t, how, i * 31 + 5);
            score::grade_round(d, W, H, &g, &answer(&t), &s, &t).score
        })
        .sum::<f64>()
        / rounds as f64
}

/// `f` for every drill, on four threads, in the list's order.
pub fn each<T: Send>(f: impl Fn(&'static Drill) -> T + Sync) -> Vec<(&'static Drill, T)> {
    let list = drills::drills();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(d) = list.get(i) else { return };
                    let r = f(d);
                    out.lock().unwrap().push((i, d, r));
                }
            });
        }
    });
    let mut out = out.into_inner().unwrap();
    out.sort_by_key(|x| x.0);
    out.into_iter().map(|(_, d, r)| (d, r)).collect()
}
