//! The shot board (S23-T20): every cut of every scene on one board, each with its first
//! frame, its length, how far along it is (storyboard, rough, clean-up, colour, comp,
//! done), a note and who's on it; filtered by status, with the whole film's progress.
//!
//! - **A cut's status, note and assignee are the cut's** ([`cuts::CutData`]): saved in the
//!   project, and shared with everyone drawing together (the timeline carries them), so a
//!   status changed on one board shows on all of them.
//! - **Progress** counts each cut by how far along it is (storyboard 0, done 1, the steps
//!   between evenly), weighted by its length: a long cut that's done counts for more.
//! - **Every edit is one undo step** (they're the timeline's edits).

use std::collections::HashMap;
use std::sync::Arc;

use super::Engine;
use super::board;
use super::frames::cuts;
use crate::state::State;

/// "Shots: status <scene> <cut> <id>", "Shots: note <scene> <cut> <text>", "Shots: who
/// <scene> <cut> <text>", "Shots: filter <id>|all", "Shots: pick <scene> <cut>", "Shots: go
/// <scene> <cut>".
pub const PREFIX: &str = "Shots: ";
pub const OPEN: &str = "Shot board…";
pub const CLOSE: &str = "Shots: close";
/// (spelt out: practice checks look for it)
pub const STATUS: &str = "Shots: status ";

/// The statuses (`ppstudio::SHOT_STATUSES`) as the board names them.
pub const LABELS: [&str; 6] = ["Storyboard", "Rough", "Clean-up", "Colour", "Comp", "Done"];

/// Each status's colour on the board (storyboard grey … done green).
pub const COLOURS: [[f32; 4]; 6] = [
    [0.62, 0.62, 0.66, 1.0],
    [0.95, 0.62, 0.30, 1.0],
    [0.93, 0.80, 0.30, 1.0],
    [0.36, 0.55, 0.95, 1.0],
    [0.62, 0.45, 0.90, 1.0],
    [0.30, 0.72, 0.45, 1.0],
];

/// A card's picture (px).
pub const THUMB: (u32, u32) = (192, 108);

/// Pictures made a frame (the rest follow on the next).
const PICS_A_TICK: usize = 4;

/// A card's picture: what it's of, and its pixels.
pub type Pic = (u64, Arc<Vec<u8>>);

/// The window ([`State::shots`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShotsUi {
    pub open: bool,
    /// only cuts with this status (an index into [`LABELS`]); None: all
    pub filter: Option<usize>,
    /// the cut picked (scene, cut): its note and assignee are edited below the board
    pub picked: Option<(usize, usize)>,
    /// the first row shown (the board scrolls by rows)
    pub row: usize,
    /// the picked cut's note and assignee as typed, not put in yet
    pub note: String,
    pub who: String,
    /// what they were when typing began (a draft that differs was typed in)
    pub note_was: String,
    pub who_was: String,
    pub drafts_of: Option<(usize, usize)>,
    /// each cut's picture and what it's of (its first frame's drawings and camera)
    pub pics: HashMap<(usize, usize), Pic>,
}

impl ShotsUi {
    pub fn close(&mut self) {
        *self = ShotsUi::default();
    }
}

/// One cut, as the board shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub scene: usize,
    pub cut: usize,
    pub scene_name: String,
    pub name: String,
    pub frames: u32,
    /// an index into [`LABELS`]
    pub status: usize,
    pub note: String,
    pub assignee: String,
}

/// A status id's index (an unknown one or none: storyboard).
pub fn status_index(id: Option<&str>) -> usize {
    id.and_then(|t| ppstudio::SHOT_STATUSES.iter().position(|x| *x == t))
        .unwrap_or(0)
}

/// Every cut of every scene, in film order.
pub fn shots(s: &State) -> Vec<Shot> {
    let mut v = Vec::new();
    for (si, sc) in s.cuts.scenes.iter().enumerate() {
        for (ci, c) in sc.cuts.iter().enumerate() {
            v.push(Shot {
                scene: si,
                cut: ci,
                scene_name: sc.name.clone(),
                name: c.name.clone(),
                frames: cuts::len_of(s, si, ci),
                status: status_index(c.status.as_deref()),
                note: c.shot_note.clone(),
                assignee: c.assignee.clone(),
            });
        }
    }
    v
}

