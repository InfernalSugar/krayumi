//! The Find references card (S19-T14, #643): search licence-clean pictures by topic and
//! category, pick a difficulty, click one to add it to the project's reference pictures
//! with its credit; Random for a gesture session adds five at once. Searches and
//! downloads run on threads of their own; the window never waits.
//! (The rules and the network: [`crate::shell::engine::ref_find`].)

use std::cell::RefCell;
use std::sync::mpsc;

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::ref_find::{self, ADD, CATEGORIES, Found, TIERS};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 640.0;
const PAD: f32 = 16.0;
const CELL: f32 = 104.0;
/// How many a gesture session adds.
pub const GESTURE_COUNT: usize = 5;

enum Msg {
    Found(Vec<Found>, bool, Option<String>),
    Picture(Box<Found>, Result<Vec<u8>, String>),
    Done,
}

thread_local! {
    static JOB: RefCell<Option<mpsc::Receiver<Msg>>> = const { RefCell::new(None) };
}

/// Network only where the app's owner started it (never in tests or checks).
fn online() -> bool {
    !cfg!(test) && crate::shell::dialog::system_windows_allowed()
}

fn start(f: impl FnOnce(mpsc::Sender<Msg>) + Send + 'static) {
    let (tx, rx) = mpsc::channel();
    JOB.with(|j| *j.borrow_mut() = Some(rx));
    std::thread::spawn(move || {
        f(tx.clone());
        let _ = tx.send(Msg::Done);
    });
}

/// A search for `q` in `category`.
pub(crate) fn search(s: &mut State, q: String) {
    let cat = CATEGORIES[s.ref_find.category.min(CATEGORIES.len() - 1)].0;
    s.ref_find.busy = true;
    s.ref_find.note = format!("Searching for “{q}”…");
    if !online() {
        let found = ref_find::search_cached(&q, cat);
        s.ref_find.results = found;
        s.ref_find.offline = true;
        s.ref_find.busy = false;
        return;
    }
    start(move |tx| {
        let (found, offline, why) = ref_find::find(&q, cat, 1);
        let _ = tx.send(Msg::Found(found, offline, why));
    });
}

/// Pictures fetched in full, then added.
fn fetch(s: &mut State, picks: Vec<Found>) {
    s.ref_find.busy = true;
    s.ref_find.note = if picks.len() == 1 {
        "Adding it…".into()
    } else {
        format!("Adding {} pictures…", picks.len())
    };
    start(move |tx| {
        for f in picks {
            let r = ref_find::fetch(&f);
            let _ = tx.send(Msg::Picture(Box::new(f), r));
        }
    });
}

/// A gesture session: random pictures of the category, added together.
fn gesture(s: &mut State) {
    let cat = CATEGORIES[s.ref_find.category.min(CATEGORIES.len() - 1)].0;
    s.ref_find.busy = true;
    s.ref_find.note = "Picking random pictures for a gesture session…".into();
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(7, |d| d.as_nanos() as u64);
    start(move |tx| {
        for f in ref_find::random(cat, GESTURE_COUNT, seed) {
            let r = ref_find::fetch(&f);
            let _ = tx.send(Msg::Picture(Box::new(f), r));
        }
    });
}

fn poll(f: &mut Frame, s: &mut State) {
    let msgs: Vec<Msg> = JOB.with(|j| {
        let j = j.borrow();
        j.as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default()
    });
    if s.ref_find.busy {
        f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(120));
    }
    let mut added = false;
    for m in msgs {
        match m {
            Msg::Found(found, offline, why) => {
                s.ref_find.offline = offline;
                s.ref_find.note = match (found.is_empty(), offline, why) {
                    (true, true, w) => format!(
                        "Offline ({}), and nothing like it has been seen before.",
                        w.unwrap_or_else(|| "no connection".into())
                    ),
                    (false, true, _) => "Offline: pictures seen before.".into(),
                    (true, false, _) => "Nothing found. Try another word or topic.".into(),
                    (false, false, _) => String::new(),
                };
                s.ref_find.results = found;
            }
            Msg::Picture(found, Ok(bytes)) => {
                s.ref_find.ready.push((*found, bytes));
                added = true;
            }
            Msg::Picture(_, Err(why)) => {
                s.ref_find.note = format!("Couldn't get that picture: {why}");
            }
            Msg::Done => {
                s.ref_find.busy = false;
                JOB.with(|j| *j.borrow_mut() = None);
            }
        }
    }
    if added {
        s.actions.push(Action::Other(ADD.into()));
    }
}

