//! Notes on the drawing, in every workspace: pins left on the canvas (right-click › Add a
//! note here, or Review's Comment), each on its frame or on the whole project; replies;
//! done (resolved, greyed) or open again; the Notes window listing them all, a click
//! jumping to one. Review keeps its own panel of them, and its menus work through here.
//!
//! Kept in the project (`extra.notes`), never in the drawing or its exports. Drawing
//! together, each app sends its whole list to the others (a direct message `{k: "notes"}`,
//! when it changes and when someone joins) and takes in theirs by each note's id, the
//! latest change winning; deleted notes' ids go along so they stay deleted.

use std::hash::BuildHasher;

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};
use serde_json::{Value, json};

use crate::shell::kit;
use crate::shell::panel::{HEAD_H, window_head};
use crate::state::{Action, Note, Reply, State};

/// View's items: the Notes window, and the pins on the canvas (✓ while they show).
pub const ITEM: &str = "Notes…";
pub const PINS: &str = "Note pins";
/// Review's canvas menu's item, and View's (every workspace): click where it goes.
pub const ADD_HERE: &str = "Add a note here";
pub const ADD: &str = "Add a note";
/// The most notes a project keeps, replies a note keeps, and characters a text keeps.
pub const MAX_NOTES: usize = 500;
pub const MAX_REPLIES: usize = 100;
pub const MAX_TEXT: usize = 2000;
const W: f32 = 440.0;

/// The Notes window's state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NotesUi {
    pub open: bool,
    /// the note being replied to, and the reply typed so far
    pub reply_to: Option<usize>,
    pub draft: String,
    /// done ones listed too
    pub show_done: bool,
    /// deleted notes' ids (drawing together: they stay deleted)
    pub gone: Vec<u64>,
    /// the note being left goes on every frame
    pub whole: bool,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn new_id() -> u64 {
    std::collections::hash_map::RandomState::new().hash_one((now_ms(), std::process::id()))
}

/// Who's writing: the name drawing together uses, else "You".
pub fn author(s: &State) -> String {
    let n = s.settings.share_name.trim();
    if n.is_empty() {
        "You".into()
    } else {
        n.chars().take(40).collect()
    }
}

/// A new note by this person.
pub fn new_note(s: &State, text: &str, frame: u32, at: Option<(f32, f32)>, whole: bool) -> Note {
    let t = now_ms();
    Note {
        author: author(s),
        text: text.trim().chars().take(MAX_TEXT).collect(),
        frame,
        colour: krayumi_ui::theme::current().coral,
        resolved: false,
        at,
        whole,
        id: new_id(),
        time: t,
        edited: t,
        replies: Vec::new(),
    }
}

/// Whether note `n` shows on frame `frame`.
pub fn shows_on(n: &Note, frame: u32) -> bool {
    n.whole || n.frame == frame
}

pub fn add(s: &mut State, n: Note) {
    if s.notes.len() < MAX_NOTES && !n.text.is_empty() {
        s.notes.push(n);
        s.project.unsaved = true;
    }
}

pub fn reply(s: &mut State, i: usize, text: &str) {
    let text: String = text.trim().chars().take(MAX_TEXT).collect();
    let who = author(s);
    let Some(n) = s.notes.get_mut(i) else {
        return;
    };
    if text.is_empty() || n.replies.len() >= MAX_REPLIES {
        return;
    }
    let t = now_ms();
    n.replies.push(Reply {
        author: who,
        text,
        time: t,
    });
    n.edited = t;
    s.project.unsaved = true;
}

/// Done, or open again.
pub fn resolve(s: &mut State, i: usize) {
    if let Some(n) = s.notes.get_mut(i) {
        n.resolved = !n.resolved;
        n.edited = now_ms();
        s.project.unsaved = true;
    }
}

pub fn delete(s: &mut State, i: usize) {
    if i < s.notes.len() {
        let n = s.notes.remove(i);
        if n.id != 0 && !s.notes_ui.gone.contains(&n.id) {
            s.notes_ui.gone.push(n.id);
        }
        s.notes_ui.reply_to = None;
        s.panel.note = None;
        s.project.unsaved = true;
    }
}

/// A note as text, to paste anywhere.
pub fn as_text(s: &State, i: usize) -> Option<String> {
    let n = s.notes.get(i)?;
    let place = if n.whole {
        "the whole project".to_string()
    } else {
        format!("frame {}", n.frame + 1)
    };
    let mut t = format!(
        "{} · note {} on {place} · {}: {}",
        s.project.name,
        i + 1,
        n.author,
        n.text
    );
    for r in &n.replies {
        t.push_str(&format!("\n  {}: {}", r.author, r.text));
    }
    Some(t)
}