/// The film's progress: how many cuts are done, how many at each status, and how far along
/// it is (0–1: each cut's step, weighted by its length).
pub fn progress(shots: &[Shot]) -> (usize, [usize; 6], f32) {
    let mut counts = [0usize; 6];
    let (mut got, mut all) = (0.0f64, 0.0f64);
    for sh in shots {
        counts[sh.status.min(5)] += 1;
        let w = sh.frames.max(1) as f64;
        got += w * sh.status.min(5) as f64 / 5.0;
        all += w;
    }
    let share = if all > 0.0 { (got / all) as f32 } else { 0.0 };
    (counts[5], counts, share)
}

/// The cuts the filter lets through.
pub fn shown(s: &State) -> Vec<Shot> {
    let f = s.shots.filter;
    shots(s)
        .into_iter()
        .filter(|sh| f.is_none_or(|i| sh.status == i))
        .collect()
}

fn sig(s: &State, si: usize, ci: usize) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    cuts::pairs_at(s, (si, ci, 0)).hash(&mut h);
    let c = cuts::camera_of(s, si, ci);
    [c.x, c.y, c.w, c.h].map(f64::to_bits).hash(&mut h);
    h.finish()
}

/// While the window is open: the pictures of the cuts it shows, made a few a frame (a cut
/// whose first frame or camera changed made again). Whether more are to come.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    if !s.shots.open {
        return false;
    }
    let mut made = 0;
    let want = shown(s);
    for sh in &want {
        let k = (sh.scene, sh.cut);
        let now = sig(s, k.0, k.1) ^ e.frames.revs_sig(&cuts::pairs_at(s, (k.0, k.1, 0)));
        if s.shots.pics.get(&k).is_some_and(|(g, _)| *g == now) {
            continue;
        }
        if made == PICS_A_TICK {
            return true;
        }
        let px = board::picture_in(e, s, k.0, k.1, THUMB, false);
        s.shots.pics.insert(k, (now, Arc::new(px)));
        made += 1;
    }
    false
}

fn esc(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn hex(c: [f32; 4]) -> String {
    format!(
        "#{:02X}{:02X}{:02X}",
        (c[0] * 255.0) as u8,
        (c[1] * 255.0) as u8,
        (c[2] * 255.0) as u8
    )
}

/// The board as a picture `w` × `h` (SVG; the help's preview): the progress bar and how
/// far along, then the cuts as cards with their status.
pub fn board_svg(s: &State, w: u32, h: u32) -> String {
    let all = shots(s);
    let shown = shown(s);
    let (done, counts, share) = progress(&all);
    let mut o = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}'><rect width='{w}' height='{h}' fill='#FBF8F3'/>"
    );
    o.push_str(&format!(
        "<text x='10' y='18' font-family='sans-serif' font-size='12' font-weight='800' fill='#16161A'>{done} of {} done · {:.0} %</text>",
        all.len(),
        share * 100.0
    ));
    let bw = w as f32 - 20.0;
    o.push_str(&format!(
        "<rect x='10' y='26' width='{bw}' height='8' rx='4' fill='#E6E1D8'/>"
    ));
    let n = all.len().max(1) as f32;
    let mut x = 10.0;
    for i in (0..6).rev() {
        let cw = bw * counts[i] as f32 / n;
        if cw > 0.0 {
            o.push_str(&format!(
                "<rect x='{x}' y='26' width='{cw}' height='8' rx='4' fill='{}'/>",
                hex(COLOURS[i])
            ));
            x += cw;
        }
    }
    let cols = 4usize;
    let gap = 6.0;
    let cw = (w as f32 - 20.0 - gap * (cols as f32 - 1.0)) / cols as f32;
    let ch = 38.0;
    for (k, sh) in shown.iter().enumerate() {
        let (c, r) = (k % cols, k / cols);
        let (cx, cy) = (10.0 + c as f32 * (cw + gap), 44.0 + r as f32 * (ch + gap));
        if cy + ch > h as f32 {
            break;
        }
        o.push_str(&format!(
            "<rect x='{cx}' y='{cy}' width='{cw}' height='{ch}' rx='6' fill='#EFEAE2'/>\
             <rect x='{cx}' y='{cy}' width='5' height='{ch}' rx='2' fill='{}'/>\
             <text x='{}' y='{}' font-family='sans-serif' font-size='9' font-weight='700' fill='#16161A'>{}</text>\
             <text x='{}' y='{}' font-family='sans-serif' font-size='8' fill='{}'>{}</text>",
            hex(COLOURS[sh.status]),
            cx + 9.0,
            cy + 14.0,
            esc(&sh.name),
            cx + 9.0,
            cy + 28.0,
            hex(COLOURS[sh.status]),
            esc(&if sh.assignee.is_empty() {
                LABELS[sh.status].to_string()
            } else {
                format!("{} · {}", LABELS[sh.status], sh.assignee)
            }),
        ));
    }
    o.push_str("</svg>");
    o
}