pub fn build(f: &mut Frame, area: Rect, s: &mut State) {
    poll(f, s);
    if !s.ref_find.open {
        return;
    }
    let ch = f.theme().control_height;
    let h = (620.0f32).min(area.h - 16.0);
    let w = W.min(area.w - 32.0);
    let r = Rect::new(
        area.x + (area.w - w) / 2.0,
        area.y + (area.h - h) / 2.0,
        w,
        h,
    );
    let mut go: Option<String> = None;
    let mut pick: Option<usize> = None;
    let mut random = false;
    let mut close = false;
    let busy = s.ref_find.busy;
    let ui = &mut s.ref_find;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Find references", r);
        f.put(
            Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, alpha(t.ink, 0.14))
                .radius(22.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        let iw = w - 2.0 * PAD;
        f.column_in(r.inset(PAD), 8.0, |f| {
            f.heading("Find references");
            let cats: Vec<&str> = CATEGORIES.iter().map(|c| c.1).collect();
            let row = f.alloc(0.0, 34.0);
            let mut ci = ui.category.min(CATEGORIES.len() - 1);
            if kit::choices(f, "find/category", Rect::new(row.x, row.y, iw, 34.0), &cats, &mut ci) {
                ui.category = ci;
                ui.results.clear();
            }
            f.row(ch, |f| {
                f.text_field("find/query", &mut ui.query, "Search: horse, teapot, portrait…", iw - 110.0);
                if f.button("find/search", "Search", Kind::Primary).clicked && !ui.query.trim().is_empty() {
                    go = Some(ui.query.trim().to_string());
                }
            });
            // the category's topics: a search each
            let topics = ref_find::topics(CATEGORIES[ui.category.min(CATEGORIES.len() - 1)].0);
            f.row(ch, |f| {
                for (k, tp) in topics.iter().enumerate().take(6) {
                    if f.button(&format!("find/topic-{k}"), &tp.name, Kind::Ghost).clicked {
                        let q = tp.queries[k % tp.queries.len()].clone();
                        go = Some(q);
                    }
                }
            });
            let row = f.alloc(0.0, 32.0);
            let lb = f.lay_out("Difficulty", &Style::body(13.0, t.ink).weight(700), None);
            f.put_text(&lb, row.x, row.y + (32.0 - lb.height) / 2.0);
            let mut ti = ui.tier.min(TIERS.len() - 1);
            if kit::choices(
                f,
                "find/tier",
                Rect::new(row.x + 90.0, row.y, iw - 90.0, 32.0),
                &TIERS,
                &mut ti,
            ) {
                ui.tier = ti;
            }
            // the results, as thumbnails
            let shown: Vec<(usize, &Found)> = ui
                .results
                .iter()
                .enumerate()
                .filter(|(_, x)| ui.tier == 0 || x.tier as usize == ui.tier)
                .collect();
            let per = ((iw + 8.0) / (CELL + 8.0)).floor().max(1.0) as usize;
            let rows_fit = 3usize;
            let grid = f.alloc(0.0, rows_fit as f32 * (CELL + 8.0));
            f.put(Quad::rect(grid.x, grid.y, iw, grid.h, alpha(t.ink, 0.04)).radius(12.0));
            for (k, (i, found)) in shown.iter().enumerate().take(per * rows_fit) {
                let cell = Rect::new(
                    grid.x + 4.0 + (k % per) as f32 * (CELL + 8.0),
                    grid.y + 4.0 + (k / per) as f32 * (CELL + 8.0),
                    CELL,
                    CELL,
                );
                if let Some((tw, th, px)) = &found.thumb {
                    let s = (CELL / *tw as f32).min(CELL / *th as f32);
                    let (dw, dh) = (*tw as f32 * s, *th as f32 * s);
                    let pr = Rect::new(cell.x + (CELL - dw) / 2.0, cell.y + (CELL - dh) / 2.0, dw, dh);
                    f.picture(&format!("find/thumb/{}", found.id), *tw, *th, px.as_slice(), pr);
                }
                let name = format!("find/result-{k}");
                let wid = krayumi_ui::ui::id(&name);
                let res = f.interact(wid, cell);
                f.describe(&name, krayumi_ui::a11y::Role::Button, &found.credit.line());
                if res.hovered {
                    f.put(Quad::rect(cell.x, cell.y, cell.w, cell.h, [0.0; 4]).radius(8.0).border(2.0, t.coral));
                    f.tooltip(wid, &format!("{} · {}. Click to add.", found.credit.line(), TIERS[(found.tier as usize).min(4)]), cell);
                }
                if res.clicked && !busy {
                    pick = Some(*i);
                }
            }
            if shown.is_empty() {
                let l = f.lay_out(
                    if ui.results.is_empty() {
                        "Search, or pick a topic. Pictures are CC0, public domain or CC BY, from museums, libraries, NASA and Wikimedia Commons; their credit stays with them."
                    } else {
                        "None at this difficulty: pick another."
                    },
                    &Style::body(13.0, kit::subtle()),
                    Some(iw - 24.0),
                );
                f.put_text(&l, grid.x + 12.0, grid.y + 12.0);
            }
            let note = if ui.note.is_empty() && ui.offline {
                "Offline: pictures seen before."
            } else {
                ui.note.as_str()
            };
            let l = f.lay_out(note, &Style::body(12.0, kit::subtle()).weight(600), Some(iw));
            let nr = f.alloc(0.0, l.height.max(16.0));
            f.put_text(&l, nr.x, nr.y);
            let row = f.alloc(0.0, ch);
            let gw = kit::pill_width(f, "Random for a gesture session");
            if kit::pill(
                f,
                "find/gesture",
                Rect::new(row.x, row.y, gw, ch),
                "Random for a gesture session",
                Kind::Secondary,
                !busy,
            ) {
                random = true;
            }
            let dw = kit::pill_width(f, "Done");
            if kit::pill(
                f,
                "find/close",
                Rect::new(r.right() - PAD - dw, row.y, dw, ch),
                "Done",
                Kind::Primary,
                true,
            ) {
                close = true;
            }
        });
    });
    if let Some(q) = go {
        search(s, q);
    }
    if let Some(i) = pick
        && let Some(found) = s.ref_find.results.get(i).cloned()
    {
        fetch(s, vec![found]);
    }
    if random {
        gesture(s);
    }
    if close || (f.escape_pressed() && !busy) {
        s.ref_find.open = false;
    }
}
