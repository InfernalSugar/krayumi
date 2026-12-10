//! The sound mixer (S23-T16): each sound's level, mute and solo, its fades and volume keys,
//! and a master meter. Playback and exports hear the same mix (`krayumi_sound::Envelope`).
//!
//! Actions (one undo step each; the timeline's history records the clips):
//! - `Sound mix: <clip> level <gain>` (0–4; 1 as recorded)
//! - `Sound mix: <clip> mute|solo on|off`
//! - `Sound mix: <clip> fade-in|fade-out <frames>`
//! - `Sound mix: <clip> key <frame in clip> <gain>`, `… unkey <frame>`, `… clear-keys`
//! - `Sound mix: <clip> duck <other clip> <gain>`: keys that dip this clip to `gain` while
//!   the other plays (down over 6 frames before it, back up over 6 after): music under
//!   dialogue.

use super::{MAX_FADE, MAX_GAIN};
use crate::shell::engine::Engine;
use crate::state::State;

pub const OPEN: &str = "Sound mixer…";
pub const CLOSE: &str = "Sound mixer close";
pub const PREFIX: &str = "Sound mix: ";
/// How long a duck takes to go down and come back up (frames).
pub const DUCK_RAMP: i64 = 6;

/// The card's state ([`State::sound_mixer`]).
#[derive(Debug, Clone, PartialEq)]
pub struct MixerUi {
    /// the clip whose fades and keys are shown
    pub pick: usize,
    /// the master meter: the loudest sample lately (eased down), and its peak hold
    pub meter: f32,
    pub hold: f32,
    /// a level slider is held (its change becomes one step once let go)
    pub held: bool,
    /// when the meter last moved
    pub last: Option<std::time::Instant>,
    /// the gain a new key gets
    pub key_gain: f32,
    /// how low a duck goes
    pub duck_gain: f32,
}

impl Default for MixerUi {
    fn default() -> Self {
        MixerUi {
            pick: 0,
            meter: 0.0,
            hold: 0.0,
            held: false,
            last: None,
            key_gain: 1.0,
            duck_gain: 0.3,
        }
    }
}

impl MixerUi {
    pub fn new() -> MixerUi {
        MixerUi::default()
    }
}

/// A gain in decibels, for showing ("−∞ dB" for silence).
pub fn db(g: f32) -> String {
    if g <= 0.0001 {
        "−∞ dB".into()
    } else {
        let d = 20.0 * g.log10();
        let d = (d * 10.0).round() / 10.0;
        if d > 0.0 {
            format!("+{d:.1} dB")
        } else if d < 0.0 {
            format!("−{:.1} dB", -d)
        } else {
            "0 dB".into()
        }
    }
}

