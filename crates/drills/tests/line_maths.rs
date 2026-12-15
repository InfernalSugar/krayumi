//! The line drills' maths (#626): the website's own tests (`drills.test.ts`, moved here when
//! the website started scoring through this crate), so they stay covered in one place.

use drills::Target;
use drills::score::*;
use drills::svg::Pt;
use grader::{Stroke, StrokePoint};

fn line(a: (f64, f64), b: (f64, f64), k: usize) -> Vec<(f64, f64)> {
    (0..=k)
        .map(|i| {
            let t = i as f64 / k as f64;
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        })
        .collect()
}

fn straight(a: (f64, f64), b: (f64, f64)) -> Vec<(f64, f64)> {
    line(a, b, 40)
}

fn wobbly(a: (f64, f64), b: (f64, f64), amp: f64) -> Vec<(f64, f64)> {
    straight(a, b)
        .into_iter()
        .enumerate()
        .map(|(i, (x, y))| (x, y + (i as f64 / 3.0).sin() * amp))
        .collect()
}

fn pts(p: &[(f64, f64)]) -> Vec<Pt> {
    p.iter().map(|&(x, y)| Pt { x, y }).collect()
}

fn pressured(p: &[(f64, f64)], pressure: impl Fn(f64) -> f64) -> Stroke {
    let n = (p.len() - 1).max(1) as f64;
    Stroke {
        brush_id: "pen".into(),
        eraser: false,
        points: p
            .iter()
            .enumerate()
            .map(|(i, &(x, y))| StrokePoint {
                x: x as f32,
                y: y as f32,
                pressure: pressure(i as f64 / n) as f32,
                t: i as f64 * 8.0,
            })
            .collect(),
    }
}

fn stroke(p: &[(f64, f64)]) -> Stroke {
    pressured(p, |_| 0.5)
}

fn close(a: f64, b: f64, digits: i32) -> bool {
    (a - b).abs() < 0.5 * 10f64.powi(-digits)
}

const A: Pt = Pt { x: 100.0, y: 300.0 };
const B: Pt = Pt { x: 700.0, y: 300.0 };

fn seg() -> Target {
    Target {
        segment: Some((A, B)),
        ..Default::default()
    }
}

#[test]
fn straightness_a_straight_line_beats_a_wobbly_one() {
    let s = straightness(&pts(&straight((100.0, 300.0), (700.0, 300.0))));
    let w = straightness(&pts(&wobbly((100.0, 300.0), (700.0, 300.0), 18.0)));
    assert!(close(s, 0.0, 5));
    assert!(w > 0.02, "{w}");
}

#[test]
fn endpoint_error_either_direction_and_misses() {
    let (a, b) = (Pt { x: 100.0, y: 100.0 }, Pt { x: 600.0, y: 400.0 });
    let e = |p: Vec<(f64, f64)>| endpoint_error(&pts(&p), a, b);
    assert!(close(e(straight((100.0, 100.0), (600.0, 400.0))), 0.0, 2));
    assert!(close(e(straight((600.0, 400.0), (100.0, 100.0))), 0.0, 2));
    assert!(e(straight((150.0, 100.0), (600.0, 450.0))) > 0.05);
}

#[test]
fn stroke_angle_and_angle_error() {
    assert!(close(
        stroke_angle(&pts(&straight((0.0, 0.0), (100.0, 100.0)))),
        45.0,
        2
    ));
    assert!(close(
        stroke_angle(&pts(&straight((100.0, 100.0), (0.0, 0.0)))),
        45.0,
        2
    ));
    assert!(close(angle_error(5.0, 175.0), 10.0, 2));
    assert!(close(angle_error(30.0, 50.0), 20.0, 2));
}

#[test]
fn ghosted_lines_straight_on_the_dots_beats_wobbly() {
    let good = line_metrics(&[stroke(&straight((100.0, 300.0), (700.0, 300.0)))], &seg()).unwrap();
    let bad = line_metrics(
        &[stroke(&wobbly((100.0, 300.0), (700.0, 300.0), 18.0))],
        &seg(),
    )
    .unwrap();
    assert!(close(good.score, 1.0, 2));
    assert!(bad.score < good.score);
    assert!(round_score(6.0, Some(&good)) > round_score(6.0, Some(&bad)));
}

