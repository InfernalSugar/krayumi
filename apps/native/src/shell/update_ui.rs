//! The update's window, in the middle of the screen over everything: a new version offered,
//! with its notes (What's new) in full (Update now, Later, Skip this version); its download,
//! with a progress bar (Keep working puts it away until it's ready); then Restart.
//! What the buttons ask is in [`UpdateUi::asks`]; the window's loop carries it out.

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::kit;
use crate::state::State;
use crate::update::{Stage, progress_text};

/// What the card (and Settings' About) asks the window's loop to do.
#[derive(Debug, Clone, PartialEq)]
pub enum UpdateAsk {
    /// Check now (a skipped version is offered again)
    Check,
    /// download and put in place
    Install,
    /// the website's page for it (a copy that can't replace itself)
    Download,
    /// put away until the next look
    Later,
    Skip,
    /// "Save first?", then start the new version
    Restart,
}

/// The updater as the interface sees it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UpdateUi {
    pub now: Stage,
    /// put away (Later)
    pub hidden: bool,
    /// "What's new" shown
    pub notes: bool,
    /// About's line after Check now ("Krayumi is up to date", an error)
    pub checked: Option<String>,
    pub asks: Vec<UpdateAsk>,
    /// how many times Check now was pressed (practice checks it)
    pub checks: u32,
    /// this copy replaces itself (an AppImage); otherwise the update is a download
    pub can_install: bool,
    /// the app is closing to start the new version
    pub restarting: bool,
    /// (the buttons' places, for the checks)
    #[cfg(test)]
    pub hits: Vec<(String, Rect)>,
}

/// The window's largest size, and its padding.
const W_MAX: f32 = 820.0;
const H_MAX: f32 = 660.0;
const PAD: f32 = 28.0;

/// A release's notes as the window shows them: `## ` starts a heading, `- ` (or `• `) a
/// bullet, a blank line a gap, anything else a paragraph. Its height (laid out in `w`).
fn notes(f: &mut Frame, x: f32, y0: f32, w: f32, text: &str) -> f32 {
    let t = f.theme();
    let mut y = y0;
    for line in text.lines() {
        let l = line.trim_end();
        if l.trim().is_empty() {
            y += 8.0;
        } else if let Some(h) = l.strip_prefix("## ").or_else(|| l.strip_prefix("# ")) {
            y += 6.0;
            let lay = f.lay_out(
                h.trim(),
                &krayumi_ui::text::Style::display(17.0, t.ink).weight(800),
                Some(w),
            );
            f.put_text(&lay, x, y);
            y += lay.height + 8.0;
        } else if let Some(b) = l
            .trim_start()
            .strip_prefix("- ")
            .or_else(|| l.trim_start().strip_prefix("• "))
        {
            f.put(Quad::rect(x + 6.0, y + 8.0, 6.0, 6.0, t.coral).radius(3.0));
            let lay = f.lay_out(
                b.trim(),
                &krayumi_ui::text::Style::body(14.0, t.ink).weight(500),
                Some(w - 24.0),
            );
            f.put_text(&lay, x + 24.0, y);
            y += lay.height + 6.0;
        } else {
            let lay = f.lay_out(
                l.trim(),
                &krayumi_ui::text::Style::body(14.0, t.ink).weight(500),
                Some(w),
            );
            f.put_text(&lay, x, y);
            y += lay.height + 6.0;
        }
    }
    y - y0
}

/// Whether the update's window shows (over everything, the app dimmed behind it).
pub fn showing(s: &State) -> bool {
    let u = &s.update;
    !(u.hidden || matches!(u.now, Stage::None) || s.splash.on)
}

