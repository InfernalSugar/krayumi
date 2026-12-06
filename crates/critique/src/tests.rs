//! The labelled test set: for each check, drawings with its problem (it must speak) and
//! clean ones (it must stay quiet). The drawings are made here, so the set is exact.

use super::*;

const W: f32 = 800.0;
const H: f32 = 600.0;

fn line(a: (f32, f32), b: (f32, f32), width: f32) -> Stroke {
    let n = ((b.0 - a.0).hypot(b.1 - a.1) / 2.0).ceil().max(1.0) as usize;
    Stroke {
        pts: (0..=n)
            .map(|i| {
                let t = i as f32 / n as f32;
                (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, 0.8)
            })
            .collect(),
        width,
    }
}

fn circle(c: (f32, f32), r: f32, width: f32) -> Stroke {
    Stroke {
        pts: (0..=120)
            .map(|i| {
                let a = i as f32 / 120.0 * std::f32::consts::TAU;
                (c.0 + r * a.cos(), c.1 + r * a.sin(), 0.8)
            })
            .collect(),
        width,
    }
}

fn input(strokes: Vec<Stroke>) -> Input {
    Input {
        doc_w: W,
        doc_h: H,
        strokes,
        ..Input::default()
    }
}

fn ids(r: &Report) -> Vec<&'static str> {
    r.fixes.iter().map(|f| f.check).collect()
}

/// A picture filled by `f(x, y) -> [r, g, b]` (0–1).
fn picture(w: u32, h: u32, f: impl Fn(f32, f32) -> [f32; 3]) -> Input {
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let c = f(x as f32 / w as f32, y as f32 / h as f32);
            let i = ((y * w + x) * 4) as usize;
            for k in 0..3 {
                rgba[i + k] = (c[k].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            rgba[i + 3] = 255;
        }
    }
    Input {
        doc_w: w as f32,
        doc_h: h as f32,
        w,
        h,
        rgba,
        ..Input::default()
    }
}

// ---- tangents ----

#[test]
fn two_circles_that_kiss_are_a_tangent() {
    // radius 100 each, centres 204 apart, 4 px lines: 4 px between their edges
    let r = check(&input(vec![
        circle((250.0, 300.0), 100.0, 4.0),
        circle((454.0, 300.0), 100.0, 4.0),
    ]));
    let f = r
        .fixes
        .iter()
        .find(|f| f.check == "tangents")
        .expect("found");
    assert_eq!(f.marks.len(), 1);
    assert!((f.marks[0].x - 352.0 / W).abs() < 0.02, "{:?}", f.marks[0]);
}

#[test]
fn overlapping_or_apart_circles_are_not_tangents() {
    for gap in [-60.0, 40.0] {
        let r = check(&input(vec![
            circle((250.0, 300.0), 100.0, 4.0),
            circle((450.0 + gap, 300.0), 100.0, 4.0),
        ]));
        assert!(!ids(&r).contains(&"tangents"), "gap {gap}: {:?}", ids(&r));
    }
}

#[test]
fn a_corner_or_a_t_junction_is_not_a_tangent() {
    let r = check(&input(vec![
        line((100.0, 100.0), (400.0, 100.0), 4.0),
        line((400.0, 100.0), (400.0, 400.0), 4.0),
        // a T: this one ends on the first line
        line((250.0, 101.0), (250.0, 300.0), 4.0),
    ]));
    assert!(!ids(&r).contains(&"tangents"), "{:?}", ids(&r));
}

// ---- wobble ----

fn wavy(y: f32, amp: f32, period: f32) -> Stroke {
    Stroke {
        pts: (0..=300)
            .map(|i| {
                let x = 100.0 + i as f32 * 2.0;
                (x, y + amp * (x / period * std::f32::consts::TAU).sin(), 0.8)
            })
            .collect(),
        width: 4.0,
    }
}

#[test]
fn shaky_lines_are_wobbly() {
    // a small, fast tremble on each line
    let strokes: Vec<Stroke> = (0..6)
        .map(|i| wavy(80.0 + i as f32 * 80.0, 1.6, 14.0))
        .collect();
    let r = check(&input(strokes));
    assert!(ids(&r).contains(&"wobble"), "{:?}", ids(&r));
}

#[test]
fn smooth_lines_and_slow_waves_are_not() {
    let mut strokes: Vec<Stroke> = (0..3)
        .map(|i| {
            line(
                (100.0, 80.0 + i as f32 * 80.0),
                (700.0, 120.0 + i as f32 * 80.0),
                4.0,
            )
        })
        .collect();
    // a deliberate wave: large and slow
    strokes.extend((0..3).map(|i| wavy(330.0 + i as f32 * 80.0, 30.0, 300.0)));
    let r = check(&input(strokes));
    assert!(!ids(&r).contains(&"wobble"), "{:?}", ids(&r));
    assert!(r.praise.iter().any(|p| p.contains("Confident")));
}

