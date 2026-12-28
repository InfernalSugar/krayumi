//! Are the drills' scores fair? Every drill drawn by a hand as good, or as bad, as is known
//! (`tests/hand`: with the drills' own brushes), and scored: a table (Markdown).
//! `tests/fair.rs` holds the scores to it.
//!
//! ```text
//! cargo run --release -p krayumi-drills --features render --example score_audit [drill]
//! ```

#[path = "../tests/hand/mod.rs"]
mod hand;

use hand::How;

const ALL: [(&str, How); 13] = [
    ("0.5 px", How::Hand(0.5)),
    ("2 px", How::Hand(2.0)),
    ("4 px", How::Hand(4.0)),
    ("8 px", How::Hand(8.0)),
    ("16 px", How::Hand(16.0)),
    ("32 px", How::Hand(32.0)),
    ("moved", How::Moved),
    ("80 %", How::Small),
    ("parts missing", How::Missing),
    ("one line", How::Line),
    ("scribble", How::Scribble),
    ("black", How::Black),
    ("the answer", How::Answer),
];

fn main() {
    let only = std::env::args().nth(1);
    println!("| drill | kind | eye | {} |", ALL.map(|a| a.0).join(" | "));
    println!("|{}", "---|".repeat(ALL.len() + 3));
    let rows = hand::each(|d| {
        (only.as_ref().is_none_or(|o| d.id.contains(o)))
            .then(|| ALL.map(|(_, how)| hand::scored(d, how, 2)))
    });
    for (d, r) in rows {
        let Some(r) = r else { continue };
        let t = drills::target(&d.id, 1000, 800.0, 600.0).unwrap_or_default();
        let r: Vec<String> = r.iter().map(|v| format!("{v:.1}")).collect();
        let eye = if t.guide.is_none() {
            "by eye"
        } else {
            "marked"
        };
        println!("| {} | {} | {eye} | {} |", d.id, d.kind, r.join(" | "));
    }
}
