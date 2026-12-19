//! The Actions card (File → Actions…), as the current app's: record the filters and
//! adjustments applied, then play an action back on the layer or on each of its drawings
//! through the cut, or on every picture in a folder (#404); give one a key that plays it;
//! delete one.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use std::cell::RefCell;

use crate::shell::dialog::{self, Asked};
use crate::shell::engine::actions::{self, DELETE, ON_FOLDER, PLAY, PLAY_EACH, RECORD, STOP};
use crate::shell::kit;
use crate::state::{Action, State};

thread_local! {
    /// The folder asked for, and which action it's for.
    static ASKED: RefCell<Option<(usize, Asked)>> = const { RefCell::new(None) };
}

/// A folder answered: the action played on it. A folder run finished: its note.
fn poll(f: &mut Frame, s: &mut State) {
    let got = ASKED.with(|x| {
        let mut x = x.borrow_mut();
        let (i, a) = x.as_ref()?;
        let i = *i;
        let ans = a.answer();
        if ans.is_some() {
            *x = None;
        }
        Some((i, ans))
    });
    if let Some((i, ans)) = got {
        match ans {
            None => f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(100)),
            Some(Some(p)) => s.actions.push(Action::Other(format!(
                "{ON_FOLDER}{i} {}",
                p.to_string_lossy()
            ))),
            Some(None) => {}
        }
    }
    let running = actions::FOLDER
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|r| (r.done, r.total, r.finished)));
    match running {
        Some((_, _, true)) => {
            if let Some(n) = actions::folder_note() {
                s.project.note = n;
            }
        }
        Some((done, total, false)) => {
            s.project.note = format!("Playing the action on the folder: {done} of {total}…");
            f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(250));
        }
        None => {}
    }
}

const W: f32 = 360.0;
const PAD: f32 = 16.0;