// ---- feathering ----

#[test]
fn a_line_drawn_in_many_short_overlapping_strokes_is_feathered() {
    let mut strokes = Vec::new();
    // two "lines", each made of short strokes that overlap by half
    for row in [200.0, 400.0] {
        let mut x = 100.0;
        while x < 600.0 {
            strokes.push(line((x, row), (x + 30.0, row + 1.0), 3.0));
            x += 14.0;
        }
    }
    let r = check(&input(strokes));
    assert!(ids(&r).contains(&"feathering"), "{:?}", ids(&r));
}

#[test]
fn hatching_and_long_lines_are_not_feathered() {
    let mut strokes = Vec::new();
    // hatching: short parallel strokes side by side, not along each other
    for i in 0..30 {
        let x = 100.0 + i as f32 * 12.0;
        strokes.push(line((x, 300.0), (x + 8.0, 330.0), 2.0));
    }
    strokes.push(line((100.0, 100.0), (700.0, 120.0), 4.0));
    let r = check(&input(strokes));
    assert!(!ids(&r).contains(&"feathering"), "{:?}", ids(&r));
}

// ---- values ----

#[test]
fn a_muddy_painting_fails_the_squint_test() {
    // everything mid-grey, a little noise
    let i = picture(400, 300, |x, y| {
        let v = 0.45 + 0.08 * ((x * 17.0).sin() * (y * 13.0).cos());
        [v, v, v]
    });
    let r = check(&i);
    assert!(ids(&r).contains(&"values"), "{:?}", ids(&r));
}

#[test]
fn clear_lights_and_darks_pass_it() {
    let i = picture(400, 300, |x, y| {
        let v = if (x - 0.5).hypot(y - 0.5) < 0.2 {
            0.08
        } else if y > 0.6 {
            0.45
        } else {
            0.92
        };
        [v, v * 0.95, v * 0.9]
    });
    let r = check(&i);
    assert!(!ids(&r).contains(&"values"), "{:?}", ids(&r));
    assert!(r.praise.iter().any(|p| p.contains("values")));
}

#[test]
fn a_line_sketch_on_white_isnt_judged_for_values() {
    let i = picture(400, 300, |x, _| {
        if (x - 0.5).abs() < 0.004 {
            [0.0; 3]
        } else {
            [1.0; 3]
        }
    });
    assert!(!ids(&check(&i)).contains(&"values"));
}

// ---- the eye pulled to the edge ----

#[test]
fn a_hard_contrast_in_the_corner_pulls_the_eye_off() {
    let i = picture(400, 400, |x, y| {
        if x > 0.94 && y < 0.06 {
            if (x * 200.0) as i32 % 2 == 0 {
                [0.0; 3]
            } else {
                [1.0; 3]
            }
        } else {
            let v = 0.55 + 0.1 * (x - 0.5);
            [v, v, v]
        }
    });
    let r = check(&i);
    let f = r.fixes.iter().find(|f| f.check == "edge").expect("found");
    assert!(f.marks[0].x > 0.9 && f.marks[0].y < 0.1, "{:?}", f.marks[0]);
}

#[test]
fn a_subject_in_the_middle_keeps_the_eye_in() {
    let i = picture(400, 400, |x, y| {
        if (x - 0.5).hypot(y - 0.5) < 0.12 {
            if (x * 200.0) as i32 % 2 == 0 {
                [0.0; 3]
            } else {
                [1.0; 3]
            }
        } else {
            [0.6; 3]
        }
    });
    assert!(!ids(&check(&i)).contains(&"edge"));
}

// ---- perspective ----

#[test]
fn lines_that_miss_the_vanishing_point_are_found() {
    let vp = (400.0, 250.0);
    let mut i = input(vec![
        // toward the point
        line((100.0, 500.0), (300.0, 333.3), 3.0),
        line((700.0, 500.0), (500.0, 333.3), 3.0),
        // off by a lot (rising away from the point)
        line((100.0, 100.0), (300.0, 40.0), 3.0),
    ]);
    i.vanishing = vec![vp];
    let r = check(&i);
    let f = r
        .fixes
        .iter()
        .find(|f| f.check == "perspective")
        .expect("found");
    assert!(f.tip.starts_with("1 of 3"), "{}", f.tip);
}

#[test]
fn lines_on_the_vanishing_points_pass() {
    let mut i = input(vec![
        line((100.0, 500.0), (300.0, 333.3), 3.0),
        line((700.0, 500.0), (500.0, 333.3), 3.0),
        line((100.0, 50.0), (300.0, 183.3), 3.0),
        // level and upright lines aren't judged
        line((100.0, 550.0), (700.0, 550.0), 3.0),
    ]);
    i.vanishing = vec![(400.0, 250.0)];
    let r = check(&i);
    assert!(!ids(&r).contains(&"perspective"), "{:?}", r.fixes);
    assert!(r.praise.iter().any(|p| p.contains("perspective")));
}