fn cut_of(s: &State, it: &mut std::str::SplitN<'_, char>) -> Option<(usize, usize)> {
    let si = it.next()?.parse::<usize>().ok()?;
    let ci = it.next()?.parse::<usize>().ok()?;
    s.cuts.scenes.get(si)?.cuts.get(ci)?;
    Some((si, ci))
}

pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        s.shots.open = true;
        s.shots.picked = Some((s.cuts.scene, s.cuts.cut));
        s.shots.drafts_of = None;
        tick(e, s);
        return true;
    }
    if name == CLOSE {
        s.shots.close();
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let (word, rest) = rest.split_once(' ').unwrap_or((rest, ""));
    let mut it = rest.splitn(3, ' ');
    match word {
        "filter" => {
            s.shots.filter = LABELS
                .iter()
                .position(|l| l.eq_ignore_ascii_case(rest.trim()))
                .or_else(|| {
                    ppstudio::SHOT_STATUSES
                        .iter()
                        .position(|l| *l == rest.trim())
                });
            s.shots.row = 0;
        }
        "pick" => {
            if let Some(k) = cut_of(s, &mut it) {
                s.shots.picked = Some(k);
                s.shots.drafts_of = None;
            }
        }
        "go" => {
            if let Some((si, ci)) = cut_of(s, &mut it) {
                if (si, ci) != (s.cuts.scene, s.cuts.cut) {
                    cuts::go(e, s, si, ci, 0);
                }
                s.shots.close();
            }
        }
        "status" | "note" | "who" => {
            let Some((si, ci)) = cut_of(s, &mut it) else {
                return true;
            };
            let arg = it.next().unwrap_or("").trim().to_string();
            let c = &s.cuts.scenes[si].cuts[ci];
            match word {
                "status" => {
                    let i = ppstudio::SHOT_STATUSES
                        .iter()
                        .position(|x| *x == arg)
                        .or_else(|| LABELS.iter().position(|l| l.eq_ignore_ascii_case(&arg)));
                    let Some(i) = i else {
                        return true;
                    };
                    // (storyboard: none, as a new cut has)
                    let v = (i > 0).then(|| ppstudio::SHOT_STATUSES[i].to_string());
                    if c.status != v {
                        s.cuts.edit()[si].cuts[ci].status = v;
                    }
                }
                "note" => {
                    let v: String = arg.chars().take(2000).collect();
                    if c.shot_note != v {
                        s.cuts.edit()[si].cuts[ci].shot_note = v;
                    }
                }
                _ => {
                    let v: String = arg.chars().take(100).collect();
                    if c.assignee != v {
                        s.cuts.edit()[si].cuts[ci].assignee = v;
                    }
                }
            }
        }
        _ => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::frames::cuts::{CutData, SceneData};

    /// A project of three scenes and 30 cuts (10 each), 24 frames a cut.
    fn thirty() -> State {
        let mut s = State::demo();
        let scenes = s.cuts.edit();
        scenes.clear();
        for si in 0..3 {
            scenes.push(SceneData {
                id: si + 1,
                name: format!("Scene {}", si + 1),
                cuts: (0..10)
                    .map(|ci| CutData {
                        id: ci + 1,
                        name: format!("Cut {}", ci + 1),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            });
        }
        s.cuts.scene = 0;
        s.cuts.cut = 0;
        s
    }

    /// Done when: a 30-cut project shows its progress on one board, and changing a cut's
    /// status there is seen by everyone drawing together.
    #[test]
    fn thirty_cuts_show_their_progress_and_a_status_goes_to_everyone_drawing_together() {
        let mut e = Engine::new(64, 36);
        let mut s = thirty();
        apply(&mut e, &mut s, OPEN);
        assert!(s.shots.open);
        let all = shots(&s);
        assert_eq!(all.len(), 30);
        let (done, counts, share) = progress(&all);
        assert_eq!((done, counts[0], share), (0, 30, 0.0));
        // six done, six in colour, the rest storyboard
        for ci in 0..6 {
            apply(&mut e, &mut s, &format!("{STATUS}1 {ci} done"));
            apply(&mut e, &mut s, &format!("{STATUS}2 {ci} colour"));
        }
        let (done, counts, share) = progress(&shots(&s));
        assert_eq!(done, 6);
        assert_eq!(counts, [18, 0, 0, 6, 0, 6]);
        // (by length: each cut's step, weighted by its frames)
        let all = shots(&s);
        let total: f32 = all.iter().map(|sh| sh.frames.max(1) as f32).sum();
        let got: f32 = all
            .iter()
            .map(|sh| sh.frames.max(1) as f32 * sh.status as f32 / 5.0)
            .sum();
        assert!((share - got / total).abs() < 1e-5, "{share}");
        assert!(share > 0.0 && share < 1.0);
        // the filter
        apply(&mut e, &mut s, "Shots: filter done");
        assert_eq!(shown(&s).len(), 6);
        apply(&mut e, &mut s, "Shots: filter all");
        assert_eq!(shown(&s).len(), 30);
        // a status is one undo step, and storyboard is none again
        let rev = s.cuts.rev;
        apply(&mut e, &mut s, &format!("{STATUS}0 3 rough"));
        assert_eq!(s.cuts.rev, rev + 1);
        apply(&mut e, &mut s, &format!("{STATUS}0 3 rough"));
        assert_eq!(s.cuts.rev, rev + 1, "the same again: no edit");
        apply(&mut e, &mut s, &format!("{STATUS}0 3 storyboard"));
        assert_eq!(s.cuts.scenes[0].cuts[3].status, None);
        apply(
            &mut e,
            &mut s,
            "Shots: note 1 2 Needs a stronger pose on 14",
        );
        apply(&mut e, &mut s, "Shots: who 1 2 Mira");
        // shared: the timeline as the session sends it, read back on another member's app
        use krayumi_together::timeline::{Cut, Scene, Timeline, from_shared, to_shared};
        let tl = Timeline {
            scenes: s
                .cuts
                .scenes
                .iter()
                .map(|sc| Scene {
                    id: sc.id,
                    name: sc.name.clone(),
                    cuts: sc
                        .cuts
                        .iter()
                        .map(|c| Cut {
                            id: c.id,
                            name: c.name.clone(),
                            status: c.status.clone(),
                            shot_note: c.shot_note.clone(),
                            assignee: c.assignee.clone(),
                            ..Default::default()
                        })
                        .collect(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let sent = to_shared(&tl, &|_| None, &mut |d| format!("aaaaaaaaaaaa:{d}"));
        let got = from_shared(&sent, &|_| None, &mut |_| 0, &Timeline::default(), &|_| {
            true
        });
        let c = &got.scenes[1].cuts[2];
        assert_eq!(c.status.as_deref(), Some("done"));
        assert_eq!(c.shot_note, "Needs a stronger pose on 14");
        assert_eq!(c.assignee, "Mira");
        assert_eq!(got.scenes[2].cuts[0].status.as_deref(), Some("colour"));
        assert_eq!(got.scenes[0].cuts[9].status, None);
    }

    #[test]
    fn going_to_a_cut_from_the_board_opens_it_and_closes_the_board() {
        let mut e = Engine::new(64, 36);
        let mut s = thirty();
        apply(&mut e, &mut s, OPEN);
        apply(&mut e, &mut s, "Shots: go 2 4");
        assert_eq!((s.cuts.scene, s.cuts.cut), (2, 4));
        assert!(!s.shots.open);
    }

    #[test]
    fn a_long_cut_counts_for_more() {
        let sh = |frames, status| Shot {
            scene: 0,
            cut: 0,
            scene_name: String::new(),
            name: String::new(),
            frames,
            status,
            note: String::new(),
            assignee: String::new(),
        };
        let (_, _, p) = progress(&[sh(90, 5), sh(10, 0)]);
        assert!((p - 0.9).abs() < 1e-6);
    }
}
