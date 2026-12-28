//! The scores are fair: every drill, drawn by a hand as good as is known (`hand`), with the
//! drill's own brush. The same mistake costs about the same in all of them; a better drawing
//! never gets less than a worse one; and what isn't the drawing gets next to nothing.
//!
//! Change how anything's scored and this says what it did (all of it, as a table:
//! `examples/score_audit.rs`).
#![cfg(feature = "render")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod hand;

use drills::Drill;
use hand::{How, each, scored};

/// Not scored on where its lines are.
fn free(d: &Drill) -> bool {
    d.blind || d.creative
}

/// In a fast build, more rounds; in a slow one, one.
const ROUNDS: u32 = if cfg!(debug_assertions) { 1 } else { 3 };

#[test]
fn the_same_mistake_costs_the_same_in_every_drill() {
    // (px off, the least and the most a drill may give for it)
    const LEVELS: [(f64, f64, f64); 5] = [
        (1.0, 9.0, 10.0),
        (4.0, 6.9, 9.6),
        (8.0, 5.0, 8.7),
        (16.0, 3.0, 7.0),
        (32.0, 1.3, 5.7),
    ];
    let rows = each(|d| LEVELS.map(|(px, ..)| scored(d, How::Hand(px), ROUNDS)));
    let mut wrong = Vec::new();
    for (d, r) in rows {
        if free(d) {
            continue;
        }
        // (thirty seconds of movement: looser, on purpose)
        let looser = if d.id == "gesture-30-second" {
            1.4
        } else {
            0.0
        };
        // (hatching's asked for as even as the sample, not line for line: close patches show a
        // miss sooner, open ones later)
        let hatching = d.id.contains("hatching");
        // (one round alone may be a lucky or an unlucky one)
        let give = if hatching { 0.6 } else { 0.0 } + if ROUNDS == 1 { 0.9 } else { 0.0 };
        for ((px, least, most), v) in LEVELS.iter().zip(r) {
            if !(*least - give..=most + looser + give).contains(&v) {
                wrong.push(format!("{} {px} px off: {v:.1}", d.id));
            }
        }
        let far = if hatching { 3 } else { 5 };
        for w in r[..far].windows(2) {
            if w[1] > w[0] - if hatching || ROUNDS == 1 { 0.0 } else { 0.2 } {
                wrong.push(format!("{}: worse isn't less: {r:.1?}", d.id));
                break;
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_answer_itself_gets_ten_and_junk_next_to_nothing() {
    let rows = each(|d| {
        [How::Answer, How::Line, How::Scribble, How::Black].map(|how| scored(d, how, ROUNDS))
    });
    let mut wrong = Vec::new();
    for (d, [answer, line, scribble, black]) in rows {
        if black > 1.0 {
            wrong.push(format!("{}: all black gets {black:.1}", d.id));
        }
        if d.blind {
            continue;
        }
        if answer < 9.7 {
            wrong.push(format!("{}: the answer gets {answer:.1}", d.id));
        }
        // (one line at some angle may happen to be the angle asked for)
        if line > 3.0 && d.id != "angle-matching" {
            wrong.push(format!("{}: one line gets {line:.1}", d.id));
        }
        if scribble > 3.0 {
            wrong.push(format!("{}: a scribble gets {scribble:.1}", d.id));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn where_it_is_counts_only_when_the_canvas_says_where() {
    let rows = each(|d| {
        let t = drills::target(&d.id, 1000, 800.0, 600.0).unwrap();
        let by_eye = drills::score::rules(d, &t).by_eye || t.angle.is_some();
        (
            by_eye,
            [How::Hand(2.0), How::Moved, How::Small, How::Missing].map(|h| scored(d, h, ROUNDS)),
        )
    });
    let mut wrong = Vec::new();
    for (d, (by_eye, [there, moved, small, missing])) in rows {
        if free(d) {
            continue;
        }
        if by_eye && (moved < there - 0.8 || small < there - 1.0) {
            wrong.push(format!(
                "{}: free, but {there:.1} → {moved:.1}, {small:.1}",
                d.id
            ));
        }
        if !by_eye && moved > 5.0 {
            wrong.push(format!("{}: moved off its marks gets {moved:.1}", d.id));
        }
        if missing > there - 0.4 && t_has_parts(d) {
            wrong.push(format!(
                "{}: parts left out: {there:.1} → {missing:.1}",
                d.id
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// (The angle drill's line may be any length.)
fn t_has_parts(d: &Drill) -> bool {
    d.id != "angle-matching" && d.id != "form-shading-spheres"
}

/// Done's pressed and the score's there: a big canvas's too.
#[test]
fn scoring_takes_no_time_to_speak_of() {
    if cfg!(debug_assertions) {
        return;
    }
    let mut slow = Vec::new();
    for d in drills::drills() {
        let t = drills::target(&d.id, 1000, 800.0, 600.0).unwrap();
        let (g, s) = hand::drawing(d, &t, How::Hand(4.0), 5);
        let a = hand::answer(&t);
        let from = std::time::Instant::now();
        drills::score::grade_round(d, hand::W, hand::H, &g, &a, &s, &t);
        slow.push((from.elapsed().as_millis(), d.id.as_str()));
    }
    slow.sort_unstable();
    let (most, id) = slow[slow.len() - 1];
    println!(
        "median {} ms, slowest {id} {most} ms",
        slow[slow.len() / 2].0
    );
    assert!(most < 900, "{id} takes {most} ms");
}
