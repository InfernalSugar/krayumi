//! The subscription's looks (S17-T20): colour schemes for the interface beyond Light and
//! Dark, what's behind the page (a wooden desk, a cutting mat, slate, gradients) and paper
//! looks for the page itself. They're thank-yous for subscribing: no tool is behind them,
//! and High contrast, Light and Dark stay free.
//!
//! What's picked is kept in Settings ([`crate::settings::Settings::scheme`],
//! [`backdrop`](crate::settings::Settings::backdrop),
//! [`paper_look`](crate::settings::Settings::paper_look)) and shows only while the
//! subscription is on: when it ends, the free look shows again (nothing in a project
//! changes), and the picks come back if it starts again. A paper look is on screen only:
//! never in the drawing, its exports or its thumbnails.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// One look a subscriber can pick: its id (kept in Settings) and its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub id: &'static str,
    pub name: &'static str,
}

const fn look(id: &'static str, name: &'static str) -> Look {
    Look { id, name }
}

/// The colour schemes (their palettes: [`krayumi_ui::theme::scheme`]).
pub const SCHEMES: [Look; 4] = [
    look("warm-paper", "Warm paper"),
    look("pastel", "Pastel"),
    look("night-ink", "Night ink"),
    look("deep-sea", "Deep sea"),
];

/// What's behind the page.
pub const BACKDROPS: [Look; 5] = [
    look("wood", "Wooden desk"),
    look("mat", "Cutting mat"),
    look("slate", "Slate"),
    look("dusk", "Dusk"),
    look("sea", "Sea"),
];

/// The page's paper looks (on screen only).
pub const PAPERS: [Look; 4] = [
    look("cold-press", "Cold-press"),
    look("toned-grey", "Toned grey"),
    look("kraft", "Kraft"),
    look("manga", "Manga grid"),
];

/// How a backdrop is drawn: a pattern ([`krayumi_gpu::draw2d::Quad::pattern`]'s number) or
/// a gradient, from one colour to the other (0xRRGGBB).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backdrop {
    Pattern(u8, u32, u32),
    Gradient(u32, u32),
}

/// The backdrop by its id.
pub fn backdrop_of(id: &str) -> Option<Backdrop> {
    Some(match id {
        "wood" => Backdrop::Pattern(1, 0xB98A5A, 0x7A5230),
        "mat" => Backdrop::Pattern(2, 0x1F5245, 0xBFD9CF),
        "slate" => Backdrop::Pattern(3, 0x2B3035, 0x454C53),
        "dusk" => Backdrop::Gradient(0x3B2E5A, 0xE8916B),
        "sea" => Backdrop::Gradient(0x0F3B4C, 0x6FC2C6),
        _ => return None,
    })
}

/// A paper look's number for the canvas ([`krayumi_gpu::draw2d::Quad::canvas_paper`]).
pub fn paper_of(id: &str) -> Option<u8> {
    PAPERS.iter().position(|p| p.id == id).map(|i| i as u8 + 1)
}

/// How long the subscription's answer is trusted before it's read again.
const RECHECK: Duration = Duration::from_secs(60);

static KNOWN: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

/// Whether the subscription is on (a kept pass that checks out), read at most once a
/// minute: it's asked every pass.
pub fn subscriber() -> bool {
    let mut k = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, on)) = *k
        && at.elapsed() < RECHECK
    {
        return on;
    }
    let on = crate::subscription::current().is_some();
    *k = Some((Instant::now(), on));
    on
}

/// The subscription known to be on or off now (it was just checked or linked; tests).
pub fn set_subscriber(on: bool) {
    *KNOWN.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), on));
}

/// What's picked in `v`, while the subscription is on.
fn shown(v: &str) -> Option<&str> {
    (!v.is_empty() && subscriber()).then_some(v)
}

/// The colour scheme showing.
pub fn scheme(st: &crate::settings::Settings) -> Option<&str> {
    shown(&st.scheme).filter(|id| krayumi_ui::theme::scheme(id).is_some())
}

/// Whether the colour scheme showing is a dark one (None: no scheme, Light or Dark as set).
pub fn scheme_dark(st: &crate::settings::Settings) -> Option<bool> {
    scheme(st)
        .and_then(krayumi_ui::theme::scheme)
        .map(|t| t.dark_mode)
}

/// What's behind the page now.
pub fn backdrop(st: &crate::settings::Settings) -> Option<Backdrop> {
    shown(&st.backdrop).and_then(backdrop_of)
}

/// The page's paper look now.
pub fn paper(st: &crate::settings::Settings) -> Option<u8> {
    shown(&st.paper_look).and_then(paper_of)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every scheme named here has its palette, every backdrop and paper a way to draw it,
    /// and the ids are all different (they're kept in Settings).
    #[test]
    fn every_look_can_be_drawn() {
        for l in SCHEMES {
            assert!(krayumi_ui::theme::scheme(l.id).is_some(), "{}", l.id);
        }
        for id in krayumi_ui::theme::SCHEMES {
            assert!(SCHEMES.iter().any(|l| l.id == id), "{id} has a name");
        }
        for l in BACKDROPS {
            assert!(backdrop_of(l.id).is_some(), "{}", l.id);
        }
        for l in PAPERS {
            assert!(paper_of(l.id).is_some(), "{}", l.id);
        }
        let mut ids: Vec<&str> = SCHEMES
            .iter()
            .chain(&BACKDROPS)
            .chain(&PAPERS)
            .map(|l| l.id)
            .collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n);
    }

    /// A subscriber's picks show; without the subscription they're kept but the free look
    /// shows, and they come back when it starts again.
    #[test]
    fn looks_show_only_with_the_subscription_and_are_kept() {
        let st = crate::settings::Settings {
            scheme: "night-ink".into(),
            backdrop: "wood".into(),
            paper_look: "kraft".into(),
            ..Default::default()
        };
        set_subscriber(true);
        assert_eq!(scheme(&st), Some("night-ink"));
        assert_eq!(scheme_dark(&st), Some(true));
        assert_eq!(backdrop(&st), backdrop_of("wood"));
        assert_eq!(paper(&st), Some(3));
        set_subscriber(false);
        assert_eq!(scheme(&st), None);
        assert_eq!(scheme_dark(&st), None);
        assert_eq!(backdrop(&st), None);
        assert_eq!(paper(&st), None);
        assert_eq!(st.scheme, "night-ink", "kept");
        set_subscriber(true);
        assert_eq!(scheme(&st), Some("night-ink"), "back again");
        set_subscriber(false);
    }

    /// Settings keep a look they know; one they don't (an older or newer app's) is none.
    #[test]
    fn an_unknown_look_is_none() {
        let st = crate::settings::Settings {
            scheme: "neon".into(),
            backdrop: "mat".into(),
            paper_look: "papyrus".into(),
            ..Default::default()
        }
        .clean();
        assert_eq!(st.scheme, "");
        assert_eq!(st.backdrop, "mat");
        assert_eq!(st.paper_look, "");
    }
}
