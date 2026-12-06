//! The start-up logo: Krayumi's mark pops in and its pencil draws a line under the name
//! while the app loads (the first pass, the engine, the start page's lists, a project to
//! reopen). It shows only as long as loading takes, never more than [`MAX`]; a click, a
//! key or the pen skips it. The update check starts at the same moment on its own thread
//! (`update::FIRST_CHECK`): the logo never waits for it, and an update found shows its
//! window once the logo has gone.
//!
//! Settings › Reduce motion: a still logo, no fade. The first start after an update goes
//! straight in (`Settings::last_version`).

use std::time::{Duration, Instant};

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Rect};

use crate::state::State;

/// The longest it shows, its fade included.
pub const MAX: Duration = Duration::from_millis(1500);
/// How long it fades out once loading is done.
pub const FADE: Duration = Duration::from_millis(180);
/// How long the pop and the line take (the animation, if loading takes that long).
const POP: f32 = 0.32;
const LINE_FROM: f32 = 0.22;
const LINE_TAKES: f32 = 0.55;

/// The logo's state (in [`State::splash`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Splash {
    /// showing (fading out included)
    pub on: bool,
    /// still (Reduce motion): no animation, gone at once when done
    pub still: bool,
    /// when it started
    since: Option<Instant>,
    /// when it started to fade out (loading done, skipped, or [`MAX`] near)
    ending: Option<Instant>,
}

impl Splash {
    /// The logo for a start: none for checks, nor on the first start after an update
    /// (`last` is the version that ran before: another one, not none, is an update).
    pub fn begin(since: Instant, still: bool, check: bool, last: &str) -> Splash {
        let updated = !last.is_empty() && last != crate::update::VERSION;
        if check || updated || std::env::var_os("KRAYUMI_NO_SPLASH").is_some() {
            return Splash::default();
        }
        Splash {
            on: true,
            still,
            since: Some(since),
            ending: None,
        }
    }

    /// Loading's state, each loop: once `loaded`, it fades out (still: goes at once).
    /// Whether it changed (a frame to draw).
    pub fn tick(&mut self, loaded: bool, now: Instant) -> bool {
        if !self.on {
            return false;
        }
        let since = self.since.unwrap_or(now);
        if self.ending.is_none() && (loaded || now >= since + MAX - FADE) {
            self.end(now);
        }
        match self.ending {
            Some(at) if self.still || now >= at + FADE => {
                self.on = false;
                if let Some(t) = self.since {
                    eprintln!(
                        "krayumi: start-up logo shown {} ms",
                        now.saturating_duration_since(t).as_millis()
                    );
                }
                true
            }
            _ => true,
        }
    }

    /// Showing, `secs` into its animation (`--render splash`).
    pub fn shown_for(secs: f32) -> Splash {
        Splash {
            on: true,
            still: false,
            since: Instant::now().checked_sub(Duration::from_secs_f32(secs)),
            ending: None,
        }
    }

    /// A click, a key or the pen: it goes.
    pub fn skip(&mut self, now: Instant) {
        if self.on && self.ending.is_none() {
            self.end(now);
        }
    }

    fn end(&mut self, now: Instant) {
        self.ending = Some(now);
        if self.still {
            self.on = false;
        }
    }

    /// How opaque it is now (1 until it fades).
    pub fn opacity(&self, now: Instant) -> f32 {
        match self.ending {
            _ if !self.on => 0.0,
            Some(_) if self.still => 0.0,
            Some(at) => 1.0 - now.saturating_duration_since(at).as_secs_f32() / FADE.as_secs_f32(),
            None => 1.0,
        }
        .clamp(0.0, 1.0)
    }

    /// Seconds into its animation (still: as if done).
    pub fn age(&self, now: Instant) -> f32 {
        if self.still {
            return 10.0;
        }
        self.since
            .map_or(10.0, |t| now.saturating_duration_since(t).as_secs_f32())
    }
}

/// Overshoots a little, then settles (0 → 1).
fn ease_out_back(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let (c1, c3) = (1.70158, 2.70158);
    1.0 + c3 * (x - 1.0).powi(3) + c1 * (x - 1.0).powi(2)
}

fn ease_out(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

/// Over everything, while it shows; it takes every press (the main loop takes them first).
pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    if !s.splash.on {
        return;
    }
    let now = Instant::now();
    draw(f, win, &s.splash, now);
    if !s.splash.still {
        f.again_at(now + Duration::from_millis(16));
    }
}

