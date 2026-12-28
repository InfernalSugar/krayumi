//! Squares, boxes, circles and curves are scored on how their lines came out, and fills on
//! what's on the paper (needs `render`, to draw the pictures).
#![cfg(feature = "render")]

use drills::edges::{lines_of, measure};
use drills::score::grade_round;
use drills::svg::{Pt, pt};

const W: usize = 800;
const H: usize = 600;

fn grey(body: &str) -> Vec<u8> {
    let svg = drills::svg::svg_doc(W as f64, H as f64, body, true);
    drills::render::gray(&svg, W as u32, H as u32).unwrap()
}

/// `lines` drawn by a hand that shakes by `shake` px, leans off by up to `lean` px and stops
/// or overshoots by `miss` px.
fn by_hand(lines: &[Vec<Pt>], shake: f64, lean: f64, miss: f64) -> Vec<u8> {
    let mut body = String::new();
    for (k, l) in lines.iter().enumerate() {
        let len: f64 = l
            .windows(2)
            .map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y))
            .sum();
        let n = (len / 6.0) as usize + 1;
        let mut pts: Vec<Pt> = Vec::new();
        for i in 0..=n {
            let t = i as f64 / n as f64 * (l.len() - 1) as f64;
            let j = (t as usize).min(l.len() - 2);
            let u = t - j as f64;
            let (a, b) = (l[j], l[j + 1]);
            let d = (b.x - a.x).hypot(b.y - a.y).max(1e-9);
            let nrm = pt(-(b.y - a.y) / d, (b.x - a.x) / d);
            let s = i as f64 / n as f64;
            let off = shake * ((s * len / 9.0 + k as f64).sin() + 0.6 * (s * len / 23.0).cos())
                + lean * s * if k % 2 == 0 { 1.0 } else { -1.0 };
            pts.push(pt(
                a.x + (b.x - a.x) * u + nrm.x * off,
                a.y + (b.y - a.y) * u + nrm.y * off,
            ));
        }
        let cut = (miss / 6.0) as usize;
        let pts = &pts[cut.min(pts.len() / 3)..];
        body += &format!(
            r##"<path d="{}" fill="none" stroke="#161619" stroke-width="3"/>"##,
            drills::svg::open_path(pts)
        );
    }
    grey(&body)
}

fn score(id: &str, seed: u32, drawing: &[u8]) -> f64 {
    let d = drills::drill(id).unwrap();
    let t = drills::target(id, seed, W as f64, H as f64).unwrap();
    let answer = drills::render::gray(&t.answer, W as u32, H as u32).unwrap();
    grade_round(d, W, H, drawing, &answer, &[], &t).score
}

#[test]
fn clean_lines_score_high_shaky_ones_low() {
    let mut seen = Vec::new();
    for id in [
        "warm-squares-angles",
        "warm-circles",
        "warm-flow-curves",
        "two-point-boxes",
        "ellipse-pages",
    ] {
        for seed in [3, 11, 42, 77, 105] {
            let t = drills::target(id, seed, W as f64, H as f64).unwrap();
            let lines = lines_of(&t.answer);
            let of = |shake, lean, miss| score(id, seed, &by_hand(&lines, shake, lean, miss));
            let (perfect, good, shaky, bad) = (
                of(0.0, 0.0, 0.0),
                of(0.4, 2.0, 0.0),
                of(2.0, 7.0, 6.0),
                of(4.0, 16.0, 14.0),
            );
            println!("{id} {seed}: perfect {perfect} good {good} shaky {shaky} bad {bad}");
            seen.push((format!("{id} {seed}"), perfect, good, shaky, bad));
        }
    }
    for (what, perfect, good, shaky, bad) in seen {
        assert!(perfect >= 9.3, "{what}: perfect {perfect}");
        assert!(good >= 6.5 && good <= perfect, "{what}: good {good}");
        // (by eye, with nothing marked to aim for: a little kinder)
        let kind = if what.starts_with("ellipse") {
            1.6
        } else {
            0.0
        };
        assert!((2.0..=6.5 + kind).contains(&shaky), "{what}: shaky {shaky}");
        assert!(bad <= 4.5 + kind && bad < shaky, "{what}: bad {bad}");
    }
}