fn on(v: &str) -> Option<bool> {
    match v {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

/// The keys that duck a clip starting on scene frame `start` while another plays from
/// `o_start` for `o_len` frames, merged into `keys` (frames in the clip).
pub fn duck(keys: &mut Vec<(i64, f32)>, start: i64, len: u32, o_start: i64, o_len: u32, gain: f32) {
    let (a, b) = (o_start - start, o_start - start + o_len as i64);
    let len = len as i64;
    if b <= 0 || a >= len {
        return;
    }
    let level = |keys: &Vec<(i64, f32)>, f: i64| {
        super::ClipMix {
            keys: keys.clone(),
            ..Default::default()
        }
        .key_gain(f as f64)
    };
    let (before, after) = (level(keys, a - DUCK_RAMP), level(keys, b + DUCK_RAMP));
    keys.retain(|k| k.0 < a - DUCK_RAMP || k.0 > b + DUCK_RAMP);
    keys.push((a - DUCK_RAMP, before));
    keys.push((a, gain));
    keys.push((b, gain));
    keys.push((b + DUCK_RAMP, after));
    keys.retain(|k| (0..=len).contains(&k.0) || k.0 == a - DUCK_RAMP || k.0 == b + DUCK_RAMP);
    keys.sort_by_key(|k| k.0);
    keys.dedup_by_key(|k| k.0);
}

/// For the live preview (`Sound mix: sample`): a stand-in music bed under the demo's line of
/// dialogue (never in a project from a file: it has no sound of its own).
pub fn add_sample(s: &mut State) {
    if s.sound.from_file || s.sound.clips.iter().any(|c| c.name == "music") {
        return;
    }
    s.sound.clips.insert(
        0,
        super::SoundClip {
            name: "music".into(),
            file: String::new(),
            start: 0,
            gain: 1.0,
            muted: false,
            frames: 48,
            peaks: std::sync::Arc::new(
                (0..48)
                    .map(|k| 0.45 + 0.35 * ((k as f32 * 1.7).sin() * (k as f32 * 0.6).cos()).abs())
                    .collect(),
            ),
            failed: None,
            mix: Default::default(),
        },
    );
    if let Some(d) = s.sound.clips.get_mut(1)
        && d.peaks.is_empty()
    {
        d.peaks = std::sync::Arc::new(
            (0..d.frames)
                .map(|k| 0.25 + 0.6 * ((k as f32 * 2.3).sin().abs()))
                .collect(),
        );
    }
}

/// The scene's sounds drawn as the timeline shows them (lanes, waveforms, the volume line,
/// keys and fades), `w` × `h`, as SVG: the live preview's picture.
pub fn mix_svg(s: &State, w: u32, h: u32) -> String {
    let (w, h) = (w as f32, h as f32);
    let clips = &s.sound.clips;
    let end = clips
        .iter()
        .map(|c| c.start + c.frames as i64)
        .max()
        .unwrap_or(24)
        .max(24) as f32;
    let first = clips.iter().map(|c| c.start).min().unwrap_or(0).min(0) as f32;
    let (left, right) = (16.0, w - 16.0);
    let fw = (right - left) / (end - first);
    let lane = ((h - 40.0) / clips.len().max(1) as f32).min(90.0);
    let mut o = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}'><rect width='{w}' height='{h}' fill='#1E2A24'/>"
    );
    let solo = super::any_solo(clips);
    for (i, c) in clips.iter().enumerate() {
        let y = 20.0 + i as f32 * lane;
        let (top, bot) = (y + 18.0, y + lane - 8.0);
        let x0 = left + (c.start as f32 - first) * fw;
        let heard = super::heard(c, solo);
        let op = if heard { 1.0 } else { 0.4 };
        o += &format!(
            "<text x='{left}' y='{}' font-family='sans-serif' font-size='12' font-weight='700' fill='#E8F0EA' opacity='{op}'>{}{}</text>",
            y + 12.0,
            c.name,
            if c.mix.solo {
                " · solo"
            } else if c.muted {
                " · muted"
            } else {
                ""
            }
        );
        o += &format!(
            "<rect x='{x0}' y='{top}' width='{}' height='{}' rx='5' fill='#2C4A3B' opacity='{op}'/>",
            c.frames as f32 * fw,
            bot - top
        );
        let mid = (top + bot) / 2.0;
        for (k, v) in c.peaks.iter().enumerate() {
            // (the waveform as it's heard: shaped by the fades and keys)
            let g = c.gain * c.mix.gain_at(k as f64 + 0.5, c.frames);
            let bh = (v * g).min(1.0) * (bot - top - 6.0);
            o += &format!(
                "<rect x='{}' y='{}' width='{}' height='{}' fill='#7FD1A0' opacity='{}'/>",
                x0 + k as f32 * fw + 0.5,
                mid - bh / 2.0,
                (fw - 1.0).max(1.0),
                bh.max(1.0),
                0.8 * op
            );
        }
        // the volume line (0 at the bottom, ×2 at the top)
        let gy = |g: f32| bot - 3.0 - (g / 2.0).clamp(0.0, 1.0) * (bot - top - 6.0);
        let pts: Vec<String> = (0..=c.frames)
            .map(|k| {
                format!(
                    "{},{}",
                    x0 + k as f32 * fw,
                    gy(c.gain * c.mix.gain_at(k as f64, c.frames))
                )
            })
            .collect();
        o += &format!(
            "<polyline points='{}' fill='none' stroke='#FFFFFF' stroke-width='2' opacity='{op}'/>",
            pts.join(" ")
        );
        for k in &c.mix.keys {
            o += &format!(
                "<circle cx='{}' cy='{}' r='4.5' fill='#FFFFFF' stroke='#2C4A3B'/>",
                x0 + k.0 as f32 * fw,
                gy(c.gain * k.1)
            );
        }
    }
    let px = left + ((s.sound.cut_start + s.frame as i64) as f32 - first) * fw;
    o += &format!(
        "<rect x='{}' y='8' width='2' height='{}' fill='#E8492F'/></svg>",
        px - 1.0,
        h - 16.0
    );
    o
}

/// Opens, closes, or changes the mix. Returns whether it was the mixer's.
pub fn apply(_e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        let mut ui = s.sound_mixer.take().unwrap_or_default();
        ui.pick = ui.pick.min(s.sound.clips.len().saturating_sub(1));
        s.sound_mixer = Some(ui);
        return true;
    }
    if name == CLOSE {
        s.sound_mixer = None;
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    change(s, rest);
    true
}