/// The logo as it is `now` (also for `--render splash`).
pub fn draw(f: &mut Frame, win: Rect, sp: &Splash, now: Instant) {
    let t = f.theme();
    let a = sp.opacity(now);
    let age = sp.age(now);
    f.overlay(|f| {
        f.block(win);
        f.put(Quad::rect(win.x, win.y, win.w, win.h, alpha(t.paper, a)));
        // the mark: the coral square pops in, its pencil after it
        let pop = ease_out_back(age / POP);
        let side = 96.0 * pop.max(0.0);
        let (cx, cy) = (win.x + win.w / 2.0, win.y + win.h / 2.0 - 40.0);
        if side > 1.0 {
            f.put(
                Quad::rect(
                    cx - side / 2.0,
                    cy - side / 2.0,
                    side,
                    side,
                    alpha(t.coral, a),
                )
                .radius(30.0 * side / 96.0),
            );
        }
        let pencil = ease_out((age - POP * 0.6) / 0.2);
        if pencil > 0.0 {
            f.icon_stroked(
                crate::shell::header::PENCIL,
                cx - 22.0,
                cy - 22.0 - 6.0 * (1.0 - pencil),
                44.0,
                alpha(t.on_coral, a * pencil),
                2.2,
            );
        }
        // the name, rising into place
        let name_in = ease_out((age - 0.12) / 0.3);
        let name = f.lay_out(
            "Krayumi",
            &Style::display(34.0, alpha(t.ink, a * name_in)).weight(800),
            None,
        );
        let ny = cy + 64.0 + 8.0 * (1.0 - name_in);
        f.put_text(&name, cx - name.width / 2.0, ny);
        // the line the pencil draws under it
        let line = ease_out((age - LINE_FROM) / LINE_TAKES);
        if line > 0.0 {
            let w = name.width * line;
            f.put(
                Quad::rect(
                    cx - name.width / 2.0,
                    ny + name.height + 6.0,
                    w.max(4.0),
                    4.0,
                    alpha(t.coral, a),
                )
                .radius(2.0),
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t: Instant, ms: u64) -> Instant {
        t + Duration::from_millis(ms)
    }

    #[test]
    fn shows_only_while_loading_then_fades() {
        let t0 = Instant::now();
        let mut sp = Splash::begin(t0, false, false, "");
        assert!(sp.on);
        assert!(sp.tick(false, at(t0, 100)));
        assert_eq!(sp.opacity(at(t0, 100)), 1.0);
        // loaded at 300 ms: fading, gone after FADE
        sp.tick(true, at(t0, 300));
        assert!(sp.on);
        assert!(sp.opacity(at(t0, 300 + 90)) < 1.0);
        sp.tick(true, at(t0, 300 + FADE.as_millis() as u64));
        assert!(!sp.on);
        assert!(!sp.tick(true, at(t0, 2000)));
    }

    #[test]
    fn never_longer_than_max() {
        let t0 = Instant::now();
        let mut sp = Splash::begin(t0, false, false, "");
        // still loading at the limit: it goes anyway
        sp.tick(false, at(t0, 1000));
        assert!(sp.on);
        sp.tick(false, at(t0, (MAX - FADE).as_millis() as u64));
        sp.tick(false, at(t0, MAX.as_millis() as u64));
        assert!(!sp.on);
    }

    #[test]
    fn a_click_skips_it() {
        let t0 = Instant::now();
        let mut sp = Splash::begin(t0, false, false, "");
        sp.skip(at(t0, 50));
        sp.tick(false, at(t0, 50 + FADE.as_millis() as u64));
        assert!(!sp.on);
    }

    #[test]
    fn reduce_motion_is_still_and_goes_at_once() {
        let t0 = Instant::now();
        let mut sp = Splash::begin(t0, true, false, "");
        assert!(sp.on);
        assert_eq!(sp.age(t0), 10.0);
        sp.tick(true, at(t0, 200));
        assert!(!sp.on);
    }

    #[test]
    fn none_after_an_update_nor_for_checks() {
        let t0 = Instant::now();
        assert!(!Splash::begin(t0, false, false, "0.0.0-older").on);
        assert!(!Splash::begin(t0, false, true, "").on);
        assert!(Splash::begin(t0, false, false, crate::update::VERSION).on);
    }
}
