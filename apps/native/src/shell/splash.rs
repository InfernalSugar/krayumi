//! The start-up screen: Krayumi's logo and name on the left with a status line and a red
//! progress bar; on the right a pen sketches the knight stroke by stroke, a wide brush
//! washes her colours in from the top, the sketch lines settle back and a shine passes over
//! the finished picture (the approved design, #711).
//!
//! It shows only as long as loading takes: once the app is loaded the animation hurries on
//! (four times as fast) to the finished picture and fades, so a quick start still ends on
//! her painted, and a slow one never waits past [`MAX`]. A click, a key or the pen skips
//! it. The update check starts at the same moment on its own thread
//! (`update::FIRST_CHECK`) and the status line says so; an update found is offered once the
//! screen has gone, never by cutting it short.
//!
//! The picture is mixed on the CPU each frame from two small files built by
//! `tools/loader/build.py` (`assets/loader/`): the painted knight, and a map of her line
//! art with, for each pixel, when the pen draws it and when the wash reaches it.
//!
//! Settings › Reduce motion: the finished picture, still, no fade. The first start after an
//! update goes straight in (`Settings::last_version`).

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::{alpha, hex};
use krayumi_ui::ui::{Frame, Rect};

use crate::state::State;

/// The longest it shows, however slow loading is (its fade included).
pub const MAX: Duration = Duration::from_millis(6000);
/// How long it fades out at the end.
pub const FADE: Duration = Duration::from_millis(220);
/// How much faster the animation runs once loading is done.
const HURRY: f32 = 4.0;

// the animation's beats, in seconds of animation time
const SKETCH: (f32, f32) = (0.0, 1.3);
const WASH: (f32, f32) = (1.05, 2.05);
const SETTLE: (f32, f32) = (1.55, 2.3);
const SHINE: (f32, f32) = (2.05, 2.7);
/// The animation is done: the painted picture, "Ready to draw".
pub const DONE: f32 = 2.7;

// the screen's own colours (the brand's, whatever the app's theme)
const PAPER: [f32; 4] = hex(0xF6EDE6);
const INK: [f32; 4] = hex(0x16161A);
const MUTED: [f32; 4] = hex(0x4A4650);
const RED: [f32; 4] = hex(0xE8492F);
const TRACK: [f32; 4] = hex(0xE6DAD1);
const LINE_INK: [u8; 3] = [0x2B, 0x28, 0x33];

/// What the update check is doing, for the status line.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Check {
    /// none (turned off, or a check run)
    #[default]
    Off,
    Checking,
    /// heard back: nothing new
    UpToDate,
    /// a newer version: offered once the screen has gone
    Found(String),
}

/// The screen's state (in [`State::splash`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Splash {
    /// showing (fading out included)
    pub on: bool,
    /// still (Reduce motion): the finished picture, gone at once when loaded
    pub still: bool,
    /// the update check, as the status line tells it
    pub check: Check,
    /// when it started
    since: Option<Instant>,
    /// when loading was done (from then the animation hurries)
    loaded: Option<Instant>,
    /// when it started to fade out
    ending: Option<Instant>,
    /// held at this animation time (`--render splash`)
    frozen: Option<f32>,
}

impl Splash {
    /// The screen for a start: none for checks, nor on the first start after an update
    /// (`last` is the version that ran before: another one, not none, is an update).
    pub fn begin(since: Instant, still: bool, check: bool, last: &str) -> Splash {
        let updated = !last.is_empty() && last != crate::update::VERSION;
        if check || updated || std::env::var_os("KRAYUMI_NO_SPLASH").is_some() {
            return Splash::default();
        }
        // the picture's files, read while the first frames draw
        std::thread::spawn(|| {
            let _ = art();
        });
        Splash {
            on: true,
            still,
            since: Some(since),
            ..Splash::default()
        }
    }

    /// Loading's state, each loop. Whether it changed (a frame to draw).
    pub fn tick(&mut self, loaded: bool, now: Instant) -> bool {
        if !self.on {
            return false;
        }
        let since = self.since.unwrap_or(now);
        if loaded && self.loaded.is_none() {
            self.loaded = Some(now);
        }
        if self.ending.is_none() {
            let done = self.loaded.is_some() && (self.still || self.age(now) >= DONE);
            if done || now >= since + MAX - FADE {
                self.end(now);
            }
        }
        match self.ending {
            Some(at) if self.still || now >= at + FADE => {
                self.on = false;
                eprintln!(
                    "krayumi: start-up screen shown {} ms",
                    now.saturating_duration_since(since).as_millis()
                );
                true
            }
            _ => true,
        }
    }

