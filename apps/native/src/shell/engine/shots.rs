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
//! - **Production tracking (S15-T13)**: a due date for each cut and a log of its status
//!   changes (when, to what, who), both the cut's and shared like the rest; the board or a
//!   list, "my shots" (the cuts with your drawing-together name on them), reports (done this
//!   week, behind schedule, due this week) and the whole board as a CSV file.

use std::collections::HashMap;
use std::sync::Arc;

use super::Engine;
use super::board;
use super::frames::cuts;
use crate::state::State;

/// "Shots: status <scene> <cut> <id>", "Shots: note <scene> <cut> <text>", "Shots: who
/// <scene> <cut> <text>", "Shots: due <scene> <cut> <YYYY-MM-DD>" (nothing: no date),
/// "Shots: filter <id>|all", "Shots: mine on|off", "Shots: view board|list", "Shots: pick
/// <scene> <cut>", "Shots: go <scene> <cut>", "Shots: csv <path>".
pub const PREFIX: &str = "Shots: ";
pub const OPEN: &str = "Shot board…";
pub const CLOSE: &str = "Shots: close";
/// (spelt out: practice checks look for it)
pub const STATUS: &str = "Shots: status ";
pub const DUE: &str = "Shots: due ";
pub const CSV: &str = "Shots: csv ";
/// Review's buttons, on the open cut: approved (its status goes to Done), the approval taken
/// back, and changes asked for (a note to write; an approval is taken back first).
pub const APPROVE: &str = "Shots: approve";
pub const REOPEN: &str = "Shots: reopen";
pub const ASK: &str = "Shots: ask for changes";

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
    /// only the cuts with your drawing-together name on them
    pub mine: bool,
    /// shown as a list (a row a cut) rather than cards
    pub list: bool,
    /// the last CSV saved, or why it couldn't be
    pub said: String,
    /// the cut picked (scene, cut): its note and assignee are edited below the board
    pub picked: Option<(usize, usize)>,
    /// the first row shown (the board scrolls by rows)
    pub row: usize,
    /// the picked cut's note and assignee as typed, not put in yet
    pub note: String,
    pub who: String,
    pub due: String,
    /// what they were when typing began (a draft that differs was typed in)
    pub note_was: String,
    pub who_was: String,
    pub due_was: String,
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
    /// when it's due ("YYYY-MM-DD"; empty: no date) and its status changes, oldest first
    pub due: String,
    pub log: Vec<ppstudio::ShotLog>,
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
                due: c.due.clone(),
                log: c.shot_log.clone(),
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

/// The cuts the filter lets through (and with "my shots", only yours).
pub fn shown(s: &State) -> Vec<Shot> {
    let f = s.shots.filter;
    let me = me(s);
    shots(s)
        .into_iter()
        .filter(|sh| f.is_none_or(|i| sh.status == i))
        .filter(|sh| !s.shots.mine || is_mine(sh, &me))
        .collect()
}

/// Your name on the board: the one you draw together under (empty: none set).
pub fn me(s: &State) -> String {
    s.together.name.trim().to_string()
}

/// Whether a cut has your name on it (case aside; several names split by "," or "&").
pub fn is_mine(sh: &Shot, me: &str) -> bool {
    !me.is_empty()
        && sh
            .assignee
            .split([',', '&', '/'])
            .any(|n| n.trim().eq_ignore_ascii_case(me))
}

/// A due date read ("YYYY-MM-DD").
pub fn day(t: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(t.trim(), "%Y-%m-%d").ok()
}

/// Whether a cut is late: due before `today` and not done.
pub fn behind(sh: &Shot, today: chrono::NaiveDate) -> bool {
    sh.status < 5 && day(&sh.due).is_some_and(|d| d < today)
}

