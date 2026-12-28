//! Are the drills' scores fair? Every drill drawn as well, or as badly, as is known, and
//! scored as the app and the website score it: a table (Markdown), and what's wrong in it.
//!
//! ```text
//! cargo run --release -p krayumi-drills --features render --example score_audit
//! ```

use drills::svg::{Pt, pt};
use drills::{Drill, Target, edges, render, score};
use grader::{Stroke, StrokePoint};

const W: usize = 800;
const H: usize = 600;
const SEEDS: u32 = 4;

/// How a drawing differs from the answer.
#[derive(Clone, Copy, PartialEq)]
enum How {
    Exact,
    /// a hand that shakes, by up to about so many px
    Off(f64),
    Moved,
    Small,
    Half,
    Line,
    Scribble,
    Black,
    /// exact, with a light, grainy pencil
    Pencil,
}

const ALL: [(&str, How); 12] = [
    ("exact", How::Exact),
    ("good (3 px)", How::Off(3.0)),
    ("fair (8 px)", How::Off(8.0)),
    ("poor (18 px)", How::Off(18.0)),
    ("bad (40 px)", How::Off(40.0)),
    ("moved", How::Moved),
    ("80 % size", How::Small),
    ("half", How::Half),
    ("one line", How::Line),
    ("scribble", How::Scribble),
    ("all black", How::Black),
    ("exact, pencil", How::Pencil),
];

/// Where a point of the drawing comes from in the answer, and (the other way) goes to.
fn moved(how: How, p: Pt, back: bool) -> Pt {
    let s = if back { -1.0 } else { 1.0 };
    match how {
        How::Off(by) => {
            // (slow bends and a quicker tremble)
            let a = (p.y / 61.0 + 1.0).sin() + 0.7 * (p.x / 83.0).cos();
            let b = (p.x / 71.0 + 2.0).sin() - 0.7 * (p.y / 97.0).cos();
            let t = 0.35 * ((p.x + p.y) / 17.0).sin();
            pt(p.x + s * by * 0.7 * (a + t), p.y + s * by * 0.7 * (b - t))
        }
        How::Moved => pt(p.x + s * 60.0, p.y + s * 35.0),
        How::Small => {
            let k = if back { 1.0 / 0.8 } else { 0.8 };
            pt(400.0 + (p.x - 400.0) * k, 300.0 + (p.y - 300.0) * k)
        }
        _ => p,
    }
}