/// A note menu's item (Review's panel): Reply, Resolve, Copy link, Delete. Whether it was one.
pub fn menu(s: &mut State, item: &str, i: usize) -> bool {
    match item {
        "Reply" => {
            s.notes_ui.open = true;
            s.notes_ui.reply_to = Some(i);
            s.notes_ui.draft.clear();
        }
        "Resolve" | "Open again" => resolve(s, i),
        "Copy link" => s.copy_text = as_text(s, i),
        "Delete" => delete(s, i),
        _ => return false,
    }
    true
}

/// A canvas menu's item about notes (every workspace's menu, and Review's). Whether it
/// was one.
pub fn canvas_item(s: &mut State, item: &str) -> bool {
    match item {
        ADD_HERE | ADD => {
            s.panel.commenting = true;
            s.panel.comment_at = None;
            s.settings.note_pins = true;
        }
        "Hide note pins" | "Show note pins" => s.settings.note_pins = !s.settings.note_pins,
        "Copy a link to this frame" => {
            s.copy_text = Some(format!(
                "{} · {} · frame {}",
                s.project.name,
                s.cut_name,
                s.frame + 1
            ));
        }
        _ => return false,
    }
    true
}

// ---- the file and the wire ----

fn reply_json(r: &Reply) -> Value {
    json!({"author": r.author, "text": r.text, "time": r.time})
}

/// The extra fields a note keeps beyond Review's first ones (`files::notes_json`).
pub fn more_json(n: &Note) -> Vec<(&'static str, Value)> {
    vec![
        ("whole", json!(n.whole)),
        ("id", json!(n.id.to_string())),
        ("time", json!(n.time)),
        ("edited", json!(n.edited)),
        (
            "replies",
            Value::Array(n.replies.iter().map(reply_json).collect()),
        ),
    ]
}