/// A `Sound mix: …` action's words (after the prefix) applied to the clips.
pub fn change(s: &mut State, rest: &str) {
    if rest == "sample" {
        add_sample(s);
        return;
    }
    let w: Vec<&str> = rest.split_whitespace().collect();
    let Some(i) = w.first().and_then(|v| v.parse::<usize>().ok()) else {
        return;
    };
    if i >= s.sound.clips.len() {
        return;
    }
    let num = |k: usize| {
        w.get(k)
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
    };
    let others: Vec<(i64, u32)> = s.sound.clips.iter().map(|c| (c.start, c.frames)).collect();
    let c = &mut s.sound.clips[i];
    match w.get(1).copied() {
        Some("level") => {
            if let Some(g) = num(2) {
                c.gain = (g as f32).clamp(0.0, MAX_GAIN);
            }
        }
        Some("mute") => {
            if let Some(v) = w.get(2).and_then(|v| on(v)) {
                c.muted = v;
            }
        }
        Some("solo") => {
            if let Some(v) = w.get(2).and_then(|v| on(v)) {
                c.mix.solo = v;
            }
        }
        Some("fade-in") => {
            if let Some(n) = num(2) {
                c.mix.fade_in = (n.max(0.0) as u32).min(MAX_FADE);
            }
        }
        Some("fade-out") => {
            if let Some(n) = num(2) {
                c.mix.fade_out = (n.max(0.0) as u32).min(MAX_FADE);
            }
        }
        Some("key") => {
            if let (Some(f), Some(g)) = (num(2), num(3)) {
                let f = f.round() as i64;
                c.mix.keys.retain(|k| k.0 != f);
                c.mix.keys.push((f, (g as f32).clamp(0.0, MAX_GAIN)));
                c.mix.keys.sort_by_key(|k| k.0);
            }
        }
        Some("unkey") => {
            if let Some(f) = num(2) {
                let f = f.round() as i64;
                c.mix.keys.retain(|k| k.0 != f);
            }
        }
        Some("clear-keys") => c.mix.keys.clear(),
        Some("duck") => {
            if let (Some(j), Some(g)) = (w.get(2).and_then(|v| v.parse::<usize>().ok()), num(3))
                && j != i
                && let Some(&(os, ol)) = others.get(j)
            {
                let (st, len) = (c.start, c.frames);
                duck(
                    &mut c.mix.keys,
                    st,
                    len,
                    os,
                    ol,
                    (g as f32).clamp(0.0, MAX_GAIN),
                );
            }
        }
        _ => {}
    }
}

/// The meter follows what's played: the loudest sample since the last look, falling back
/// over about a third of a second; the hold over two seconds. Returns whether it moved.
pub fn tick(e: &mut Engine, s: &mut State, now: std::time::Instant) -> bool {
    let Some(ui) = s.sound_mixer.as_mut() else {
        return false;
    };
    let dt = ui
        .last
        .map_or(0.0, |l| now.saturating_duration_since(l).as_secs_f32())
        .min(0.5);
    ui.last = Some(now);
    let peak = e.sound.take_peak();
    let was = (ui.meter, ui.hold);
    let fall = (-dt / 0.3).exp();
    ui.meter = peak.max(ui.meter * fall);
    if ui.meter < 0.001 {
        ui.meter = 0.0;
    }
    ui.hold = ui.meter.max(ui.hold - dt * 0.5).max(0.0);
    (ui.meter, ui.hold) != was
}

/// While the meter shows something (or a play may make it), it's looked at 30 times a
/// second.
pub fn next_tick_at(s: &State, playing: bool) -> Option<std::time::Instant> {
    let ui = s.sound_mixer.as_ref()?;
    (playing || ui.meter > 0.0 || ui.hold > 0.0)
        .then(|| std::time::Instant::now() + std::time::Duration::from_millis(33))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_duck_dips_the_music_under_the_line_and_back() {
        // music from scene frame 0, 200 frames; a line on frames 50–80
        let mut keys = Vec::new();
        duck(&mut keys, 0, 200, 50, 30, 0.25);
        assert_eq!(keys, vec![(44, 1.0), (50, 0.25), (80, 0.25), (86, 1.0)]);
        let m = super::super::ClipMix {
            keys,
            ..Default::default()
        };
        assert_eq!(m.key_gain(20.0), 1.0);
        assert_eq!(m.key_gain(65.0), 0.25);
        assert!((m.key_gain(47.0) - 0.625).abs() < 1e-6);
        assert_eq!(m.key_gain(150.0), 1.0);
    }

    #[test]
    fn decibels_read_as_people_say_them() {
        assert_eq!(db(1.0), "0 dB");
        assert_eq!(db(0.5), "−6.0 dB");
        assert_eq!(db(2.0), "+6.0 dB");
        assert_eq!(db(0.0), "−∞ dB");
    }
}
