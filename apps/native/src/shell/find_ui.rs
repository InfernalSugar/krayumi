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

const W: f32 = 680.0;
/// The card's height: as much as this, never more than the window.
const MAX_H: f32 = 680.0;
const MIN_H: f32 = 420.0;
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
    // (the whole card fits the window: its footer is inside it, never under it)
    let h = MAX_H.min(area.h - 32.0).max(MIN_H.min(area.h));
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
            Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, t.shadow(0.14))
                .radius(22.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        let iw = w - 2.0 * PAD;
        let x0 = r.x + PAD;
        // the title and ×
        let title = f.lay_out("Find references", &Style::body(24.0, t.ink).weight(800), None);
        f.put_text(&title, x0, r.y + PAD + (36.0 - title.height) / 2.0);
        if kit::close_button(f, "find/x", Rect::new(r.right() - PAD - 36.0, r.y + PAD, 36.0, 36.0)) {
            close = true;
        }
        // the footer, pinned to the card's foot: a hairline, then its buttons
        let foot_y = r.bottom() - PAD - ch;
        f.put(Quad::rect(r.x + 1.0, foot_y - PAD, r.w - 2.0, 1.0, t.line));
        let gw = kit::pill_width(f, "Random for a gesture session");
        if kit::pill(
            f,
            "find/gesture",
            Rect::new(x0, foot_y, gw, ch),
            "Random for a gesture session",
            Kind::Secondary,
            !busy,
        ) {
            random = true;
        }
        let dw = kit::pill_width(f, "Done").max(96.0);
        if kit::pill(
            f,
            "find/close",
            Rect::new(r.right() - PAD - dw, foot_y, dw, ch),
            "Done",
            Kind::Primary,
            true,
        ) {
            close = true;
        }
        // what it's doing, just above the footer
        let note = if ui.note.is_empty() && ui.offline {
            "Offline: pictures seen before."
        } else {
            ui.note.as_str()
        };
        let nl = f.lay_out(note, &Style::body(12.0, kit::subtle()).weight(600), Some(iw));
        let note_y = foot_y - PAD - 8.0 - nl.height.max(16.0);
        f.put_text(&nl, x0, note_y);
        // the body, between the title and the note
        let top = r.y + PAD + 36.0 + 12.0;
        let mut y = top;
        let cats: Vec<&str> = CATEGORIES.iter().map(|c| c.1).collect();
        let mut ci = ui.category.min(CATEGORIES.len() - 1);
        if kit::choices(f, "find/category", Rect::new(x0, y, iw, 36.0), &cats, &mut ci) {
            ui.category = ci;
            ui.results.clear();
            ui.note.clear();
        }
        y += 36.0 + 12.0;
        let sw = kit::pill_width(f, "Search").max(96.0);
        f.column_in(Rect::new(x0, y, iw - sw - 8.0, ch), 0.0, |f| {
            f.text_field("find/query", &mut ui.query, "Search: horse, teapot, portrait…", iw - sw - 8.0);
        });
        // (Enter in the field searches too)
        let enter = f.has_focus("find/query") && (f.take_key("Return", false) || f.take_key("KP_Enter", false));
        if (kit::pill(f, "find/search", Rect::new(x0 + iw - sw, y, sw, ch), "Search", Kind::Primary, !busy)
            || enter)
            && !ui.query.trim().is_empty()
        {
            go = Some(ui.query.trim().to_string());
        }
        y += ch + 12.0;
        // the category's topics: chips, a search each (wrapping onto a second row)
        let topics = ref_find::topics(CATEGORIES[ui.category.min(CATEGORIES.len() - 1)].0);
        let chip_h = 32.0;
        let mut cx = x0;
        let mut rows = 1;
        for (k, tp) in topics.iter().enumerate().take(10) {
            let cw = kit::pill_width(f, &tp.name);
            if cx + cw > x0 + iw && cx > x0 {
                if rows == 2 {
                    break;
                }
                rows += 1;
                cx = x0;
                y += chip_h + 8.0;
            }
            if kit::pill(f, &format!("find/topic-{k}"), Rect::new(cx, y, cw, chip_h), &tp.name, Kind::Secondary, !busy) {
                go = Some(tp.queries[k % tp.queries.len()].clone());
            }
            cx += cw + 8.0;
        }
        y += chip_h + 12.0;
        let lb = f.lay_out("Difficulty", &Style::body(13.0, t.ink).weight(700), None);
        f.put_text(&lb, x0, y + (34.0 - lb.height) / 2.0);
        let mut ti = ui.tier.min(TIERS.len() - 1);
        if kit::choices(f, "find/tier", Rect::new(x0 + 96.0, y, iw - 96.0, 34.0), &TIERS, &mut ti) {
            ui.tier = ti;
        }
        y += 34.0 + 12.0;
        // the results, as thumbnails: the rest of the card, scrolling when there are more
        let grid = Rect::new(x0, y, iw, (note_y - 8.0 - y).max(CELL + 8.0));
        f.put(Quad::rect(grid.x, grid.y, grid.w, grid.h, alpha(t.ink, 0.04)).radius(12.0));
        let shown: Vec<(usize, &Found)> = ui
            .results
            .iter()
            .enumerate()
            .filter(|(_, x)| ui.tier == 0 || x.tier as usize == ui.tier)
            .collect();
        let per = ((iw - 18.0) / (CELL + 8.0)).floor().max(1.0) as usize;
        let rows_n = shown.len().div_ceil(per);
        let content = 8.0 + rows_n as f32 * (CELL + 8.0);
        let left = grid.x + 8.0 + ((iw - 18.0) - (per as f32 * (CELL + 8.0) - 8.0)) / 2.0;
        f.column_in(grid, 0.0, |f| {
            f.scroll_area("find/results", grid.h, content.max(grid.h), |f| {
                let g = f.alloc(0.0, content.max(grid.h));
                for (k, (i, found)) in shown.iter().enumerate() {
                    let cell = Rect::new(
                        left + (k % per) as f32 * (CELL + 8.0),
                        g.y + 8.0 + (k / per) as f32 * (CELL + 8.0),
                        CELL,
                        CELL,
                    );
                    f.put(Quad::rect(cell.x, cell.y, cell.w, cell.h, alpha(t.ink, 0.05)).radius(10.0));
                    if let Some((tw, th, px)) = &found.thumb {
                        let sc = (CELL / *tw as f32).min(CELL / *th as f32);
                        let (dw, dh) = (*tw as f32 * sc, *th as f32 * sc);
                        let pr = Rect::new(cell.x + (CELL - dw) / 2.0, cell.y + (CELL - dh) / 2.0, dw, dh);
                        f.picture(&format!("find/thumb/{}", found.id), *tw, *th, px.as_slice(), pr);
                    }
                    let name = format!("find/result-{k}");
                    let wid = krayumi_ui::ui::id(&name);
                    let res = f.interact(wid, cell);
                    f.describe(&name, krayumi_ui::a11y::Role::Button, &found.credit.line());
                    if res.hovered {
                        f.put(Quad::rect(cell.x, cell.y, cell.w, cell.h, [0.0; 4]).radius(10.0).border(2.0, t.coral));
                        f.tooltip(
                            wid,
                            &format!("{} · {}. Click to add.", found.credit.line(), TIERS[(found.tier as usize).min(4)]),
                            cell,
                        );
                    }
                    if res.clicked && !busy {
                        pick = Some(*i);
                    }
                }
            });
        });
        if shown.is_empty() {
            let msg = if busy {
                "Looking…"
            } else if ui.results.is_empty() {
                "Search, or pick a topic. Pictures are CC0, public domain or CC BY, from museums, libraries, NASA and Wikimedia Commons; their credit stays with them."
            } else {
                "None at this difficulty: pick another."
            };
            let l = f.lay_out(msg, &Style::body(13.0, kit::subtle()), Some(iw - 32.0));
            f.put_text(&l, grid.x + (grid.w - l.width) / 2.0, grid.y + (grid.h - l.height) / 2.0);
        }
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