    /// Showing, `secs` into its animation (`--render splash`).
    pub fn shown_for(secs: f32) -> Splash {
        let _ = art();
        Splash {
            on: true,
            since: Some(Instant::now()),
            frozen: Some(secs),
            ..Splash::default()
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

    /// Seconds into its animation: real time until loaded, then [`HURRY`] times as fast
    /// (still: as if done).
    pub fn age(&self, now: Instant) -> f32 {
        if self.still {
            return DONE;
        }
        if let Some(a) = self.frozen {
            return a;
        }
        let Some(t0) = self.since else {
            return DONE;
        };
        match self.loaded {
            None => now.saturating_duration_since(t0).as_secs_f32(),
            Some(l) => {
                let before = l.saturating_duration_since(t0).as_secs_f32();
                before + now.saturating_duration_since(l).as_secs_f32() * HURRY
            }
        }
    }
}

/// 0 → 1 between `a` and `b`, eased at both ends.
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn ease_out(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

/// The status line at animation time `age`.
pub fn status(age: f32) -> &'static str {
    match age {
        a if a >= DONE => "Ready to draw",
        a if a >= 1.75 => "Mixing your colours\u{2026}",
        a if a >= 0.9 => "Laying out the brushes\u{2026}",
        _ => "Opening your studio\u{2026}",
    }
}

/// The picture's files, decoded once.
struct Art {
    w: u32,
    h: u32,
    /// the painted knight, RGB
    knight: Vec<u8>,
    /// per pixel: line ink, line time, wash time (RGBA, A unused)
    map: Vec<u8>,
    /// the logo, RGBA, [`LOGO`] square
    logo: Vec<u8>,
}

const LOGO: u32 = 256;

static ART: OnceLock<Option<Art>> = OnceLock::new();

/// The picture's files, read now if they aren't yet (a thread started by `begin` reads
/// them while the first frames draw).
fn art() -> Option<&'static Art> {
    ART.get_or_init(|| {
        let knight = image::load_from_memory(include_bytes!("../../assets/loader/knight.webp"))
            .ok()?
            .to_rgb8();
        let map = image::load_from_memory(include_bytes!("../../assets/loader/map.png"))
            .ok()?
            .to_rgba8();
        let logo = image::load_from_memory(include_bytes!("../../packaging/icons/icon-256.png"))
            .ok()?
            .to_rgba8();
        if knight.dimensions() != map.dimensions() || logo.dimensions() != (LOGO, LOGO) {
            return None;
        }
        let (w, h) = knight.dimensions();
        Some(Art {
            w,
            h,
            knight: knight.into_raw(),
            map: map.into_raw(),
            logo: logo.into_raw(),
        })
    })
    .as_ref()
}

/// The picture's files if they're read already (never waits).
fn art_ready() -> Option<&'static Art> {
    ART.get().and_then(|a| a.as_ref())
}

/// The picture at animation time `age`, mixed into `out` (RGBA, the art's size).
fn mix(a: &Art, age: f32, out: &mut Vec<u8>) {
    let n = (a.w * a.h) as usize;
    out.resize(n * 4, 0);
    let s = ease_out((age - SKETCH.0) / (SKETCH.1 - SKETCH.0));
    let w = (age - WASH.0) / (WASH.1 - WASH.0);
    let w = w.clamp(0.0, 1.0) * 1.08;
    let settle = smooth(SETTLE.0, SETTLE.1, age);
    let shine = ((age - SHINE.0) / (SHINE.1 - SHINE.0)).clamp(0.0, 1.0);
    let shining = age > SHINE.0 && age < SHINE.1;
    let paper = [PAPER[0] * 255.0, PAPER[1] * 255.0, PAPER[2] * 255.0];
    let shine_x = -0.15 + 1.3 * shine;
    let width = a.w as f32;
    let height = a.h as f32;
    for i in 0..n {
        let m = &a.map[i * 4..i * 4 + 4];
        let wt = m[2] as f32 / 255.0;
        let mut ka = if w <= 0.0 {
            0.0
        } else {
            smooth(wt - 0.08, wt, w)
        };
        if ka > 0.0 {
            // the painting's edges melt into the screen's paper
            let (x, y) = ((i % a.w as usize) as f32, (i / a.w as usize) as f32);
            let ex = x.min(width - 1.0 - x) / width;
            let ey = y.min(height - 1.0 - y) / height;
            ka *= smooth(0.0, 0.07, ex) * smooth(0.0, 0.045, ey);
        }
        let mut la = 0.0;
        if m[0] > 0 && m[1] < 255 && settle < 1.0 {
            let lt = m[1] as f32 / 254.0;
            la = m[0] as f32 / 255.0 * smooth(lt - 0.004, lt, s) * (1.0 - settle);
        }
        let k = &a.knight[i * 3..i * 3 + 3];
        let mut px = [0f32; 3];
        for c in 0..3 {
            let v = paper[c] * (1.0 - ka) + k[c] as f32 * ka;
            px[c] = v * (1.0 - la) + LINE_INK[c] as f32 * la;
        }
        if shining && ka > 0.0 {
            let x = (i % a.w as usize) as f32 / width;
            let d = (x - shine_x) / 0.06;
            let g = (-d * d).exp() * 0.45 * ka * (1.0 - (2.0 * shine - 1.0).abs());
            for v in &mut px {
                *v += (255.0 - *v) * g;
            }
        }
        let o = &mut out[i * 4..i * 4 + 4];
        o[0] = px[0] as u8;
        o[1] = px[1] as u8;
        o[2] = px[2] as u8;
        o[3] = 255;
    }
}