/// …and read back (missing: as an older file had them).
pub fn more_from(v: &Value, n: &mut Note) {
    n.whole = v.get("whole").and_then(Value::as_bool).unwrap_or(false);
    n.id = v
        .get("id")
        .and_then(|x| x.as_str().and_then(|s| s.parse().ok()).or(x.as_u64()))
        .unwrap_or(0);
    n.time = v.get("time").and_then(Value::as_u64).unwrap_or(0);
    n.edited = v.get("edited").and_then(Value::as_u64).unwrap_or(n.time);
    n.text = n.text.chars().take(MAX_TEXT).collect();
    n.replies = v
        .get("replies")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .take(MAX_REPLIES)
                .filter_map(|r| {
                    Some(Reply {
                        author: r.get("author")?.as_str()?.chars().take(40).collect(),
                        text: r.get("text")?.as_str()?.chars().take(MAX_TEXT).collect(),
                        time: r.get("time").and_then(Value::as_u64).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
}

/// Every note with an id (one made before notes had them gets one now).
pub fn give_ids(s: &mut State) {
    for n in &mut s.notes {
        if n.id == 0 {
            n.id = new_id();
        }
    }
}

/// What goes to the others drawing together.
pub fn wire(s: &State) -> Value {
    json!({
        "k": "notes",
        "notes": crate::shell::engine::files::notes_json(&s.notes),
        "gone": s.notes_ui.gone.iter().map(|g| g.to_string()).collect::<Vec<_>>(),
    })
}

/// Another app's list (None: not one).
pub fn from_wire(v: &Value) -> Option<(Vec<Note>, Vec<u64>)> {
    if v.get("k").and_then(Value::as_str) != Some("notes") {
        return None;
    }
    let notes: Vec<Note> = crate::shell::engine::files::notes_from(v)
        .into_iter()
        .filter(|n| n.id != 0)
        .take(MAX_NOTES)
        .collect();
    let gone = v
        .get("gone")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|g| g.as_str()?.parse().ok())
                .take(10_000)
                .collect()
        })
        .unwrap_or_default();
    Some((notes, gone))
}

/// Another app's list taken in: new notes added, changed ones (a later edit) taken, deleted
/// ones gone. Whether anything here changed.
pub fn merge(s: &mut State, theirs: Vec<Note>, gone: Vec<u64>) -> bool {
    let mut changed = false;
    for g in gone {
        if !s.notes_ui.gone.contains(&g) {
            s.notes_ui.gone.push(g);
        }
    }
    let before = s.notes.len();
    let gone = s.notes_ui.gone.clone();
    s.notes.retain(|n| !gone.contains(&n.id));
    changed |= s.notes.len() != before;
    for n in theirs {
        if gone.contains(&n.id) {
            continue;
        }
        let room = s.notes.len() < MAX_NOTES;
        match s.notes.iter_mut().find(|m| m.id == n.id) {
            Some(m) if n.edited > m.edited => {
                *m = n;
                changed = true;
            }
            Some(_) => {}
            None if room => {
                s.notes.push(n);
                changed = true;
            }
            None => {}
        }
    }
    changed
}

// ---- the Notes window ----

fn ago(ms: u64) -> String {
    if ms == 0 {
        return String::new();
    }
    let secs = now_ms().saturating_sub(ms) / 1000;
    match secs {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=86_399 => format!("{} h ago", secs / 3600),
        _ => format!("{} days ago", secs / 86_400),
    }
}

/// Goes to note `i`: its frame, and the view on its place.
fn jump(s: &mut State, i: usize, card: Rect) {
    let Some(n) = s.notes.get(i) else {
        return;
    };
    if !n.whole {
        s.actions.push(Action::GoToFrame(n.frame));
    }
    if let Some(at) = n.at {
        s.view.centre_on(card.inset(12.0), at);
    }
    s.panel.note = Some(i);
}

pub fn window(f: &mut Frame, card: Rect, s: &mut State) {
    if !s.notes_ui.open || s.home.shown {
        return;
    }
    let ui = crate::shell::corners::clear_of(card);
    let key = "notes/body/height";
    let content = f.value(key, 400.0);
    let h = (content + 48.0 + HEAD_H)
        .min(kit::card_room(f))
        .clamp(200.0, 640.0);
    let y = kit::card_top(f, ui).min(f.window().bottom() - 8.0 - h);
    let rect = Rect::new(ui.right() - W - 16.0, y, W, h);
    let rect = crate::shell::corners::clear_of_cards(rect, s);
    let mut close = false;
    let mut acts: Vec<(usize, &'static str)> = Vec::new();
    let mut post: Option<(usize, String)> = None;
    let notes = s.notes.clone();
    let show_done = s.notes_ui.show_done;
    let reply_to = s.notes_ui.reply_to;
    let mut draft = std::mem::take(&mut s.notes_ui.draft);
    let mut toggle_done = false;
    let picked = s.panel.note;
    let frame = s.frame;
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
        f.name_rect("window/Notes", rect);
        f.name_rect("notes-window", rect);
        kit::card_seen(rect);
        kit::glass(f, rect, kit::WINDOW_RADIUS);
        let (inner, shut) = window_head(f, rect, "Notes", "notes/close");
        close |= shut || kit::esc(f);
        let line = rect.y + 24.0;
        let open = notes.iter().filter(|n| !n.resolved).count();
        let head = f.lay_out("Notes", &Style::display(24.0, t.ink).weight(800), None);
        let sub = f.lay_out(
            &format!("{open} open · {} in all", notes.len()),
            &Style::body(12.0, kit::subtle()).weight(600),
            None,
        );
        f.put_text(
            &sub,
            inner.x + head.width + 10.0,
            line + (36.0 - sub.height) / 2.0,
        );
        let k = if show_done {
            Kind::Secondary
        } else {
            Kind::Ghost
        };
        let dw = kit::pill_width(f, "Done too");
        let dr = Rect::new(inner.right() - 44.0 - dw, line, dw, 36.0);
        toggle_done = kit::pill(f, "notes/done-too", dr, "Done too", k, true);
        let mut measured = content;
        f.column_in(inner, 0.0, |f| {
            f.scroll_area("notes/body", inner.h, content, |f| {
                let top = f.alloc(0.0, 0.0).y;
                let mut y = top;
                // (room for the scroll bar)
                let inner = Rect::new(inner.x, inner.y, inner.w - 10.0, inner.h);
                if notes.is_empty() {
                    let l = f.lay_out(
                        "No notes yet. View › Add a note, then click where it goes on the canvas.",
                        &Style::body(13.0, kit::subtle()),
                        Some(inner.w),
                    );
                    f.put_text(&l, inner.x, y);
                    y += l.height;
                }
                for (i, n) in notes.iter().enumerate() {
                    if n.resolved && !show_done {
                        continue;
                    }
                    let place = if n.whole {
                        "whole project".to_string()
                    } else {
                        format!("frame {}", n.frame + 1)
                    };
                    let who = f.lay_out(
                        &match ago(n.time) {
                            t if t.is_empty() => format!("{} · {}", n.author, place),
                            t => format!("{} · {} · {}", n.author, place, t),
                        },
                        &Style::body(12.0, kit::subtle()).weight(600),
                        Some(inner.w - 44.0),
                    );
                    let fg = if n.resolved { kit::subtle() } else { t.ink };
                    let text = f.lay_out(&n.text, &Style::body(13.0, fg), Some(inner.w - 44.0));
                    let replies: Vec<_> = n
                        .replies
                        .iter()
                        .map(|r| {
                            f.lay_out(
                                &format!("{}: {}", r.author, r.text),
                                &Style::body(12.0, t.ink),
                                Some(inner.w - 60.0),
                            )
                        })
                        .collect();
                    let rh: f32 = replies.iter().map(|l| l.height + 4.0).sum();
                    let replying = reply_to == Some(i);
                    let bh = 10.0
                        + who.height
                        + 4.0
                        + text.height
                        + 6.0
                        + rh
                        + 34.0
                        + if replying { 40.0 } else { 0.0 }
                        + 8.0;
                    let r = Rect::new(inner.x, y, inner.w, bh);
                    let res = f.interact(id(&format!("notes/item/{i}")), r);
                    let here = shows_on(n, frame);
                    let bg = if picked == Some(i) {
                        kit::well()
                    } else if res.hovered {
                        alpha(kit::well(), 0.6)
                    } else {
                        [0.0; 4]
                    };
                    f.put(Quad::rect(r.x, r.y, r.w, r.h, bg).radius(14.0));
                    let c = if n.resolved {
                        alpha(n.colour, 0.35)
                    } else {
                        n.colour
                    };
                    f.put(Quad::rect(r.x + 8.0, r.y + 10.0, 26.0, 26.0, c).radius(13.0));
                    let num = f.lay_out(
                        &(i + 1).to_string(),
                        &Style::body(12.0, t.card).weight(700),
                        None,
                    );
                    f.put_text(
                        &num,
                        r.x + 8.0 + (26.0 - num.width) / 2.0,
                        r.y + 10.0 + (26.0 - num.height) / 2.0,
                    );
                    let tx = r.x + 44.0;
                    let mut ty = r.y + 10.0;
                    f.put_text(&who, tx, ty);
                    ty += who.height + 4.0;
                    f.put_text(&text, tx, ty);
                    ty += text.height + 6.0;
                    for l in &replies {
                        f.put(Quad::rect(tx, ty, 2.0, l.height, t.line));
                        f.put_text(l, tx + 10.0, ty);
                        ty += l.height + 4.0;
                    }
                    if res.clicked {
                        acts.push((i, "jump"));
                    }
                    f.row_in(Rect::new(tx - 6.0, ty, r.right() - tx, 30.0), 2.0, |f| {
                        if (!here || n.at.is_some())
                            && f.button(&format!("notes/go/{i}"), "Show", Kind::Ghost)
                                .clicked
                        {
                            acts.push((i, "jump"));
                        }
                        if f.button(&format!("notes/reply/{i}"), "Reply", Kind::Ghost)
                            .clicked
                        {
                            acts.push((i, "reply"));
                        }
                        let done = if n.resolved { "Open again" } else { "Done" };
                        if f.button(&format!("notes/done/{i}"), done, Kind::Ghost)
                            .clicked
                        {
                            acts.push((i, "resolve"));
                        }
                        if f.button(&format!("notes/delete/{i}"), "Delete", Kind::Ghost)
                            .clicked
                        {
                            acts.push((i, "delete"));
                        }
                    });
                    ty += 34.0;
                    if replying {
                        f.row_in(Rect::new(tx, ty, r.right() - tx - 8.0, 34.0), 6.0, |f| {
                            f.text_field(
                                "notes/reply-text",
                                &mut draft,
                                "Write a reply",
                                r.right() - tx - 90.0,
                            );
                            if f.button("notes/post", "Post", Kind::Primary).clicked {
                                post = Some((i, draft.clone()));
                            }
                        });
                        if f.has_focus("notes/reply-text") && f.take_key("Return", false) {
                            post = Some((i, draft.clone()));
                        }
                    }
                    y += bh + 6.0;
                }
                let _ = f.alloc(0.0, y - top);
                measured = y - top;
            });
        });
        if (measured - content).abs() > 0.5 {
            f.set_value(key, measured);
            f.again_at(std::time::Instant::now());
        }
    });
    s.notes_ui.draft = draft;
    if toggle_done {
        s.notes_ui.show_done = !s.notes_ui.show_done;
    }
    if let Some((i, text)) = post {
        reply(s, i, &text);
        s.notes_ui.draft.clear();
        s.notes_ui.reply_to = None;
        f.unfocus();
    }
    // (deleting last: the numbers of the others don't move under the rest)
    acts.sort_by_key(|a| (a.1 == "delete", std::cmp::Reverse(a.0)));
    for (i, what) in acts {
        match what {
            "jump" => jump(s, i, card),
            "reply" => {
                s.notes_ui.reply_to = Some(i);
                s.notes_ui.draft.clear();
                f.focus("notes/reply-text", 0);
            }
            "resolve" => resolve(s, i),
            _ => delete(s, i),
        }
    }
    if close || (!f.typing() && f.take_key("Escape", false)) {
        s.notes_ui.open = false;
        s.notes_ui.reply_to = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        let mut s = State::blank(Default::default());
        s.settings.share_name = "Ana".into();
        s
    }

    #[test]
    fn notes_get_replies_are_done_and_go() {
        let mut s = state();
        let n = new_note(&s, "  Arm too long  ", 4, Some((10.0, 20.0)), false);
        assert_eq!(
            (n.author.as_str(), n.text.as_str()),
            ("Ana", "Arm too long")
        );
        assert!(n.id != 0 && n.time > 0);
        add(&mut s, n);
        reply(&mut s, 0, "Fixed on 5");
        assert_eq!(s.notes[0].replies[0].text, "Fixed on 5");
        resolve(&mut s, 0);
        assert!(s.notes[0].resolved);
        assert!(menu(&mut s, "Copy link", 0));
        assert!(s.copy_text.as_deref().unwrap().contains("Arm too long"));
        let id = s.notes[0].id;
        assert!(menu(&mut s, "Delete", 0));
        assert!(s.notes.is_empty());
        assert_eq!(s.notes_ui.gone, [id]);
    }

    #[test]
    fn a_whole_project_note_shows_on_every_frame() {
        let s = state();
        let a = new_note(&s, "Keep the line weight even", 0, None, true);
        let b = new_note(&s, "Blink here", 7, None, false);
        assert!(shows_on(&a, 0) && shows_on(&a, 99));
        assert!(shows_on(&b, 7) && !shows_on(&b, 8));
    }

    #[test]
    fn two_apps_lists_merge_by_id_the_latest_change_winning() {
        let mut here = state();
        let mut there = state();
        there.settings.share_name = "Ben".into();
        let n = new_note(&here, "One", 0, None, false);
        add(&mut here, n);
        let n = new_note(&there, "Two", 1, None, false);
        add(&mut there, n);
        // theirs comes over the wire
        let (n, g) = from_wire(&wire(&there)).unwrap();
        assert!(merge(&mut here, n, g));
        assert_eq!(here.notes.len(), 2);
        // they reply to one; it comes again, later: taken
        let (n, g) = from_wire(&wire(&here)).unwrap();
        merge(&mut there, n, g);
        std::thread::sleep(std::time::Duration::from_millis(2));
        reply(&mut there, 0, "Agreed");
        let (n, g) = from_wire(&wire(&there)).unwrap();
        assert!(merge(&mut here, n, g));
        let two = here.notes.iter().find(|x| x.text == "Two").unwrap();
        assert_eq!(two.replies.len(), 1);
        // an older copy doesn't undo it
        let (mut n, g) = from_wire(&wire(&there)).unwrap();
        for x in &mut n {
            x.replies.clear();
            x.edited = 1;
        }
        assert!(!merge(&mut here, n, g));
        // deleted there: gone here too, and it doesn't come back
        delete(&mut there, 0);
        let (n, g) = from_wire(&wire(&there)).unwrap();
        assert!(merge(&mut here, n, g));
        assert_eq!(here.notes.len(), 1);
        let (n, g) = from_wire(&wire(&here)).unwrap();
        merge(&mut there, n, g);
        assert_eq!(there.notes.len(), 1);
        // not a notes message: nothing
        assert!(from_wire(&json!({"k": "chat", "text": "hi"})).is_none());
    }

    #[test]
    fn the_file_keeps_replies_and_ids() {
        let mut s = state();
        let n = new_note(&s, "Hold 4 frames", 3, None, true);
        add(&mut s, n);
        reply(&mut s, 0, "OK");
        let v = json!({"notes": crate::shell::engine::files::notes_json(&s.notes)});
        let back = crate::shell::engine::files::notes_from(&v);
        assert_eq!(back, s.notes);
    }
}