/// A real one: bowed and leaning edges, open corners, one over the end. It
/// got 9.1.
#[test]
fn the_shaky_box_that_got_nine() {
    // (as on the screen, at 200%: the corners it was drawn to, and what was drawn)
    let c = |x: f64, y: f64| pt(x / 2.0 - 40.0, y / 2.0 - 60.0);
    let (ft, lt, rt) = (c(786., 432.), c(461., 599.), c(1088., 604.));
    let (lb, rb, back, fb) = (c(461., 873.), c(1088., 875.), c(786., 811.), c(771., 910.));
    let lines: Vec<Vec<Pt>> = [
        (ft, lt),
        (ft, rt),
        (lt, lb),
        (rt, rb),
        (ft, back),
        (back, lb),
        (back, rb),
        (lb, fb),
        (rb, fb),
    ]
    .map(|(a, b)| vec![a, b])
    .to_vec();
    let drawn: [&[(f64, f64)]; 9] = [
        &[
            (892., 400.),
            (780., 428.),
            (740., 445.),
            (662., 489.),
            (555., 556.),
            (500., 583.),
            (455., 591.),
        ],
        &[
            (778., 424.),
            (868., 440.),
            (910., 471.),
            (935., 486.),
            (990., 528.),
            (1040., 565.),
            (1090., 604.),
        ],
        &[
            (470., 588.),
            (463., 620.),
            (463., 672.),
            (470., 712.),
            (485., 770.),
            (505., 840.),
            (518., 874.),
        ],
        &[
            (1053., 592.),
            (1053., 655.),
            (1062., 700.),
            (1064., 760.),
            (1075., 822.),
            (1102., 880.),
        ],
        &[
            (786., 425.),
            (784., 520.),
            (784., 600.),
            (794., 690.),
            (802., 780.),
            (804., 880.),
            (795., 920.),
        ],
        &[
            (786., 811.),
            (740., 822.),
            (655., 850.),
            (570., 863.),
            (478., 867.),
        ],
        &[
            (786., 813.),
            (850., 840.),
            (900., 853.),
            (975., 863.),
            (1052., 866.),
            (1088., 880.),
        ],
        &[
            (478., 867.),
            (560., 890.),
            (650., 903.),
            (700., 906.),
            (782., 917.),
        ],
        &[
            (733., 929.),
            (808., 925.),
            (870., 915.),
            (960., 906.),
            (1050., 890.),
            (1102., 878.),
        ],
    ];
    let mut body = String::new();
    for l in drawn {
        let p: Vec<Pt> = l.iter().map(|&(x, y)| c(x, y)).collect();
        body += &format!(
            r##"<path d="{}" fill="none" stroke="#161619" stroke-width="2.5"/>"##,
            drills::svg::open_path(&p)
        );
    }
    let m = measure(&grey(&body), W, H, &lines, true).unwrap();
    let s = 1.0 + 9.0 * m.score;
    println!("{s:.1} {m:?}");
    assert!((3.0..=6.5).contains(&s), "{s:.1}: {m:?}");
}

#[test]
fn missing_and_stray_lines_count_against_it() {
    let t = drills::target("warm-squares-angles", 42, W as f64, H as f64).unwrap();
    let lines = lines_of(&t.answer);
    let of = |l: &[Vec<Pt>]| score("warm-squares-angles", 42, &by_hand(l, 0.0, 0.0, 0.0));
    assert!(of(&lines[..lines.len() / 2]) < 6.0, "half of it");
    let mut more = lines.clone();
    for i in 0..6 {
        let y = 20.0 + 9.0 * i as f64;
        more.push(vec![pt(20.0, y), pt(780.0, y)]);
    }
    assert!(of(&more) < of(&lines) - 3.0, "scribbles beside it");
    assert_eq!(score("warm-squares-angles", 42, &grey("")), 1.0, "nothing");
}

/// Light pencil counts as much as black pen; going over every line again costs, one line
/// beside another of the target's doesn't.
#[test]
fn light_pencil_counts_and_searching_for_the_line_costs() {
    for id in ["warm-squares-angles", "two-point-boxes"] {
        let t = drills::target(id, 42, W as f64, H as f64).unwrap();
        let lines = lines_of(&t.answer);
        let once = by_hand(&lines, 0.4, 0.0, 0.0);
        let light: Vec<u8> = once.iter().map(|v| 255 - (255 - v) / 6).collect();
        let l = score(id, 42, &light);
        assert!(l > 8.5, "{id}: {l}");
        let mut again = lines.clone();
        for l in &lines {
            let d = ((l[1].x - l[0].x).hypot(l[1].y - l[0].y)).max(1.0);
            let n = pt(-(l[1].y - l[0].y) / d * 11.0, (l[1].x - l[0].x) / d * 11.0);
            again.push(l.iter().map(|p| pt(p.x + n.x, p.y + n.y)).collect());
        }
        let (one, two) = (
            score(id, 42, &once),
            score(id, 42, &by_hand(&again, 0.4, 0.0, 0.0)),
        );
        println!("{id}: light {l} once {one} twice {two}");
        assert!(two < one - 2.0, "{id}: once {one}, twice {two}");
    }
}

/// The cells filled with the Fill tool: no strokes at all, scored on their greys.
#[test]
fn cells_filled_with_the_fill_tool_are_scored() {
    for seed in [1, 5, 9] {
        let t = drills::target("warm-scribble-values", seed, W as f64, H as f64).unwrap();
        let right = drills::render::gray(&t.answer, W as u32, H as u32).unwrap();
        let of = |d: &[u8]| score("warm-scribble-values", seed, d);
        // near the greys asked for; all four the same black
        let near: Vec<u8> = right
            .iter()
            .map(|v| if *v > 250 { 255 } else { v.saturating_sub(12) })
            .collect();
        let black: Vec<u8> = right
            .iter()
            .map(|v| if *v > 250 { 255 } else { 22 })
            .collect();
        println!(
            "fill {seed}: right {} near {} black {}",
            of(&right),
            of(&near),
            of(&black)
        );
        assert!(of(&right) >= 9.0 && of(&near) >= 7.0);
        assert!(
            of(&black) < of(&near) - 1.5,
            "one flat black isn't four steps"
        );
    }
}
