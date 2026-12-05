//! The update's pop-up and corner card, as the current app's (`UpdatePrompt.svelte`): a new
//! version offered is a pop-up in the middle of the window (Update, Later, Skip this version,
//! What's new); its download, then Restart, are a card in the corner.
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
    /// this copy replaces itself (an AppImage); otherwise the update is a download
    pub can_install: bool,
    /// the app is closing to start the new version
    pub restarting: bool,
    /// (the buttons' places, for the checks)
    #[cfg(test)]
    pub hits: Vec<(String, Rect)>,
}

const W: f32 = 360.0;
const PAD: f32 = 18.0;

/// The card, at the window's bottom right corner, over everything.
pub fn card(f: &mut Frame, win: Rect, s: &mut State) {
    #[cfg(test)]
    s.update.hits.clear();
    let u = &s.update;
    if u.hidden || matches!(u.now, Stage::None) {
        return;
    }
    let t = f.theme();
    let (title, line) = match &u.now {
        Stage::None => return,
        Stage::Offered(o) => (
            format!("Krayumi {} is out", o.version),
            if u.can_install && o.package.is_some() {
                "Update now, or later: your work is saved first.".to_string()
            } else {
                "Download it from the releases page.".to_string()
            },
        ),
        Stage::Downloading { offer, got, total } => (
            format!("Downloading {}…", offer.version),
            progress_text(*got, *total),
        ),
        Stage::Ready(o) => (
            format!("Krayumi {} is ready", o.version),
            "Restart to use it.".to_string(),
        ),
        Stage::Failed { message, .. } => ("The update didn't work".to_string(), message.clone()),
    };
    let notes = match &u.now {
        Stage::Offered(o) | Stage::Ready(o) if u.notes && !o.notes.is_empty() => {
            Some(o.notes.clone())
        }
        _ => None,
    };
    let inner = W - 2.0 * PAD;
    let mut h = PAD + 24.0 + 6.0 + kit::text_height(f, &line, 13.0, 500, inner) + 14.0 + 40.0 + PAD;
    if let Some(n) = &notes {
        h += kit::text_height(f, n, 13.0, 500, inner) + 10.0;
    }
    // a new version offered: a pop-up in the middle, the app dimmed behind it until it's
    // answered (Update, Later, Skip); its download and Restart: the corner card
    let popup = matches!(s.update.now, Stage::Offered(_));
    let r = if popup {
        Rect::new(win.x + (win.w - W) / 2.0, win.y + (win.h - h) / 2.0, W, h)
    } else {
        Rect::new(win.right() - W - 20.0, win.bottom() - h - 20.0, W, h)
    };
    if popup {
        let _ = f.interact(krayumi_ui::ui::id("update/backdrop"), win);
        // (no stroke starts on the canvas under it)
        s.canvas_ui.push(win);
        f.put(Quad::rect(win.x, win.y, win.w, win.h, alpha(t.ink, 0.35)));
    }
    // (the card takes the pointer: a click on it is the card's, not the canvas's)
    let _ = f.interact(krayumi_ui::ui::id("update/card"), r);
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
    let (x, mut y) = (r.x + PAD, r.y + PAD);
    kit::put_line(f, &title, x, y, 16.0, t.ink, 800, Some(inner));
    y += 30.0;
    let l = f.lay_out(
        &line,
        &krayumi_ui::text::Style::body(13.0, kit::subtle()).weight(500),
        Some(inner),
    );
    f.put_text(&l, x, y);
    y += l.height + 10.0;
    if let Some(n) = &notes {
        let l = f.lay_out(
            n,
            &krayumi_ui::text::Style::body(13.0, t.ink).weight(500),
            Some(inner),
        );
        f.put_text(&l, x, y);
        y += l.height + 10.0;
    }
    y += 4.0;
    // the buttons, left to right
    let buttons: Vec<(&str, &str, Kind, UpdateAsk)> = match &s.update.now {
        Stage::Offered(o) => {
            let mut b = Vec::new();
            if s.update.can_install && o.package.is_some() {
                b.push((
                    "update/install",
                    "Update",
                    Kind::Primary,
                    UpdateAsk::Install,
                ));
            } else {
                b.push((
                    "update/download",
                    "Download",
                    Kind::Primary,
                    UpdateAsk::Download,
                ));
            }
            b.push(("update/later", "Later", Kind::Secondary, UpdateAsk::Later));
            b.push((
                "update/skip",
                "Skip this version",
                Kind::Ghost,
                UpdateAsk::Skip,
            ));
            b
        }
        Stage::Downloading { .. } => Vec::new(),
        Stage::Ready(_) => vec![
            (
                "update/restart",
                "Restart now",
                Kind::Primary,
                UpdateAsk::Restart,
            ),
            ("update/later", "Later", Kind::Secondary, UpdateAsk::Later),
        ],
        Stage::Failed { offer, .. } => {
            let mut b = Vec::new();
            if offer.is_some() {
                b.push((
                    "update/retry",
                    "Try again",
                    Kind::Primary,
                    UpdateAsk::Install,
                ));
            }
            b.push(("update/later", "Close", Kind::Secondary, UpdateAsk::Later));
            b
        }
        Stage::None => Vec::new(),
    };
    let mut bx = x;
    for (name, text, kind, ask) in buttons {
        let w = kit::pill_width(f, text);
        let b = Rect::new(bx, y, w, 40.0);
        #[cfg(test)]
        s.update.hits.push((name.to_string(), b));
        if kit::pill(f, name, b, text, kind, !s.update.restarting) {
            s.update.asks.push(ask);
        }
        bx += w + 8.0;
    }
    // What's new (a release's notes)
    if let Stage::Offered(o) | Stage::Ready(o) = &s.update.now
        && !o.notes.is_empty()
    {
        let text = if s.update.notes { "Hide" } else { "What's new" };
        let w = kit::pill_width(f, text);
        let b = Rect::new(r.right() - PAD - w, r.y + PAD - 8.0, w, 34.0);
        if kit::pill(f, "update/notes", b, text, Kind::Ghost, true) {
            s.update.notes = !s.update.notes;
        }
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