/// The update's window, in the middle of `win` over everything (the app dimmed behind it):
/// a new version offered (its notes in full), its download, then Restart.
pub fn card(f: &mut Frame, win: Rect, s: &mut State) {
    #[cfg(test)]
    s.update.hits.clear();
    let u = &s.update;
    // (an update found while the start-up screen shows: its window once the screen has gone)
    if u.hidden || matches!(u.now, Stage::None) || s.splash.on {
        return;
    }
    let t = f.theme();
    let (title, line) = match &u.now {
        Stage::None => return,
        Stage::Offered(o) => (
            format!("Krayumi {} is out", o.version),
            if u.can_install && o.package.is_some() {
                format!(
                    "You have {}. Update now, or later: your work is saved first.",
                    crate::update::VERSION
                )
            } else {
                format!(
                    "You have {}. Download the new version from the releases page.",
                    crate::update::VERSION
                )
            },
        ),
        Stage::Downloading { offer, got, total } => (
            format!("Downloading Krayumi {}…", offer.version),
            progress_text(*got, *total),
        ),
        Stage::Ready(o) => (
            format!("Krayumi {} is ready", o.version),
            "Restart to use it: your work is saved first.".to_string(),
        ),
        Stage::Failed { message, .. } => ("The update didn't work".to_string(), message.clone()),
    };
    let release_notes = match &u.now {
        Stage::Offered(o) | Stage::Ready(o) => o.notes.clone(),
        Stage::Downloading { offer, .. } => offer.notes.clone(),
        _ => String::new(),
    };
    let progress = match &u.now {
        Stage::Downloading {
            got,
            total: Some(t),
            ..
        } if *t > 0 => Some((*got as f32 / *t as f32).clamp(0.0, 1.0)),
        Stage::Downloading { .. } => Some(0.0),
        _ => None,
    };
    let w = W_MAX.min(win.w - 48.0).max(320.0);
    let h = if release_notes.is_empty() {
        280.0f32.min(win.h - 48.0)
    } else {
        H_MAX.min(win.h - 48.0).max(300.0)
    };
    let r = Rect::new(win.x + (win.w - w) / 2.0, win.y + (win.h - h) / 2.0, w, h);
    // the app dimmed behind it; nothing under it takes a press
    let _ = f.interact(krayumi_ui::ui::id("update/backdrop"), win);
    s.canvas_ui.push(win);
    f.put(Quad::rect(win.x, win.y, win.w, win.h, alpha(t.ink, 0.40)));
    let _ = f.interact(krayumi_ui::ui::id("update/card"), r);
    kit::glass(f, r, kit::WINDOW_RADIUS);
    let inner = Rect::new(r.x + PAD, r.y + 24.0, r.w - 2.0 * PAD, r.h - 48.0);
    let (x, mut y) = (inner.x, inner.y);
    let tl = f.lay_out(
        &title,
        &krayumi_ui::text::Style::display(24.0, t.ink).weight(800),
        Some(inner.w - 48.0),
    );
    f.put_text(&tl, x, y + (36.0 - tl.height).max(0.0) / 2.0);
    // (the ×: Later, or on with the work while it downloads)
    let xr = Rect::new(inner.right() - 36.0, y, 36.0, 36.0);
    if (kit::close_button(f, "update/x", xr) || kit::esc(f)) && !s.update.restarting {
        if matches!(s.update.now, Stage::Downloading { .. }) {
            s.update.hidden = true;
        } else {
            s.update.asks.push(UpdateAsk::Later);
        }
    }
    y += tl.height.max(36.0) + 8.0;
    let l = f.lay_out(
        &line,
        &krayumi_ui::text::Style::body(14.0, kit::subtle()).weight(500),
        Some(inner.w),
    );
    f.put_text(&l, x, y);
    y += l.height + 14.0;
    if let Some(k) = progress {
        f.put(Quad::rect(x, y, inner.w, 10.0, alpha(t.ink, 0.10)).radius(5.0));
        f.put(Quad::rect(x, y, (inner.w * k).max(10.0), 10.0, t.coral).radius(5.0));
        y += 26.0;
    }
    // the buttons, along the bottom
    let bar_h = 44.0;
    let by = inner.bottom() - bar_h;
    // What's new, in full, scrolling in what's between
    if !release_notes.is_empty() {
        let head = f.lay_out(
            "What's new",
            &krayumi_ui::text::Style::body(13.0, kit::subtle()).weight(700),
            None,
        );
        f.put_text(&head, x, y);
        y += head.height + 8.0;
        let area = Rect::new(x, y + 4.0, inner.w, (by - 30.0 - y).max(40.0));
        f.put(
            Quad::rect(
                area.x - 12.0,
                area.y - 8.0,
                area.w + 24.0,
                area.h + 16.0,
                kit::well(),
            )
            .radius(16.0),
        );
        let key = "update/notes/height";
        let content = f.value(key, area.h).max(area.h);
        let mut measured = content;
        f.column_in(area, 0.0, |f| {
            f.scroll_area("update/notes", area.h, content, |f| {
                let top = f.alloc(0.0, 0.0).y;
                let hgt = notes(f, area.x, top, area.w - 14.0, &release_notes);
                let _ = f.alloc(0.0, hgt);
                measured = hgt + 8.0;
            });
        });
        f.set_value(key, measured);
    }
    let buttons: Vec<(&str, &str, Kind, Option<UpdateAsk>)> = match &s.update.now {
        Stage::Offered(o) => {
            let mut b = Vec::new();
            if s.update.can_install && o.package.is_some() {
                b.push((
                    "update/install",
                    "Update now",
                    Kind::Primary,
                    Some(UpdateAsk::Install),
                ));
            } else {
                b.push((
                    "update/download",
                    "Download",
                    Kind::Primary,
                    Some(UpdateAsk::Download),
                ));
            }
            b.push((
                "update/later",
                "Later",
                Kind::Secondary,
                Some(UpdateAsk::Later),
            ));
            b.push((
                "update/skip",
                "Skip this version",
                Kind::Ghost,
                Some(UpdateAsk::Skip),
            ));
            b
        }
        // (the download goes on behind: the window comes back when it's ready)
        Stage::Downloading { .. } => vec![("update/hide", "Keep working", Kind::Secondary, None)],
        Stage::Ready(_) => vec![
            (
                "update/restart",
                "Restart now",
                Kind::Primary,
                Some(UpdateAsk::Restart),
            ),
            (
                "update/later",
                "Later",
                Kind::Secondary,
                Some(UpdateAsk::Later),
            ),
        ],
        Stage::Failed { offer, .. } => {
            let mut b = Vec::new();
            if offer.is_some() {
                b.push((
                    "update/retry",
                    "Try again",
                    Kind::Primary,
                    Some(UpdateAsk::Install),
                ));
            }
            b.push((
                "update/later",
                "Close",
                Kind::Secondary,
                Some(UpdateAsk::Later),
            ));
            b
        }
        Stage::None => Vec::new(),
    };
    let mut bx = x;
    for (name, text, kind, ask) in buttons {
        let bw = kit::pill_width(f, text).max(110.0);
        let b = Rect::new(bx, by, bw, bar_h);
        #[cfg(test)]
        s.update.hits.push((name.to_string(), b));
        if kit::pill(f, name, b, text, kind, !s.update.restarting) {
            match ask {
                Some(a) => s.update.asks.push(a),
                None => s.update.hidden = true,
            }
        }
        bx += bw + 10.0;
    }
}

