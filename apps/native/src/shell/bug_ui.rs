//! Report a bug: the small bug button in the top-right corner (the studio's header and the
//! start page) and its window. What's typed goes to the website, which files it as a GitHub
//! issue and tells the owner (`crate::bug_report`). Made in the design's language as the
//! app's other windows are: a white card, the display face for its title, ink labels, quiet
//! notes, the coral main action.

use std::time::{Duration, Instant};

use krayumi_gpu::Quad;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::bug_report::{self, Outcome, Report, Sending};
use crate::shell::kit::{self, subtle};
use crate::state::State;

/// The bug (the design's line icons: a 24 × 24 box, 2 px lines): a round body with a
/// seam, a head, feelers and three legs a side.
pub const BUG: &str = "M8 11a4 4 0 0 1 8 0v3a4 4 0 0 1-8 0Z M12 11v7 M9.5 7.5a2.5 2.5 0 0 1 5 0 M10.5 5.3 9 3.5 M13.5 5.3 15 3.5 M8 12.5H4.5 M16 12.5h3.5 M8.6 9 5.5 7.5 M15.4 9l3.1-1.5 M8.6 16.5 5.5 18.5 M15.4 16.5l3.1 2";

/// The window's size.
const SIZE: (f32, f32) = (600.0, 760.0);
/// …and once the report is in.
const DONE_SIZE: (f32, f32) = (560.0, 300.0);
const NAME: &str = "dialog/bug";

/// The window's state (in [`State::bug`]).
#[derive(Debug, Clone, Default)]
pub struct BugUi {
    pub open: bool,
    was: bool,
    pub title: String,
    pub what: String,
    pub steps: String,
    /// send the app's details with it (on unless turned off)
    pub leave_out_details: bool,
    /// send the app's log with it (off unless turned on)
    pub attach_log: bool,
    /// what of the log goes, as the window shows it (read when it's turned on)
    log_shown: Option<String>,
    /// on its way
    pub sending: Option<Sending>,
    /// how the last one went (the window then thanks, or says why)
    pub outcome: Option<Outcome>,
    /// the window's size at the last pass (for the details)
    pub screen: (f32, f32),
    /// how reports are sent: the network (None), or a check's stand-in
    pub send_with: Option<fn(&str, &Report) -> Outcome>,
    /// where the fields (title, what happened, steps) and Send were at the last pass
    pub fields: [Rect; 3],
    pub send_at: Rect,
}

impl BugUi {
    /// Opens the window (a fresh form after a report went in).
    pub fn show(&mut self) {
        if matches!(self.outcome, Some(Outcome::Filed { .. } | Outcome::Kept)) {
            self.clear();
        }
        self.open = true;
    }

    fn clear(&mut self) {
        self.title.clear();
        self.what.clear();
        self.steps.clear();
        self.outcome = None;
    }
}

/// The report as typed, with the details unless they're left out.
pub fn report(s: &State) -> Report {
    let b = &s.bug;
    Report {
        title: b.title.trim().to_string(),
        what: b.what.trim().to_string(),
        steps: b.steps.trim().to_string(),
        app: if b.leave_out_details {
            Default::default()
        } else {
            details(s)
        },
        // (read from disk only as it's sent: see `window`)
        log: String::new(),
    }
}

/// What the window says of the log it would send: how much, and its newest lines.
fn log_note(log: &str) -> String {
    if log.trim().is_empty() {
        return "There's nothing in the log yet.".into();
    }
    let lines: Vec<&str> = log.lines().filter(|l| !l.starts_with("== ")).collect();
    let newest = lines[lines.len().saturating_sub(3)..]
        .iter()
        .map(|l| l.trim())
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "What Krayumi noted this run and the last ({} lines: warnings, slow moments, what failed; never your drawings or files). The newest:\n{newest}",
        lines.len()
    )
}

fn details(s: &State) -> std::collections::BTreeMap<String, String> {
    let tool = format!("{:?}", s.tool);
    let workspace = if s.home.shown {
        "Start page"
    } else {
        s.workspace.name()
    };
    bug_report::details(workspace, &tool, s.bug.screen)
}