/// The board's report: cuts done in the last 7 days (moved to Done then, and still done),
/// cuts behind schedule, and cuts due in the next 7 days (today too) not yet done.
pub fn report(shots: &[Shot], now: i64, today: chrono::NaiveDate) -> (usize, usize, usize) {
    let week = 7 * 24 * 3600;
    let done = shots
        .iter()
        .filter(|sh| {
            sh.status == 5
                && sh
                    .log
                    .iter()
                    .rev()
                    .find(|l| l.status == "done")
                    .is_some_and(|l| now - l.at <= week && l.at <= now + 60)
        })
        .count();
    let late = shots.iter().filter(|sh| behind(sh, today)).count();
    let soon = shots
        .iter()
        .filter(|sh| {
            sh.status < 5 && day(&sh.due).is_some_and(|d| d >= today && (d - today).num_days() < 7)
        })
        .count();
    (done, late, soon)
}

/// Whether the open cut is approved (its status is Done).
pub fn approved(s: &State) -> bool {
    status_index(s.cuts.open_cut().status.as_deref()) == 5
}

/// Where the open cut's review stands: approved (by whom and when, as its log has it), the
/// notes still open, or neither yet.
pub fn verdict(s: &State) -> String {
    let c = s.cuts.open_cut();
    if approved(s) {
        // (the project came with it done: no one to name)
        let Some(l) = c.shot_log.last().filter(|l| l.status == "done") else {
            return "approved".into();
        };
        return if l.who.is_empty() {
            format!("approved {}", when(l.at))
        } else {
            format!("approved by {}, {}", l.who, when(l.at))
        };
    }
    match s.notes.iter().filter(|n| !n.resolved).count() {
        0 => "not approved yet".into(),
        1 => "1 open note".into(),
        n => format!("{n} open notes"),
    }
}

/// The status a cut goes back to when its approval is taken back: the one it had before
/// (none logged: comp, the step before Done).
fn before_done(c: &cuts::CutData) -> &str {
    c.shot_log
        .iter()
        .rev()
        .map(|l| l.status.as_str())
        .find(|t| *t != "done")
        .unwrap_or("comp")
}

/// Now, in seconds since 1970 (this computer's clock).
pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Today on this computer's clock.
pub fn today() -> chrono::NaiveDate {
    chrono::Local::now().date_naive()
}

/// When a change was made, as the board shows it ("2026-12-16 14:05", local time).
pub fn when(at: i64) -> String {
    chrono::DateTime::from_timestamp(at, 0).map_or_else(String::new, |t| {
        t.with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string()
    })
}

/// A CSV field: quoted when it has a comma, a quote or a line break (quotes doubled).
fn csv_field(t: &str) -> String {
    if t.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", t.replace('"', "\"\""))
    } else {
        t.to_string()
    }
}