/// Over everything, while it shows; it takes every press (the main loop takes them first).
pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    if !s.splash.on {
        return;
    }
    let now = Instant::now();
    draw(f, win, &s.splash, now);
    if !s.splash.still || art_ready().is_none() {
        f.again_at(now + Duration::from_millis(16));
    }
}

/// The left side's width, and the gap to the picture.
const LEFT: f32 = 420.0;
const GAP: f32 = 64.0;

/// The screen as it is `now` (also for `--render splash`, which reads the art first).
pub fn draw(f: &mut Frame, win: Rect, sp: &Splash, now: Instant) {
    use std::sync::Mutex;
    static MIXED: Mutex<Vec<u8>> = Mutex::new(Vec::new());
    let a = sp.opacity(now);
    let age = sp.age(now);
    let art = if cfg!(test) { art() } else { art_ready() };
    f.overlay(|f| {
        f.block(win);
        f.put(Quad::rect(win.x, win.y, win.w, win.h, alpha(PAPER, a)));
        // the picture's box: most of the height, beside the left side if there's room
        let ph = (win.h * 0.84).min(700.0);
        let pw = art.map_or(ph * 2.0 / 3.0, |r| ph * r.w as f32 / r.h as f32);
        let with_picture = win.w >= LEFT + GAP + pw + 80.0;
        let group = if with_picture { LEFT + GAP + pw } else { LEFT };
        let x0 = (win.x + (win.w - group) / 2.0).round();
        // the left side: logo and name, the status line, the bar, the update check
        let name = f.lay_out(
            "Krayumi",
            &Style::display(72.0, alpha(INK, a)).weight(700),
            None,
        );
        let mark: f32 = 88.0;
        let block_h = mark.max(name.height) + 28.0 + 24.0 + 14.0 + 4.0 + 26.0 + 20.0;
        let mut y = (win.y + (win.h - block_h) / 2.0).round();
        if let Some(r) = art {
            f.picture_faded(
                "splash-logo",
                LOGO,
                LOGO,
                &r.logo,
                Rect::new(x0, y + (mark.max(name.height) - mark) / 2.0, mark, mark),
                a,
            );
        }
        f.put_text(
            &name,
            x0 + mark + 16.0,
            y + (mark.max(name.height) - name.height) / 2.0,
        );
        y += mark.max(name.height) + 28.0;
        let done = age >= DONE;
        let line = f.lay_out(
            status(age),
            &Style::body(17.0, alpha(if done { INK } else { MUTED }, a)).weight(if done {
                600
            } else {
                500
            }),
            None,
        );
        f.put_text(&line, x0, y);
        y += 24.0 + 14.0;
        let bar = 360.0;
        f.put(Quad::rect(x0, y, bar, 4.0, alpha(TRACK, a)).radius(2.0));
        let p = (age / DONE).clamp(0.0, 1.0);
        if p > 0.0 {
            f.put(Quad::rect(x0, y, (bar * p).max(4.0), 4.0, alpha(RED, a)).radius(2.0));
        }
        y += 4.0 + 18.0;
        let check = match &sp.check {
            Check::Off => None,
            Check::Checking => Some("Checking for updates\u{2026}".to_string()),
            Check::UpToDate => Some("Up to date".to_string()),
            Check::Found(v) => Some(format!("Krayumi {v} is ready: it's offered in a moment")),
        };
        if let Some(c) = check {
            let laid = f.lay_out(&c, &Style::body(14.0, alpha(MUTED, a)), None);
            f.put_text(&laid, x0, y);
        }
        // the knight, sketched and painted
        if with_picture && let Some(r) = art {
            let rect = Rect::new(
                x0 + LEFT + GAP,
                (win.y + (win.h - ph) / 2.0).round(),
                pw.round(),
                ph.round(),
            );
            let mut buf = MIXED.lock().unwrap_or_else(|e| e.into_inner());
            mix(r, age.min(DONE + 0.01), &mut buf);
            f.picture_faded("splash-knight", r.w, r.h, &buf, rect, a);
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
    fn loaded_early_it_hurries_to_the_painted_picture_then_fades() {
        let t0 = Instant::now();
        let mut sp = Splash::begin(t0, false, false, "");
        assert!(sp.on);
        assert!(sp.tick(false, at(t0, 100)));
        assert_eq!(sp.opacity(at(t0, 100)), 1.0);
        // loaded at 300 ms: the rest of the animation runs HURRY times as fast
        sp.tick(true, at(t0, 300));
        let rest = ((DONE - 0.3) / HURRY * 1000.0) as u64;
        sp.tick(true, at(t0, 300 + rest - 20));
        assert!(
            sp.on && sp.opacity(at(t0, 300 + rest - 20)) == 1.0,
            "still painting"
        );
        sp.tick(true, at(t0, 300 + rest + 5));
        assert!(sp.age(at(t0, 300 + rest + 5)) >= DONE);
        assert!(sp.opacity(at(t0, 300 + rest + 5 + 100)) < 1.0, "fading");
        sp.tick(true, at(t0, 300 + rest + 5 + FADE.as_millis() as u64));
        assert!(!sp.on);
        // well under a second past loading
        assert!(rest < 700);
    }

    #[test]
    fn loaded_late_it_goes_once_loaded() {
        let t0 = Instant::now();
        let mut sp = Splash::begin(t0, false, false, "");
        sp.tick(false, at(t0, 3000));
        assert!(sp.on, "waits on the painted picture while loading");
        sp.tick(true, at(t0, 3100));
        sp.tick(true, at(t0, 3100 + FADE.as_millis() as u64));
        assert!(!sp.on);
    }

    #[test]
    fn never_longer_than_max() {
        let t0 = Instant::now();
        let mut sp = Splash::begin(t0, false, false, "");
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
    fn reduce_motion_is_the_finished_picture_and_goes_at_once() {
        let t0 = Instant::now();
        let mut sp = Splash::begin(t0, true, false, "");
        assert!(sp.on);
        assert_eq!(sp.age(t0), DONE);
        assert_eq!(status(sp.age(t0)), "Ready to draw");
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

    #[test]
    fn the_status_line_follows_the_animation() {
        assert_eq!(status(0.1), "Opening your studio\u{2026}");
        assert_eq!(status(1.2), "Laying out the brushes\u{2026}");
        assert_eq!(status(2.0), "Mixing your colours\u{2026}");
        assert_eq!(status(DONE), "Ready to draw");
    }

    #[test]
    fn the_picture_is_sketched_then_painted() {
        let a = art().expect("the start-up screen's files read");
        let mut out = Vec::new();
        let paper = [
            (PAPER[0] * 255.0) as u8,
            (PAPER[1] * 255.0) as u8,
            (PAPER[2] * 255.0) as u8,
        ];
        let differs = |o: &[u8]| {
            o.chunks(4)
                .filter(|p| {
                    (p[0] as i32 - paper[0] as i32).abs()
                        + (p[1] as i32 - paper[1] as i32).abs()
                        + (p[2] as i32 - paper[2] as i32).abs()
                        > 24
                })
                .count()
        };
        mix(a, 0.0, &mut out);
        let blank = differs(&out);
        mix(a, SKETCH.1, &mut out);
        let sketched = differs(&out);
        mix(a, DONE, &mut out);
        let painted = differs(&out);
        // finished: her painted pixels, every one of them the knight's own
        let n = (a.w * a.h) as usize;
        assert!(blank < n / 200, "nothing at the start ({blank})");
        assert!(sketched > n / 50, "her lines drawn ({sketched})");
        assert!(painted > sketched, "then painted ({painted})");
        let same = (0..n)
            .filter(|&i| {
                (0..3).all(|c| (out[i * 4 + c] as i32 - a.knight[i * 3 + c] as i32).abs() <= 2)
            })
            .count();
        assert!(
            same > n * 80 / 100,
            "the finished picture is the painting ({same}/{n})"
        );
    }
}