/// The bug button at `rect` (44 × 44, as the header's Undo and Redo): opens the window.
pub fn button(f: &mut Frame, rect: Rect, s: &mut State) {
    let t = f.theme();
    let name = "bug/button";
    let res = f.interact(id(name), rect);
    let bg = if res.held || s.bug.open {
        t.pressed
    } else if res.hovered {
        t.tablist
    } else {
        t.card
    };
    f.put(Quad::rect(rect.x, rect.y, rect.w, rect.h, bg).radius(14.0));
    f.icon(BUG, rect.x + 12.0, rect.y + 12.0, 20.0, t.ink);
    if res.hovered {
        f.tooltip(id(name), "Report a bug", rect);
    }
    if res.clicked {
        s.bug.show();
    }
}

/// The window, while it's open (drawn over everything, with the app's other windows).
pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    s.bug.screen = (win.w, win.h);
    // the answer, once it's in
    if let Some(o) = s.bug.sending.as_ref().and_then(Sending::outcome) {
        s.bug.sending = None;
        s.bug.outcome = Some(o);
    } else if s.bug.sending.is_some() {
        f.again_at(Instant::now() + Duration::from_millis(150));
    }
    // what goes with the report, as it will read
    let d = details(s);
    let details_line = [
        "version",
        "platform",
        "os",
        "desktop",
        "screen",
        "workspace",
        "tool",
    ]
    .iter()
    .filter_map(|k| d.get(*k).cloned())
    .collect::<Vec<_>>()
    .join(" · ");
    let ready = report(s).ready();
    let mut open = s.bug.open;
    let mut was = s.bug.was;
    let b = &mut s.bug;
    let mut send = false;
    let mut done = false;
    // (the thanks and the saved-for-later note need a smaller card than the form)
    let size = if matches!(b.outcome, Some(Outcome::Filed { .. } | Outcome::Kept)) {
        DONE_SIZE
    } else {
        SIZE
    };
    kit::modal(
        f,
        NAME,
        &mut open,
        &mut was,
        win,
        size,
        "Report a bug",
        |f| {
            let t = f.theme();
            match &b.outcome {
                Some(Outcome::Filed {
                    number,
                    url,
                    priority,
                }) => {
                    f.alloc(0.0, 4.0);
                    kit::text(f, "Thanks! Your report is in.", 17.0, t.ink, 700);
                    // (a subscriber's: priority support, S17-T11)
                    if *priority {
                        kit::text(
                            f,
                            "As a subscriber, yours is marked priority: it's looked at first.",
                            13.0,
                            t.ink,
                            600,
                        );
                    }
                    let line = if *number > 0 {
                        format!("It's issue #{number} on GitHub, where you can follow it: {url}")
                    } else {
                        "It's on GitHub now.".to_string()
                    };
                    kit::text(f, &line, 13.0, subtle(), 500);
                    f.alloc(0.0, 8.0);
                    done = kit::button(f, "dialog/bug/done", "Done", Kind::Primary, true);
                    return;
                }
                Some(Outcome::Kept) => {
                    f.alloc(0.0, 4.0);
                    kit::text(f, "Saved to send later.", 17.0, t.ink, 700);
                    kit::text(
                        f,
                        "Krayumi couldn't reach the website just now. Your report is kept on this computer and sent the next time Krayumi starts.",
                        13.0,
                        subtle(),
                        500,
                    );
                    f.alloc(0.0, 8.0);
                    done = kit::button(f, "dialog/bug/done", "Done", Kind::Primary, true);
                    return;
                }
                _ => {}
            }
            kit::text(
                f,
                "Something not working as it should? Tell us what happened and we'll look into it.",
                14.0,
                subtle(),
                500,
            );
            let w = f.remaining().w;
            f.alloc(0.0, 2.0);
            kit::text(f, "Title", 13.0, t.ink, 700);
            let at = f.remaining();
            b.fields[0] = Rect::new(at.x, at.y, w, t.control_height);
            f.text_field(
                "dialog/bug/title",
                &mut b.title,
                "In a few words, e.g. “Undo skips a stroke”",
                w,
            );
            kit::text(f, "What happened", 13.0, t.ink, 700);
            let at = f.remaining();
            b.fields[1] = Rect::new(at.x, at.y, w, 120.0);
            f.text_area(
                "dialog/bug/what",
                &mut b.what,
                "What you did, what you expected, and what happened instead",
                w,
                120.0,
            );
            kit::text(
                f,
                "How to make it happen again (if you know)",
                13.0,
                t.ink,
                700,
            );
            let at = f.remaining();
            b.fields[2] = Rect::new(at.x, at.y, w, 84.0);
            f.text_area(
                "dialog/bug/steps",
                &mut b.steps,
                "1. Open a project…\n2. …",
                w,
                84.0,
            );
            let mut include = !b.leave_out_details;
            f.toggle(
                "dialog/bug/details",
                "Include the app's details",
                &mut include,
            );
            b.leave_out_details = !include;
            if include {
                kit::text(f, &details_line, 12.0, subtle(), 500);
            }
            f.toggle("dialog/bug/log", "Attach the app's log", &mut b.attach_log);
            if b.attach_log {
                let shown = b
                    .log_shown
                    .get_or_insert_with(|| log_note(&crate::applog::for_report()));
                kit::text(f, shown, 12.0, subtle(), 500);
            } else {
                b.log_shown = None;
            }
            kit::text(
                f,
                "Reports are public on GitHub, so please leave out anything private.",
                12.0,
                subtle(),
                500,
            );
            if let Some(Outcome::Refused(why)) = &b.outcome {
                kit::text(f, why, 13.0, t.coral, 600);
            }
            // Cancel and Send, at the right
            let row = f.alloc(0.0, 44.0);
            let sending = b.sending.is_some();
            let send_text = if sending { "Sending…" } else { "Send report" };
            let sw = kit::pill_width(f, send_text);
            let cw = kit::pill_width(f, "Cancel");
            let sr = Rect::new(row.right() - sw, row.y, sw, 44.0);
            let cr = Rect::new(sr.x - 10.0 - cw, row.y, cw, 44.0);
            b.send_at = sr;
            if kit::pill(
                f,
                "dialog/bug/cancel",
                cr,
                "Cancel",
                Kind::Secondary,
                !sending,
            ) {
                done = true;
            }
            let ok = ready.is_ok() && !sending;
            if kit::pill(f, "dialog/bug/send", sr, send_text, Kind::Primary, ok) {
                send = true;
            }
            if let Err(why) = ready
                && !(b.title.is_empty() && b.what.is_empty())
            {
                let l = f.lay_out(
                    why,
                    &krayumi_ui::text::Style::body(12.0, subtle()).weight(500),
                    None,
                );
                f.put_text(&l, row.x, row.y + (row.h - l.height) / 2.0);
            }
        },
    );
    if send {
        let mut r = report(s);
        if s.bug.attach_log {
            r.log = crate::applog::for_report();
            r = bug_report::fit(r);
        }
        let how = s.bug.send_with.unwrap_or(bug_report::send);
        s.bug.outcome = None;
        s.bug.sending = Some(Sending::start(r, how));
        f.unfocus();
    }
    if done {
        open = false;
        was = false;
        f.close();
        if matches!(s.bug.outcome, Some(Outcome::Filed { .. } | Outcome::Kept)) {
            s.bug.clear();
        }
    }
    s.bug.open = open;
    s.bug.was = was;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::header::harness::{Harness, W};

    fn filed(_: &str, r: &Report) -> Outcome {
        assert_eq!(r.title, "Undo skips a stroke");
        assert!(r.app.contains_key("version"), "details on by default");
        Outcome::Filed {
            number: 777,
            url: "https://github.com/o/r/issues/777".into(),
            priority: false,
        }
    }

    fn kept(_: &str, r: &Report) -> Outcome {
        assert!(r.app.is_empty(), "details left out");
        Outcome::Kept
    }

    fn pass_all(h: &mut Harness) {
        let s = &mut h.s;
        h.ui.pass(&mut h.r, W, 900.0, |f| {
            crate::shell::build(f, s, W, 900.0);
        });
    }

    fn click(h: &mut Harness, x: f32, y: f32) {
        h.ui.pointer_moved(x, y);
        pass_all(h);
        h.ui.pointer_button(true);
        pass_all(h);
        h.ui.pointer_button(false);
        pass_all(h);
    }

    fn type_into(h: &mut Harness, text: &str) {
        h.ui.key(krayumi_ui::ui::Key {
            name: "x".into(),
            text: Some(text.into()),
            ctrl: false,
            shift: false,
            alt: false,
        });
        pass_all(h);
    }

    /// Waits for the stand-in's answer to come back.
    fn settle(h: &mut Harness) {
        for _ in 0..100 {
            pass_all(h);
            if h.s.bug.sending.is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("no answer");
    }

    /// The bug button sits in the top-right corner, right of Export, as big as Undo.
    #[test]
    fn the_bug_button_is_top_right_and_opens_the_window() {
        let Some(mut h) = Harness::new() else { return };
        pass_all(&mut h);
        let l = h.s.header.layout;
        assert_eq!((l.bug.w, l.bug.h), (44.0, 44.0));
        assert!(l.export.right() < l.bug.x, "right of Export");
        assert!((l.bug.right() - (W - 16.0)).abs() < 0.01, "in the corner");
        assert!(l.bug.y < 40.0, "at the top");
        click(&mut h, l.bug.x + 22.0, l.bug.y + 22.0);
        assert!(h.s.bug.open, "the button opened the window");
        assert!(h.ui.overlay_open());
        h.save("bug-window");
    }

    /// Typed and sent: the report goes with the details, and the window thanks.
    #[test]
    fn a_report_is_sent_and_thanked_for() {
        let Some(mut h) = Harness::new() else { return };
        h.s.bug.send_with = Some(filed);
        pass_all(&mut h);
        h.s.bug.show();
        pass_all(&mut h);
        pass_all(&mut h);
        // nothing typed: Send can't go
        assert!(report(&h.s).ready().is_err());
        h.s.bug.title = "Undo skips a stroke".into();
        h.s.bug.what = "I drew two lines, Undo took both.".into();
        pass_all(&mut h);
        // Send: the bottom-right pill of the card
        let send = h.s.bug.send_at;
        assert!(send.w > 0.0);
        click(&mut h, send.x + send.w / 2.0, send.y + send.h / 2.0);
        // (the stand-in answers at once: it may be in already)
        assert!(
            h.s.bug.sending.is_some() || h.s.bug.outcome.is_some(),
            "Send sent it"
        );
        settle(&mut h);
        assert_eq!(
            h.s.bug.outcome,
            Some(Outcome::Filed {
                number: 777,
                url: "https://github.com/o/r/issues/777".into(),
                priority: false
            })
        );
        h.save("bug-window-thanks");
        // opened again: a fresh form
        h.s.bug.open = false;
        pass_all(&mut h);
        h.s.bug.show();
        assert!(h.s.bug.title.is_empty() && h.s.bug.outcome.is_none());
    }

    /// Typing goes into the fields; with the details left out, nothing but the text goes.
    #[test]
    fn typing_and_leaving_the_details_out() {
        let Some(mut h) = Harness::new() else { return };
        pass_all(&mut h);
        h.s.bug.show();
        pass_all(&mut h);
        pass_all(&mut h);
        let [title, what, _] = h.s.bug.fields;
        click(&mut h, title.x + 20.0, title.y + title.h / 2.0);
        type_into(&mut h, "Fill leaks");
        click(&mut h, what.x + 20.0, what.y + 20.0);
        type_into(&mut h, "The fill went past the line.");
        assert_eq!(h.s.bug.title, "Fill leaks");
        assert_eq!(h.s.bug.what, "The fill went past the line.");
        h.s.bug.leave_out_details = true;
        h.s.bug.send_with = Some(kept);
        pass_all(&mut h);
        let send = h.s.bug.send_at;
        click(&mut h, send.x + send.w / 2.0, send.y + send.h / 2.0);
        settle(&mut h);
        assert_eq!(h.s.bug.outcome, Some(Outcome::Kept));
        h.save("bug-window-kept");
    }
}