/// The key pressed for the action waiting for one: given it, or why not (Esc stops).
fn take_key(s: &mut State) {
    let (Some(i), Some((name, ctrl, shift, alt))) = (s.actions_key, s.actions_key_pressed.take())
    else {
        return;
    };
    if name == "Escape" {
        s.actions_key = None;
        return;
    }
    let Some(combo) = crate::shell::shortcuts::combo_of(&name, ctrl, shift, alt) else {
        return;
    };
    match actions::key_refused(&s.settings.keys, &s.settings.actions, i, &combo) {
        Some(why) => s.project.note = why,
        None => {
            if let Some(a) = s.settings.actions.get_mut(i) {
                a.key = combo.clone();
                s.project.note = format!("{combo} plays {} now.", a.name);
                crate::shell::tour::did(s, "actions:key-set");
            }
            s.actions_key = None;
        }
    }
}

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    poll(f, s);
    if !s.actions_ui {
        s.actions_key = None;
        return;
    }
    take_key(s);
    if s.actions_key.is_some_and(|i| i >= s.settings.actions.len()) {
        s.actions_key = None;
    }
    let n = s.settings.actions.len();
    let h = 150.0 + n as f32 * 168.0;
    let waiting = s.actions_key;
    let mut key_for: Option<usize> = None;
    let mut unkey: Option<usize> = None;
    let mut folder_for: Option<usize> = None;
    let win = f.window();
    let y = (card.y + 70.0).min(win.bottom() - h - 8.0).max(win.y + 8.0);
    let rect = Rect::new(card.right() - W - 16.0, y, W, h);
    let mut push: Vec<String> = Vec::new();
    let mut close = false;
    let recording = s.actions_rec.as_ref().map(Vec::len);
    let names: Vec<(String, usize, String)> = s
        .settings
        .actions
        .iter()
        .map(|a| (a.name.clone(), a.steps.len(), a.key.clone()))
        .collect();
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
        f.name_rect("window/Actions", rect);
        f.put(
            Quad::rect(
                rect.x + 2.0,
                rect.y + 8.0,
                rect.w,
                rect.h,
                alpha(t.ink, 0.14),
            )
            .radius(22.0)
            .shadow(18.0),
        );
        f.put(
            Quad::rect(rect.x, rect.y, rect.w, rect.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        f.column_in(rect.inset(PAD), 8.0, |f| {
            f.heading("Actions");
            let note = match recording {
                Some(k) => format!(
                    "Recording: {k} step{} so far",
                    if k == 1 { "" } else { "s" }
                ),
                None => "Record the filters and adjustments you apply, then play them back.".into(),
            };
            let l = f.lay_out(
                &note,
                &Style::body(13.0, kit::subtle()),
                Some(W - 2.0 * PAD),
            );
            let r = f.alloc(0.0, l.height);
            f.put_text(&l, r.x, r.y);
            f.row(36.0, |f| {
                if recording.is_some() {
                    if f.button("actions/stop", "Stop and keep", Kind::Primary)
                        .clicked
                    {
                        push.push(STOP.into());
                    }
                } else if f.button("actions/record", "Record", Kind::Primary).clicked {
                    push.push(RECORD.into());
                }
                if f.button("actions/close", "Close", Kind::Secondary).clicked
                    || crate::shell::kit::esc(f)
                {
                    close = true;
                }
            });
            for (i, (name, steps, key)) in names.iter().enumerate() {
                let l = f.lay_out(
                    &format!(
                        "{name} · {steps} step{}",
                        if *steps == 1 { "" } else { "s" }
                    ),
                    &Style::body(13.0, t.ink).weight(700),
                    None,
                );
                let r = f.alloc(0.0, l.height);
                f.put_text(&l, r.x, r.y);
                f.row(34.0, |f| {
                    if f.button(&format!("actions/play-{i}"), "Play", Kind::Secondary)
                        .clicked
                    {
                        push.push(format!("{PLAY}{i}"));
                    }
                    if f.button(
                        &format!("actions/each-{i}"),
                        "On every drawing",
                        Kind::Secondary,
                    )
                    .clicked
                    {
                        push.push(format!("{PLAY_EACH}{i}"));
                    }
                    if f.button(&format!("actions/delete-{i}"), "Delete", Kind::Ghost)
                        .clicked
                    {
                        push.push(format!("{DELETE}{i}"));
                    }
                });
                // every picture in a folder, saved in a folder of their own inside it
                if f.button(
                    &format!("actions/folder-{i}"),
                    "On a folder of pictures…",
                    Kind::Secondary,
                )
                .clicked
                {
                    folder_for = Some(i);
                }
                // a key that plays it on the layer
                f.row(34.0, |f| {
                    let label = if waiting == Some(i) {
                        "Press a key… (Esc stops)".to_string()
                    } else if key.is_empty() {
                        "Give it a key…".to_string()
                    } else {
                        format!("Key: {key}")
                    };
                    if f.button(&format!("actions/key-{i}"), &label, Kind::Secondary)
                        .clicked
                    {
                        key_for = Some(i);
                    }
                    if !key.is_empty()
                        && f.button(&format!("actions/unkey-{i}"), "No key", Kind::Ghost)
                            .clicked
                    {
                        unkey = Some(i);
                    }
                });
            }
        });
    });
    s.actions.extend(push.into_iter().map(Action::Other));
    if let Some(i) = key_for {
        s.actions_key = if waiting == Some(i) { None } else { Some(i) };
        s.actions_key_pressed = None;
    }
    if let Some(i) = unkey
        && let Some(a) = s.settings.actions.get_mut(i)
    {
        a.key.clear();
    }
    if let Some(i) = folder_for
        && ASKED.with(|x| x.borrow().is_none())
    {
        let a = dialog::ask_folder("A folder of pictures to play the action on");
        ASKED.with(|x| *x.borrow_mut() = Some((i, a)));
    }
    if close {
        s.actions_ui = false;
    }
}
