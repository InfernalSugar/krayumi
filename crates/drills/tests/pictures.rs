//! Drawings of real pictures are scored by the drills' measure (`score::grade_picture`): good
//! copies high wherever on the page they are, rough ones lower, and what isn't the picture
//! next to nothing. (The grader's own made-up pictures; real photos: `tools/calibrate`.)
#![allow(clippy::unwrap_used, dead_code)]

#[path = "../../grader/tests/common/mod.rs"]
mod common;

use common::fixtures::*;
use drills::score::grade_picture;
use grader::{GradeOptions, Mode};

#[test]
fn copies_score_by_how_good_they_are_and_other_things_next_to_nothing() {
    let cases = cases();
    let rows: Vec<(String, Group, Mode, f32)> = std::thread::scope(|s| {
        let all: Vec<_> = cases
            .iter()
            .map(|c| {
                s.spawn(move || {
                    let mut out = Vec::new();
                    for d in &c.drawings {
                        for mode in [Mode::Finished, Mode::Sketch] {
                            let o = GradeOptions {
                                mode,
                                strokes: d.strokes(),
                                ..Default::default()
                            };
                            let r = grade_picture(&d.render(), &c.reference, &o).unwrap();
                            let name = format!("{} · {}", c.name, d.name);
                            out.push((name, d.group, mode, r.grade.score));
                        }
                    }
                    out
                })
            })
            .collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    let mut wrong = Vec::new();
    for (name, group, mode, score) in &rows {
        println!("{name} ({mode:?}, {group:?}): {score:.1}");
        let fair = match group {
            Group::Good => *score >= 8.0,
            Group::Rough => *score >= 2.5,
            // (known: a scribble that keeps to a figure's own outline has that much right)
            Group::Unrelated if name.contains("in silhouette") => *score <= 4.5,
            Group::Unrelated => *score <= 3.0,
        };
        if !fair {
            wrong.push(format!("{name} ({mode:?}, {group:?}): {score:.1}"));
        }
    }
    let mean = |g: Group| {
        let v: Vec<f32> = rows.iter().filter(|r| r.1 == g).map(|r| r.3).collect();
        v.iter().sum::<f32>() / v.len() as f32
    };
    println!(
        "{:.1} {:.1} {:.1}",
        mean(Group::Good),
        mean(Group::Rough),
        mean(Group::Unrelated)
    );
    assert!(mean(Group::Good) > mean(Group::Rough) + 0.8);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