/// A heard answer from the updater's thread, into the interface's state.
pub fn heard(s: &mut State, h: crate::update::Heard) {
    use crate::update::Heard;
    let u = &mut s.update;
    match h {
        Heard::Found { offer, asked } => match offer {
            Some(o) => {
                // (only while nothing else is under way: the current app's `shouldOffer`)
                if matches!(
                    u.now,
                    Stage::None | Stage::Offered(_) | Stage::Failed { .. }
                ) {
                    if asked && s.settings.skip_version == o.version {
                        s.settings.skip_version.clear();
                    }
                    u.now = Stage::Offered(o);
                    u.hidden = false;
                }
                if asked {
                    u.checked = None;
                }
            }
            None => {
                if asked {
                    u.checked = Some(format!("Krayumi {} is up to date.", crate::update::VERSION));
                }
            }
        },
        Heard::Progress { got, total } => {
            if let Stage::Downloading { offer, .. } = &u.now {
                u.now = Stage::Downloading {
                    offer: offer.clone(),
                    got,
                    total,
                };
            }
        }
        Heard::Installed => {
            if let Stage::Downloading { offer, .. } = &u.now {
                u.now = Stage::Ready(offer.clone());
                u.hidden = false;
            }
        }
        Heard::Failed(message) => match &u.now {
            // a look that failed shows only when asked for (Check now)
            Stage::None | Stage::Offered(_) => {
                u.checked = Some(format!("Couldn't look for updates: {message}"));
            }
            Stage::Downloading { offer, .. } => {
                u.now = Stage::Failed {
                    offer: Some(offer.clone()),
                    message,
                };
                u.hidden = false;
            }
            _ => {}
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::{Heard, Offer, Package};

    fn offer(v: &str) -> Offer {
        Offer {
            version: v.into(),
            notes: "Faster brushes".into(),
            package: Some(Package {
                signature: "s".into(),
                url: "u".into(),
            }),
        }
    }

    #[test]
    fn the_card_follows_the_update_as_the_current_apps() {
        let mut s = State::demo();
        // found: offered, shown
        s.update.hidden = true;
        heard(
            &mut s,
            Heard::Found {
                offer: Some(offer("1.1.0")),
                asked: false,
            },
        );
        assert!(matches!(&s.update.now, Stage::Offered(o) if o.version == "1.1.0"));
        assert!(!s.update.hidden);
        // downloading: a newer look doesn't replace it
        s.update.now = Stage::Downloading {
            offer: offer("1.1.0"),
            got: 0,
            total: None,
        };
        heard(
            &mut s,
            Heard::Found {
                offer: Some(offer("1.2.0")),
                asked: false,
            },
        );
        assert!(
            matches!(&s.update.now, Stage::Downloading { offer, .. } if offer.version == "1.1.0")
        );
        heard(
            &mut s,
            Heard::Progress {
                got: 5,
                total: Some(10),
            },
        );
        assert!(matches!(
            s.update.now,
            Stage::Downloading {
                got: 5,
                total: Some(10),
                ..
            }
        ));
        heard(&mut s, Heard::Installed);
        assert!(matches!(&s.update.now, Stage::Ready(o) if o.version == "1.1.0"));
        // a download that fails can be tried again
        s.update.now = Stage::Downloading {
            offer: offer("1.1.0"),
            got: 0,
            total: None,
        };
        heard(&mut s, Heard::Failed("the download stopped".into()));
        assert!(matches!(
            &s.update.now,
            Stage::Failed { offer: Some(_), .. }
        ));
        // Check now: up to date, or a skipped version offered again (and no longer skipped)
        s.update.now = Stage::None;
        heard(
            &mut s,
            Heard::Found {
                offer: None,
                asked: true,
            },
        );
        assert!(s.update.checked.as_deref().unwrap().contains("up to date"));
        s.settings.skip_version = "1.1.0".into();
        heard(
            &mut s,
            Heard::Found {
                offer: Some(offer("1.1.0")),
                asked: true,
            },
        );
        assert!(s.settings.skip_version.is_empty());
        assert!(s.update.checked.is_none());
        // a look that failed: only About says so
        s.update.now = Stage::None;
        heard(&mut s, Heard::Failed("couldn't reach the website".into()));
        assert!(matches!(s.update.now, Stage::None));
        assert!(
            s.update
                .checked
                .as_deref()
                .unwrap()
                .contains("couldn't reach")
        );
    }
}