#[test]
fn no_perspective_guide_no_perspective_check() {
    let r = check(&input(vec![line((100.0, 100.0), (300.0, 200.0), 3.0)]));
    assert!(!ids(&r).contains(&"perspective"));
}

// ---- gamut ----

#[test]
fn colours_outside_the_gamut_mask_are_found() {
    // a warm mask: reds to yellows
    let mut i = picture(300, 200, |x, _| {
        if x < 0.7 {
            [0.9, 0.4, 0.1]
        } else {
            [0.1, 0.3, 0.9]
        }
    });
    i.gamut = Some(std::sync::Arc::new(|h: f32, _s: f32| {
        !(90.0..=330.0).contains(&h)
    }));
    let r = check(&i);
    let f = r.fixes.iter().find(|f| f.check == "gamut").expect("found");
    assert!(f.marks[0].x > 0.7, "{:?}", f.marks[0]);
    i.rgba
        .chunks_mut(4)
        .for_each(|p| p.copy_from_slice(&[230, 100, 25, 255]));
    assert!(!ids(&check(&i)).contains(&"gamut"));
}

// ---- the whole ----

#[test]
fn checks_can_be_switched_off_and_fixes_are_ranked() {
    let mut i = input(vec![
        circle((250.0, 300.0), 100.0, 4.0),
        circle((454.0, 300.0), 100.0, 4.0),
    ]);
    i.vanishing = vec![(400.0, -2000.0)];
    let r = check(&i);
    assert!(r.fixes.windows(2).all(|w| w[0].weight >= w[1].weight));
    i.off = vec!["tangents".into()];
    assert!(!ids(&check(&i)).contains(&"tangents"));
}

#[test]
fn a_clean_drawing_gets_no_fixes() {
    let mut strokes: Vec<Stroke> = (0..5)
        .map(|k| {
            line(
                (100.0, 80.0 + k as f32 * 90.0),
                (700.0, 100.0 + k as f32 * 90.0),
                4.0,
            )
        })
        .collect();
    strokes.push(circle((400.0, 300.0), 60.0, 4.0));
    let r = check(&input(strokes));
    assert!(r.fixes.is_empty(), "{:?}", r.fixes);
}

/// The issue's bar: a full check of a 4K picture takes under two seconds.
#[test]
fn a_4k_picture_checks_in_under_two_seconds() {
    let mut i = picture(3840, 2160, |x, y| {
        let v = 0.5 + 0.4 * ((x * 30.0).sin() * (y * 20.0).cos());
        [v, v * 0.9, v * 0.8]
    });
    i.doc_w = 3840.0;
    i.doc_h = 2160.0;
    i.strokes = (0..400)
        .map(|k| {
            let x = (k as f32 * 97.0) % 3600.0;
            let y = (k as f32 * 53.0) % 2000.0;
            line((x, y), (x + 150.0, y + 60.0), 4.0)
        })
        .collect();
    i.vanishing = vec![(1900.0, 900.0)];
    let r = check(&i);
    let bar = if cfg!(debug_assertions) {
        20_000.0
    } else {
        2_000.0
    };
    assert!(r.ms < bar, "{} ms", r.ms);
    eprintln!("4K check: {:.0} ms", r.ms);
}

#[test]
fn close_parallel_lines_are_not_tangents() {
    let strokes = (0..20)
        .map(|k| {
            line(
                (100.0, 100.0 + k as f32 * 5.0),
                (700.0, 100.0 + k as f32 * 5.0),
                2.0,
            )
        })
        .collect();
    let r = check(&input(strokes));
    assert!(!ids(&r).contains(&"tangents"), "{:?}", r.fixes);
}

/// Thousands of strokes (a busy drawing) and tens of thousands of dabs stay quick.
#[test]
fn many_strokes_check_quickly() {
    let mut strokes: Vec<Stroke> = (0..3000)
        .map(|k| {
            let x = (k as f32 * 37.0) % 1900.0;
            let y = (k as f32 * 53.0) % 1900.0;
            line((x, y), (x + 60.0, y + 25.0), 3.0)
        })
        .collect();
    strokes.extend((0..30_000).map(|k| {
        let x = (k as f32 * 7.3) % 1990.0;
        let y = (k as f32 * 11.7) % 1990.0;
        line((x, y), (x + 6.0, y + 2.0), 2.0)
    }));
    let mut i = input(strokes);
    i.doc_w = 2000.0;
    i.doc_h = 2000.0;
    let r = check(&i);
    let bar = if cfg!(debug_assertions) {
        60_000.0
    } else {
        3_000.0
    };
    assert!(r.ms < bar, "{} ms", r.ms);
    eprintln!("many strokes: {:.0} ms", r.ms);
}