fn put(g: &mut [u8], a: Pt, b: Pt, r: f64) {
    let n = (b.x - a.x).hypot(b.y - a.y).ceil().max(1.0) as usize;
    for i in 0..=n {
        let t = i as f64 / n as f64;
        let (x, y) = (a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        let k = r.ceil() as i64;
        for dy in -k..=k {
            for dx in -k..=k {
                let (u, v) = (x as i64 + dx, y as i64 + dy);
                if ((dx * dx + dy * dy) as f64).sqrt() <= r
                    && (0..W as i64).contains(&u)
                    && (0..H as i64).contains(&v)
                {
                    g[v as usize * W + u as usize] = 25;
                }
            }
        }
    }
}

fn stroke(p: &[Pt], thin: bool) -> Stroke {
    let n = p.len().max(2) as f32;
    Stroke {
        brush_id: "pen".into(),
        eraser: false,
        points: p
            .iter()
            .enumerate()
            .map(|(i, p)| StrokePoint {
                x: p.x as f32,
                y: p.y as f32,
                pressure: if thin { 1.0 - 0.95 * i as f32 / n } else { 0.6 },
                t: i as f64 * 8.0,
            })
            .collect(),
    }
}

/// `l` with a point every few px.
fn fine(l: &[Pt]) -> Vec<Pt> {
    let mut out = Vec::new();
    for w in l.windows(2) {
        let n = ((w[1].x - w[0].x).hypot(w[1].y - w[0].y) / 5.0)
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

fn drawing(answer: &[u8], t: &Target, how: How) -> (Vec<u8>, Vec<Stroke>) {
    let mut g = vec![255u8; W * H];
    let free = |g: &mut Vec<u8>, p: &[Pt]| {
        for w in p.windows(2) {
            put(g, w[0], w[1], 2.0);
        }
        vec![stroke(p, false)]
    };
    match how {
        How::Line => {
            let p = fine(&[pt(90.0, 520.0), pt(700.0, 90.0)]);
            let s = free(&mut g, &p);
            return (g, s);
        }
        How::Scribble => {
            let p: Vec<Pt> = (0..1400)
                .map(|i| {
                    let a = i as f64 * 0.11;
                    pt(
                        400.0 + 270.0 * (a * 1.31).sin(),
                        300.0 + 210.0 * (a * 1.73).cos(),
                    )
                })
                .collect();
            let s = free(&mut g, &p);
            return (g, s);
        }
        How::Black => {
            return (
                vec![20; W * H],
                vec![stroke(&[pt(10.0, 10.0), pt(700.0, 500.0)], false)],
            );
        }
        _ => {}
    }
    let keep = |p: Pt| how != How::Half || p.x < 400.0;
    for y in 0..H {
        for x in 0..W {
            let p = pt(x as f64, y as f64);
            let q = moved(how, p, true);
            let (u, v) = (q.x.round(), q.y.round());
            if keep(p) && u >= 0.0 && v >= 0.0 && (u as usize) < W && (v as usize) < H {
                g[y * W + x] = answer[v as usize * W + u as usize];
            }
        }
    }
    if how == How::Pencil {
        let mut n = 7u32;
        for v in g.iter_mut().filter(|v| **v < 250) {
            n ^= n << 13;
            n ^= n >> 17;
            n ^= n << 5;
            *v = if n % 100 < 45 {
                255
            } else {
                (*v / 2).saturating_add(100)
            };
        }
    }
    let mut strokes: Vec<Stroke> = edges::lines_of(&t.answer)
        .iter()
        .map(|l| {
            let p: Vec<Pt> = fine(l)
                .into_iter()
                .map(|p| moved(how, p, false))
                .filter(|p| keep(*p))
                .collect();
            stroke(&p, t.taper.is_some())
        })
        .filter(|s| s.points.len() > 1)
        .collect();
    if strokes.is_empty() {
        strokes.push(stroke(&[pt(200.0, 200.0), pt(300.0, 220.0)], false));
    }
    (g, strokes)
}

fn row(d: &Drill) -> Option<Vec<f64>> {
    let mut sums = vec![0.0; ALL.len()];
    for seed in 0..SEEDS {
        let t = drills::target(&d.id, 1000 + seed * 7919, W as f64, H as f64)?;
        let answer = render::gray(&t.answer, W as u32, H as u32)?;
        for (i, (_, how)) in ALL.iter().enumerate() {
            let (g, s) = drawing(&answer, &t, *how);
            sums[i] += score::grade_round(d, W, H, &g, &answer, &s, &t).score;
        }
    }
    Some(sums.iter().map(|s| s / SEEDS as f64).collect())
}

/// What's unfair in a row, in words.
fn wrong(d: &Drill, r: &[f64]) -> Vec<String> {
    let mut out = Vec::new();
    if d.blind || d.creative {
        return out;
    }
    let mut say = |bad: bool, text: String| {
        if bad {
            out.push(text);
        }
    };
    say(r[0] < 9.5, format!("a perfect one gets {:.1}", r[0]));
    say(
        d.kind != "values" && r[11] < r[0] - 1.0,
        format!("a perfect one in pencil {:.1}", r[11]),
    );
    say(r[1] < 7.5, format!("a good one only {:.1}", r[1]));
    say(r[3] > 7.0, format!("a poor one {:.1}", r[3]));
    say(r[4] > 4.5, format!("a bad one {:.1}", r[4]));
    say(r[7] > 7.0, format!("half of it {:.1}", r[7]));
    let junk = r[8].max(r[9]).max(r[10]);
    say(junk > 3.0, format!("junk gets {junk:.1}"));
    for i in 1..5 {
        say(
            r[i] > r[i - 1] + 0.3,
            format!("{} beats {}", ALL[i].0, ALL[i - 1].0),
        );
    }
    say(
        r[1] - r[4] < 3.0,
        format!("good and bad only {:.1} apart", r[1] - r[4]),
    );
    out
}

fn main() {
    let list = drills::drills();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let rows = std::sync::Mutex::new(vec![None; list.len()]);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(d) = list.get(i) else { return };
                    let r = row(d);
                    rows.lock().unwrap()[i] = r;
                }
            });
        }
    });
    let rows = rows.into_inner().unwrap();
    println!("| drill | kind | {} |", ALL.map(|a| a.0).join(" | "));
    println!("|{}", "---|".repeat(ALL.len() + 2));
    let mut unfair = Vec::new();
    for (d, r) in list.iter().zip(&rows) {
        let Some(r) = r else {
            println!("| {} | {} | (no target of its own) |", d.id, d.kind);
            continue;
        };
        let n: Vec<String> = r.iter().map(|v| format!("{v:.1}")).collect();
        println!("| {} | {} | {} |", d.id, d.kind, n.join(" | "));
        let w = wrong(d, r);
        if !w.is_empty() {
            unfair.push(format!("- **{}** ({}): {}", d.id, d.kind, w.join("; ")));
        }
    }
    println!(
        "\n{} of {} drills unfair\n",
        unfair.len(),
        rows.iter().flatten().count()
    );
    println!("{}", unfair.join("\n"));
    compare(list);
}