#[test]
fn angle_matching_the_right_angle_beats_one_20_off() {
    let at = |deg: f64| {
        let r = deg.to_radians();
        stroke(&straight(
            (400.0, 300.0),
            (400.0 + r.cos() * 300.0, 300.0 + r.sin() * 300.0),
        ))
    };
    let t = Target {
        angle: Some(30.0),
        ..Default::default()
    };
    let right = line_metrics(&[at(30.0)], &t).unwrap();
    let off = line_metrics(&[at(50.0)], &t).unwrap();
    assert!(close(right.angle_error.unwrap(), 0.0, 2));
    assert!(close(off.angle_error.unwrap(), 20.0, 2));
    assert!(right.score > off.score + 0.5);
}

#[test]
fn uses_the_longest_stroke_and_ignores_eraser_strokes() {
    let tiny = stroke(&wobbly((300.0, 100.0), (320.0, 120.0), 5.0));
    let mut eraser = stroke(&wobbly((0.0, 0.0), (800.0, 600.0), 18.0));
    eraser.eraser = true;
    let m = line_metrics(
        &[
            tiny,
            stroke(&straight((100.0, 300.0), (700.0, 300.0))),
            eraser,
        ],
        &seg(),
    )
    .unwrap();
    assert!(close(m.score, 1.0, 2));
    assert!(line_metrics(&[], &seg()).is_none());
}

#[test]
fn round_score_stays_in_1_to_10() {
    assert_eq!(round_score(7.34, None), 7.3);
    let m = |straightness: f64, score: f64| LineMetrics {
        straightness,
        endpoint_error: None,
        angle_error: None,
        taper: None,
        score,
    };
    assert_eq!(round_score(10.0, Some(&m(0.0, 1.0))), 10.0);
    assert_eq!(round_score(1.0, Some(&m(1.0, 0.0))), 1.0);
}

fn path() -> Vec<(f64, f64)> {
    straight((100.0, 300.0), (700.0, 300.0))
}

#[test]
fn taper_a_steady_thick_to_thin_stroke_scores_near_1() {
    let m = taper_metrics(&pressured(&path(), |t| 0.9 - 0.8 * t).points, Some(A)).unwrap();
    assert!(m.drop > 0.6, "{m:?}");
    assert!(close(m.steadiness, 1.0, 2));
    assert!(m.score > 0.95);
}

#[test]
fn taper_drawn_backwards_is_oriented_by_the_thick_dot() {
    let back = straight((700.0, 300.0), (100.0, 300.0));
    let m = taper_metrics(&pressured(&back, |t| 0.1 + 0.8 * t).points, Some(A)).unwrap();
    assert!(m.score > 0.95, "{m:?}");
}

#[test]
fn taper_the_wrong_way_or_wavy_scores_low() {
    let wrong = taper_metrics(&pressured(&path(), |t| 0.1 + 0.8 * t).points, Some(A)).unwrap();
    assert!(wrong.drop < 0.0);
    assert!(wrong.score < 0.1);
    let wavy = taper_metrics(
        &pressured(&path(), |t| 0.5 + 0.2 * (t * 20.0).sin()).points,
        Some(A),
    )
    .unwrap();
    assert!(wavy.score < 0.5);
}

#[test]
fn taper_flat_pressure_gives_no_reading() {
    assert!(taper_metrics(&pressured(&path(), |_| 0.5).points, Some(A)).is_none());
}

#[test]
fn line_weight_taper_straightness_and_ends_a_mouse_falls_back() {
    let t = Target {
        taper: Some((A, B)),
        ..Default::default()
    };
    let good = line_metrics(&[pressured(&path(), |t| 0.9 - 0.8 * t)], &t).unwrap();
    let flat = line_metrics(&[pressured(&path(), |_| 0.6)], &t).unwrap();
    let even = line_metrics(
        &[pressured(&path(), |t| if t < 0.5 { 0.6 } else { 0.64 })],
        &t,
    )
    .unwrap();
    let bent = line_metrics(
        &[pressured(
            &wobbly((100.0, 300.0), (700.0, 300.0), 18.0),
            |t| 0.9 - 0.8 * t,
        )],
        &t,
    )
    .unwrap();
    assert!(good.score > 0.95);
    assert!(flat.taper.is_none());
    assert!(close(flat.score, 1.0, 2), "straight and on the dots");
    assert!(even.taper.is_some());
    assert!(even.score < 0.6);
    assert!(bent.score < good.score);
    assert!(round_score(6.0, Some(&good)) > round_score(6.0, Some(&even)));
}