/// Every cut as CSV (a header row, then a row a cut in film order): scene, cut, frames,
/// seconds, status, who's on it, due, behind, the last change and the note.
pub fn csv(shots: &[Shot], fps: u32, today: chrono::NaiveDate) -> String {
    let mut o = String::from(
        "Scene,Cut,Frames,Seconds,Status,Assignee,Due,Behind schedule,Last change,Changed by,Note\n",
    );
    for sh in shots {
        let last = sh.log.last();
        let row = [
            sh.scene_name.clone(),
            sh.name.clone(),
            sh.frames.to_string(),
            format!("{:.2}", sh.frames as f64 / fps.max(1) as f64),
            LABELS[sh.status.min(5)].to_string(),
            sh.assignee.clone(),
            sh.due.clone(),
            if behind(sh, today) { "yes" } else { "" }.to_string(),
            last.map_or_else(String::new, |l| when(l.at)),
            last.map_or_else(String::new, |l| l.who.clone()),
            sh.note.clone(),
        ];
        o.push_str(
            &row.iter()
                .map(|f| csv_field(f))
                .collect::<Vec<_>>()
                .join(","),
        );
        o.push('\n');
    }
    o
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
    // the week's report
    let today = today();
    let (week, late, soon) = report(&all, now(), today);
    o.push_str(&format!(
        "<text x='{}' y='18' text-anchor='end' font-family='sans-serif' font-size='9' font-weight='700' fill='{}'>{week} done this week · {late} behind · {soon} due</text>",
        w as f32 - 10.0,
        if late > 0 { "#E8492F" } else { "#6B6B72" }
    ));
    let due_words = |sh: &Shot| {
        if sh.due.is_empty() {
            String::new()
        } else if behind(sh, today) {
            format!(" · late {}", sh.due.get(5..).unwrap_or(&sh.due))
        } else {
            format!(" · due {}", sh.due.get(5..).unwrap_or(&sh.due))
        }
    };
    if s.shots.list {
        // a row a cut: name, status, who, due
        for (k, sh) in shown.iter().enumerate() {
            let y = 44.0 + k as f32 * 20.0;
            if y + 18.0 > h as f32 {
                break;
            }
            let late = behind(sh, today);
            o.push_str(&format!(
                "<rect x='10' y='{y}' width='{}' height='18' rx='4' fill='#EFEAE2'/>\
                 <text x='16' y='{}' font-family='sans-serif' font-size='9' font-weight='700' fill='#16161A'>{}</text>\
                 <text x='{}' y='{}' font-family='sans-serif' font-size='9' font-weight='800' fill='{}'>{}</text>\
                 <text x='{}' y='{}' font-family='sans-serif' font-size='9' fill='#16161A'>{}</text>\
                 <text x='{}' y='{}' font-family='sans-serif' font-size='9' font-weight='{}' fill='{}'>{}</text>",
                w as f32 - 20.0,
                y + 12.5,
                esc(&sh.name),
                w as f32 * 0.34,
                y + 12.5,
                hex(COLOURS[sh.status]),
                LABELS[sh.status],
                w as f32 * 0.55,
                y + 12.5,
                esc(&sh.assignee),
                w as f32 * 0.75,
                y + 12.5,
                if late { 800 } else { 400 },
                if late { "#E8492F" } else { "#16161A" },
                esc(&if late {
                    format!("{} late", sh.due)
                } else {
                    sh.due.clone()
                }),
            ));
        }
        o.push_str("</svg>");
        return o;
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
                format!("{}{}", LABELS[sh.status], due_words(sh))
            } else {
                format!("{} · {}{}", LABELS[sh.status], sh.assignee, due_words(sh))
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
    if matches!(name, APPROVE | REOPEN | ASK) {
        let to = match name {
            APPROVE => Some("done".to_string()),
            _ if approved(s) => Some(before_done(s.cuts.open_cut()).to_string()),
            _ => None,
        };
        if let Some(to) = to {
            let (si, ci) = (s.cuts.scene, s.cuts.cut);
            apply(e, s, &format!("{STATUS}{si} {ci} {to}"));
        }
        if name == ASK {
            // (what to change is a note: the next click on the drawing says where)
            s.panel.commenting = true;
            s.panel.comment_at = None;
        }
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
        "mine" => s.shots.mine = rest.trim() != "off",
        "view" => {
            s.shots.list = rest.trim() == "list";
            s.shots.row = 0;
        }
        "csv" => {
            let path = std::path::Path::new(rest.trim());
            let text = csv(&shots(s), s.fps, today());
            s.shots.said = match std::fs::write(path, text) {
                Ok(()) => format!(
                    "Saved {}.",
                    path.file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into())
                ),
                Err(e) => format!("Couldn't save the CSV: {e}"),
            };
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
        "status" | "note" | "who" | "due" => {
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
                        let who = me(s);
                        let cut = &mut s.cuts.edit()[si].cuts[ci];
                        cut.status = v;
                        // (logged: when, to what, who)
                        cut.shot_log.push(ppstudio::ShotLog {
                            at: now(),
                            status: ppstudio::SHOT_STATUSES[i].to_string(),
                            who,
                        });
                        let n = cut.shot_log.len();
                        if n > ppstudio::SHOT_LOG_MAX {
                            cut.shot_log.drain(..n - ppstudio::SHOT_LOG_MAX);
                        }
                    }
                }
                "due" => {
                    // (a date that isn't one is let go: the field shows the old one again)
                    let v = match arg.as_str() {
                        "" | "none" => String::new(),
                        t => match day(t) {
                            Some(d) => d.format("%Y-%m-%d").to_string(),
                            None => return true,
                        },
                    };
                    if c.due != v {
                        s.cuts.edit()[si].cuts[ci].due = v;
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

    /// Done when (S15-T13): a three-person team runs a 20-cut short from the board: names,
    /// due dates, statuses logged, "my shots", the week's report, the CSV, all shared.
    #[test]
    fn a_team_tracks_twenty_cuts_with_due_dates_a_log_and_a_report() {
        let mut e = Engine::new(64, 36);
        let mut s = thirty();
        // (two scenes of ten: twenty cuts)
        s.cuts.edit().truncate(2);
        apply(&mut e, &mut s, OPEN);
        let team = ["Mira", "Sam", "Jo"];
        for si in 0..2 {
            for ci in 0..10 {
                let who = team[(si * 10 + ci) % 3];
                apply(&mut e, &mut s, &format!("Shots: who {si} {ci} {who}"));
            }
        }
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        // due dates: cut 0 last week (late), cut 1 in three days, cut 2 next month
        apply(&mut e, &mut s, &format!("{DUE}0 0 2026-12-09"));
        apply(&mut e, &mut s, &format!("{DUE}0 1 2026-12-19"));
        apply(&mut e, &mut s, &format!("{DUE}0 2 2027-01-20"));
        assert_eq!(s.cuts.scenes[0].cuts[0].due, "2026-12-09");
        // a date that isn't one changes nothing; nothing clears it
        let rev = s.cuts.rev;
        apply(&mut e, &mut s, &format!("{DUE}0 2 2027-02-31"));
        assert_eq!(s.cuts.rev, rev);
        assert_eq!(s.cuts.scenes[0].cuts[2].due, "2027-01-20");
        apply(&mut e, &mut s, &format!("{DUE}0 2 none"));
        assert_eq!(s.cuts.scenes[0].cuts[2].due, "");
        // statuses are logged with who made them
        s.together.name = "Mira".into();
        apply(&mut e, &mut s, &format!("{STATUS}0 0 rough"));
        apply(&mut e, &mut s, &format!("{STATUS}0 3 done"));
        apply(&mut e, &mut s, &format!("{STATUS}0 3 done"));
        let log = &s.cuts.scenes[0].cuts[3].shot_log;
        assert_eq!(log.len(), 1, "the same status again isn't logged");
        assert_eq!(
            (log[0].status.as_str(), log[0].who.as_str()),
            ("done", "Mira")
        );
        assert!((now() - log[0].at).abs() < 120);
        // the week's report: one done this week, cut 0 behind (rough, due last week),
        // cut 1 due in three days
        let all = shots(&s);
        assert_eq!(report(&all, now(), today), (1, 1, 1));
        // done long ago doesn't count as this week
        s.cuts.edit()[0].cuts[3].shot_log[0].at -= 30 * 24 * 3600;
        assert_eq!(report(&shots(&s), now(), today).0, 0);
        // the log keeps the newest SHOT_LOG_MAX
        for k in 0..(ppstudio::SHOT_LOG_MAX + 5) {
            let st = if k % 2 == 0 { "colour" } else { "comp" };
            apply(&mut e, &mut s, &format!("{STATUS}1 9 {st}"));
        }
        assert_eq!(
            s.cuts.scenes[1].cuts[9].shot_log.len(),
            ppstudio::SHOT_LOG_MAX
        );
        // my shots: the cuts with my name on them
        apply(&mut e, &mut s, "Shots: mine on");
        let mine = shown(&s);
        assert_eq!(mine.len(), 7);
        assert!(mine.iter().all(|sh| sh.assignee == "Mira"));
        s.together.name = String::new();
        assert!(shown(&s).is_empty(), "no name: none are mine");
        apply(&mut e, &mut s, "Shots: mine off");
        assert_eq!(shown(&s).len(), 20);
        apply(&mut e, &mut s, "Shots: view list");
        assert!(s.shots.list);
        // the CSV: a header and a row a cut, late marked, commas quoted
        apply(&mut e, &mut s, "Shots: note 0 0 Hands, then the hair");
        let text = csv(&shots(&s), 24, today);
        let rows: Vec<&str> = text.lines().collect();
        assert_eq!(rows.len(), 21);
        assert!(rows[0].starts_with("Scene,Cut,Frames"));
        assert!(
            rows[1].contains(",Rough,Mira,2026-12-09,yes,"),
            "{}",
            rows[1]
        );
        assert!(
            rows[1].ends_with(",\"Hands, then the hair\""),
            "{}",
            rows[1]
        );
        let dir = std::env::temp_dir().join(format!("krayumi-shots-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shots.csv");
        apply(&mut e, &mut s, &format!("{CSV}{}", path.display()));
        // (the file's late marks are as of the real today: due 12-19 is late from 12-20)
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            csv(&shots(&s), 24, super::today())
        );
        assert_eq!(s.shots.said, "Saved shots.csv.");
        let _ = std::fs::remove_dir_all(&dir);
        // shared: the due date and the log go to everyone drawing together
        use krayumi_together::timeline::{Cut, Scene, Timeline, from_shared, to_shared};
        let c = &s.cuts.scenes[0].cuts[3];
        let tl = Timeline {
            scenes: vec![Scene {
                id: 1,
                name: "Scene 1".into(),
                cuts: vec![Cut {
                    id: 1,
                    name: c.name.clone(),
                    status: c.status.clone(),
                    due: "2026-12-20".into(),
                    shot_log: c
                        .shot_log
                        .iter()
                        .map(|l| (l.at, l.status.clone(), l.who.clone()))
                        .collect(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let sent = to_shared(&tl, &|_| None, &mut |d| format!("aaaaaaaaaaaa:{d}"));
        let got = from_shared(&sent, &|_| None, &mut |_| 0, &Timeline::default(), &|_| {
            true
        });
        let g = &got.scenes[0].cuts[0];
        assert_eq!(g.due, "2026-12-20");
        assert_eq!(g.shot_log, tl.scenes[0].cuts[0].shot_log);
    }

    #[test]
    fn reviews_buttons_approve_the_open_cut_take_it_back_and_ask_for_changes() {
        let mut e = Engine::new(64, 36);
        let mut s = thirty();
        s.notes.clear();
        s.cuts.cut = 2;
        s.together.name = "Mira".into();
        assert_eq!(verdict(&s), "not approved yet");
        apply(&mut e, &mut s, &format!("{STATUS}0 2 colour"));
        // approved: Done on the board, with who said so, and only this cut
        assert!(apply(&mut e, &mut s, APPROVE));
        assert!(approved(&s));
        assert!(
            verdict(&s).starts_with("approved by Mira, 20"),
            "{}",
            verdict(&s)
        );
        assert_eq!(progress(&shots(&s)).0, 1);
        // taken back: the step it was at
        assert!(apply(&mut e, &mut s, REOPEN));
        assert_eq!(s.cuts.open_cut().status.as_deref(), Some("colour"));
        assert!(!s.panel.commenting);
        // nothing to take back: no edit
        let rev = s.cuts.rev;
        apply(&mut e, &mut s, REOPEN);
        assert_eq!(s.cuts.rev, rev);
        // changes asked for on an approved cut: open again, and a note to place
        apply(&mut e, &mut s, APPROVE);
        assert!(apply(&mut e, &mut s, ASK));
        assert!(!approved(&s) && s.panel.commenting);
        let n = crate::shell::notes_ui::new_note(&s, "Hold it longer", 3, None, false);
        crate::shell::notes_ui::add(&mut s, n);
        assert_eq!(verdict(&s), "1 open note");
        // a cut that came in done, with no log: comp when taken back
        s.cuts.edit()[0].cuts[4].status = Some("done".into());
        s.cuts.cut = 4;
        assert_eq!(verdict(&s), "approved");
        apply(&mut e, &mut s, REOPEN);
        assert_eq!(s.cuts.open_cut().status.as_deref(), Some("comp"));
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
            due: String::new(),
            log: Vec::new(),
        };
        let (_, _, p) = progress(&[sh(90, 5), sh(10, 0)]);
        assert!((p - 0.9).abs() < 1e-6);
    }
}