/// The drills the grader alone scores, beside [`drills::recall`]'s 0–100 for the same
/// drawings; and what strokes (or none) change.
fn compare(list: &[Drill]) {
    println!("\nThe picture scorer (recall), on the same drawings\n");
    println!("| drill | {} |", ALL.map(|a| a.0).join(" | "));
    println!("|{}", "---|".repeat(ALL.len() + 1));
    for d in list {
        if !["shapes", "figure", "reference"].contains(&d.kind.as_str()) {
            continue;
        }
        let mut sums = [0.0; ALL.len()];
        let mut n = 0.0;
        for seed in 0..SEEDS {
            let Some(t) = drills::target(&d.id, 1000 + seed * 7919, W as f64, H as f64) else {
                continue;
            };
            let lines = edges::lines_of(&t.answer);
            let Some(answer) = render::gray(&t.answer, W as u32, H as u32) else {
                continue;
            };
            if lines.is_empty() {
                continue;
            }
            n += 1.0;
            for (i, (_, how)) in ALL.iter().enumerate() {
                let (g, _) = drawing(&answer, &t, *how);
                sums[i] += drills::recall::recall(&g, W, H, &lines).score;
            }
        }
        if n > 0.0 {
            let r: Vec<String> = sums.iter().map(|s| format!("{:.0}", s / n)).collect();
            println!("| {} | {} |", d.id, r.join(" | "));
        } else {
            println!("| {} | (filled shapes: no lines) |", d.id);
        }
    }
    println!("\nPerfect copies with other strokes\n");
    for id in ["negative-space-shapes", "line-weight-pressure"] {
        let (Some(d), Some(t)) = (
            drills::drill(id),
            drills::target(id, 1000, W as f64, H as f64),
        ) else {
            continue;
        };
        let answer = render::gray(&t.answer, W as u32, H as u32).unwrap();
        let none = score::grade_round(d, W, H, &answer, &answer, &[], &t);
        let ideal = t.taper.map(|(a, b)| stroke(&fine(&[a, b]), true));
        let one = ideal.map(|s| score::grade_round(d, W, H, &answer, &answer, &[s], &t));
        println!(
            "- {id}: no strokes {:.1} (grader {:.1}); an ideal stroke {:?}; measured {:?}",
            none.score,
            none.grader_score,
            one.as_ref().map(|r| (r.score, r.grader_score)),
            none.grade.map(|g| {
                g.measurements
                    .into_iter()
                    .filter(|m| {
                        [
                            "placement",
                            "outline",
                            "silhouette",
                            "grid",
                            "tone",
                            "ssim",
                            "relevance",
                        ]
                        .contains(&m.name.as_str())
                    })
                    .map(|m| (m.name, (m.value * 100.0).round() / 100.0))
                    .collect::<Vec<_>>()
            })
        );
    }
}
