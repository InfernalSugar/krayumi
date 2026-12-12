//! Recording sound into the timeline (S19-T10): scratch dialogue and voice-over straight
//! from a microphone, for timing before the real sound exists.
//!
//! - **Record sound here…** (the timeline's frame menu, or the microphone on a sound's row)
//!   opens the Record sound card: the inputs found on this computer, a live level meter,
//!   a count-in (3, 2, 1 before it starts) and Play while recording (the scene plays from
//!   the frame, so you can talk over the picture).
//! - **Record** (or R) starts it; **Stop** (Space, or Record again) ends it, and the
//!   recording becomes a new sound clip on the frame it started on: kept in the project,
//!   saved and opened with it, mixed, exported and ready for Lip-sync like any sound. One
//!   undo step (the timeline's).
//! - **In step:** the microphone's own delay is taken out (each block says when it was
//!   heard), and so is the delay before playback is heard when recording over it, so what
//!   you said on a frame lands on that frame.

use std::time::{Duration, Instant};

use krayumi_sound::record::{self, Input, Recorder};

use super::Engine;
use crate::state::{Action, State};

/// The frame menu's item (spelt out: practice checks look for it).
pub const OPEN: &str = "Record sound here…";
/// "Record: input <id>|count on|off|play on|off|start|stop|close".
pub const PREFIX: &str = "Record: ";
pub const START: &str = "Record: start";
pub const STOP: &str = "Record: stop";
pub const CLOSE: &str = "Record: close";
/// The count-in (seconds).
pub const COUNT_IN: u64 = 3;

/// Where a recording is.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Phase {
    #[default]
    Ready,
    /// counting in, to start then
    Counting(Instant),
    /// keeping what it hears since then
    Recording(Instant),
}

/// The Record sound card (in [`State::recording`]).
#[derive(Debug, Clone, Default)]
pub struct RecordUi {
    pub inputs: Vec<Input>,
    /// the input picked (None: the system's own)
    pub input: Option<String>,
    pub count_in: bool,
    pub with_play: bool,
    pub phase: Phase,
    /// the scene frame it records onto
    pub at: i64,
    /// the meter: the level now (0–1), held a moment as meters do
    pub level: f32,
    pub seconds: f64,
    pub note: String,
    /// recordings made (for practice and their names)
    pub made: u32,
}

/// Opens the card on the frame shown, listening to the input (the meter moves at once).
pub fn open(e: &mut Engine, s: &mut State) {
    let was = s.recording.take().unwrap_or(RecordUi {
        count_in: true,
        ..Default::default()
    });
    let inputs = if e.recorder.as_ref().is_some_and(|r| r.is_fake()) {
        vec![Input {
            id: "sample".into(),
            name: "Sample voice".into(),
        }]
    } else {
        record::inputs()
    };
    let input = was
        .input
        .clone()
        .filter(|i| inputs.iter().any(|x| &x.id == i));
    s.recording = Some(RecordUi {
        inputs,
        input,
        phase: Phase::Ready,
        at: s.sound.cut_start + s.frame as i64,
        level: 0.0,
        seconds: 0.0,
        note: String::new(),
        ..was
    });
    listen(e, s);
}

/// The input picked opened for the meter (a made-up one kept: checks).
fn listen(e: &mut Engine, s: &mut State) {
    if e.recorder.as_ref().is_some_and(|r| r.is_fake()) {
        return;
    }
    let id = s.recording.as_ref().and_then(|u| u.input.clone());
    e.recorder = None;
    match Recorder::open(id.as_deref()) {
        Ok(r) => e.recorder = Some(r),
        Err(why) => {
            if let Some(u) = s.recording.as_mut() {
                u.note = format!("Can't listen: {why}.");
            }
        }
    }
}

/// Starts (after the count-in, if it's on).
fn start(e: &mut Engine, s: &mut State) {
    let Some(u) = s.recording.as_mut() else {
        return;
    };
    if u.phase != Phase::Ready {
        return;
    }
    if e.recorder.is_none() {
        u.note = "No microphone to record from.".into();
        return;
    }
    // (on the frame shown now)
    u.at = s.sound.cut_start + s.frame as i64;
    u.note.clear();
    let now = Instant::now();
    u.phase = if u.count_in {
        Phase::Counting(now + Duration::from_secs(COUNT_IN))
    } else {
        Phase::Counting(now)
    };
    if s.playing {
        s.actions.push(Action::Stop);
    }
}

/// Stops: what it kept becomes a sound clip on its frame.
fn stop(e: &mut Engine, s: &mut State) {
    let Some(u) = s.recording.as_mut() else {
        return;
    };
    let phase = std::mem::take(&mut u.phase);
    let Phase::Recording(_) = phase else {
        return;
    };
    let with_play = u.with_play;
    let at = u.at;
    let Some(r) = e.recorder.as_ref() else {
        return;
    };
    let mut samples = r.stop();
    if with_play && s.playing {
        s.actions.push(Action::Stop);
    }
    // (talking over playback: you hear the picture's sound late by the output's delay, and
    // answer it that much later)
    if with_play {
        let late = e.sound.output_delay();
        let n = (late.as_secs_f64() * record::RATE as f64).round() as usize;
        samples.drain(..n.min(samples.len()));
    }
    if samples.len() < record::RATE as usize / 10 {
        if let Some(u) = s.recording.as_mut() {
            u.note = "Too short to keep: record for longer.".into();
        }
        return;
    }
    let made = s.recording.as_ref().map_or(0, |u| u.made) + 1;
    let name = format!("Recording {made}.wav");
    // (the clip goes on the frame it started on)
    let shown = s.frame;
    s.frame = (at - s.sound.cut_start).max(0) as u32;
    let ok = super::sound::add_sound(e, s, &name, record::wav(&samples));
    s.frame = shown;
    if ok && let Some(u) = s.recording.as_mut() {
        u.made = made;
        u.note = format!(
            "Recording {made} ({:.1} s) is on the timeline from frame {}.",
            samples.len() as f64 / record::RATE as f64,
            at - s.sound.cut_start + 1
        );
    }
    s.project.unsaved = true;
}

/// Each pass while the card is open: the meter, the count-in running out, the time so far.
/// Whether it changed.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(u) = s.recording.as_mut() else {
        // (the microphone let go once the card's closed; a made-up one stays: previews)
        if e.recorder.as_ref().is_some_and(|r| !r.is_fake()) {
            e.recorder = None;
        }
        return false;
    };
    let Some(r) = e.recorder.as_ref() else {
        return false;
    };
    r.speak(Instant::now());
    let peak = r.shared.take_peak();
    // (falls back slowly, rises at once)
    u.level = peak.max(u.level * 0.85);
    if r.failed() && u.note.is_empty() {
        u.note = "The microphone stopped working.".into();
    }
    let now = Instant::now();
    match u.phase {
        Phase::Counting(at) if now >= at => {
            r.start(at);
            u.phase = Phase::Recording(at);
            if u.with_play && !s.playing {
                s.frame = (u.at - s.sound.cut_start).max(0) as u32;
                s.actions.push(Action::Play);
            }
        }
        Phase::Recording(_) => {
            u.seconds = r.seconds();
            if u.seconds >= (record::MOST_MINUTES * 60) as f64 {
                stop(e, s);
            }
        }
        _ => {}
    }
    true
}

/// When it next needs a pass: often while the card is open (the meter moves).
pub fn next_tick_at(s: &State) -> Option<Instant> {
    s.recording
        .as_ref()
        .map(|_| Instant::now() + Duration::from_millis(33))
}

/// The count-in's number showing (3, 2, 1), or None.
pub fn counting(u: &RecordUi) -> Option<u64> {
    match u.phase {
        Phase::Counting(at) => {
            let left = at.saturating_duration_since(Instant::now());
            (!left.is_zero()).then(|| left.as_secs() + 1)
        }
        _ => None,
    }
}

/// The card's actions. Whether it was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        open(e, s);
        return true;
    }
    let Some(op) = name.strip_prefix(PREFIX) else {
        return false;
    };
    if s.recording.is_none() {
        return true;
    }
    match op {
        "start" => start(e, s),
        "stop" => stop(e, s),
        "toggle" => {
            let ready = s
                .recording
                .as_ref()
                .is_some_and(|u| u.phase == Phase::Ready);
            if ready {
                start(e, s)
            } else if let Some(u) = s.recording.as_mut()
                && matches!(u.phase, Phase::Counting(_))
            {
                u.phase = Phase::Ready;
            } else {
                stop(e, s)
            }
        }
        "close" => {
            stop(e, s);
            s.recording = None;
            if e.recorder.as_ref().is_some_and(|r| !r.is_fake()) {
                e.recorder = None;
            }
        }
        _ => {
            let (k, v) = op.split_once(' ').unwrap_or((op, ""));
            let Some(u) = s.recording.as_mut() else {
                return true;
            };
            if u.phase != Phase::Ready {
                return true;
            }
            match k {
                "input" => {
                    u.input = (!v.is_empty() && v != "default").then(|| v.to_string());
                    listen(e, s);
                }
                "count" => u.count_in = v == "on",
                "play" => u.with_play = v == "on",
                _ => {}
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// A voice made up of tone bursts (so lip-sync and peaks have something), `secs` long.
    fn voice(secs: f32) -> Vec<f32> {
        let n = (secs * record::RATE as f32) as usize;
        (0..n)
            .map(|i| {
                let t = i as f32 / record::RATE as f32;
                let on = (t * 4.0).fract() < 0.6;
                if on {
                    (t * 220.0 * std::f32::consts::TAU).sin() * 0.4
                } else {
                    0.0
                }
            })
            .collect()
    }

    #[test]
    fn a_recording_lands_on_the_frame_it_started_on_and_comes_back_from_the_file() {
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(160, 90);
        e.recorder = Some(Recorder::fake());
        e.tick(&mut s, Instant::now());
        let before = s.sound.clips.len();
        s.frame = 6;
        assert!(apply(&mut e, &mut s, OPEN));
        assert!(apply(&mut e, &mut s, "Record: count off"));
        assert!(apply(&mut e, &mut s, START));
        // the count-in (none) runs out on the next pass: recording from then
        tick(&mut e, &mut s);
        let Some(Phase::Recording(from)) = s.recording.as_ref().map(|u| u.phase) else {
            panic!("not recording: {:?}", s.recording.as_ref().map(|u| u.phase));
        };
        // the microphone hands over a second of voice, its first block heard 20 ms early
        let v = voice(1.0);
        let early = (record::RATE as usize) / 50;
        let r = e.recorder.as_ref().unwrap();
        r.feed(&v[..4800], from - Duration::from_millis(20));
        r.feed(
            &v[4800..],
            from - Duration::from_millis(20) + Duration::from_millis(100),
        );
        assert!(tick(&mut e, &mut s));
        assert!(s.recording.as_ref().unwrap().level > 0.3, "the meter moves");
        assert!(apply(&mut e, &mut s, STOP));
        // decoded off the window's thread, then on the timeline
        let t = Instant::now();
        while s.sound.clips.len() == before && t.elapsed() < Duration::from_secs(10) {
            e.tick(&mut s, Instant::now());
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(s.sound.clips.len(), before + 1);
        let c = s.sound.clips.last().unwrap().clone();
        assert_eq!(c.name, "Recording 1");
        assert_eq!(c.start, s.sound.cut_start + 6, "on the frame it started on");
        // its length: the voice less what was heard before the start
        let secs = (v.len() - early) as f64 / record::RATE as f64;
        let fps = s.fps as f64;
        assert!(
            (c.frames as f64 - secs * fps).abs() <= 1.5,
            "{} frames",
            c.frames
        );
        // kept with the project: its file's bytes are there to save
        assert!(e.sound.added.contains_key(&c.file));
        let bytes = e.sound.added[&c.file].clone();
        let pcm = krayumi_sound::decode::decode(&bytes, "wav", None).unwrap();
        assert_eq!(pcm.len(), v.len() - early);
        assert!(
            (pcm.left[1000] - v[early + 1000]).abs() < 1e-3,
            "the voice, in step"
        );
        assert_eq!(s.recording.as_ref().unwrap().made, 1);
        // undone in one step
        assert!(e.apply(&mut s, &Action::Undo));
        e.tick(&mut s, Instant::now());
        assert_eq!(s.sound.clips.len(), before);
    }

    #[test]
    fn the_count_in_counts_down_and_too_short_isnt_kept() {
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(160, 90);
        e.recorder = Some(Recorder::fake());
        e.tick(&mut s, Instant::now());
        apply(&mut e, &mut s, OPEN);
        assert!(s.recording.as_ref().unwrap().count_in, "on to begin with");
        apply(&mut e, &mut s, START);
        let u = s.recording.as_ref().unwrap();
        assert_eq!(counting(u), Some(3));
        tick(&mut e, &mut s);
        assert!(matches!(
            s.recording.as_ref().unwrap().phase,
            Phase::Counting(_)
        ));
        // R again during the count-in: back to ready
        apply(&mut e, &mut s, "Record: toggle");
        assert_eq!(s.recording.as_ref().unwrap().phase, Phase::Ready);
        // a blip isn't kept
        apply(&mut e, &mut s, "Record: count off");
        apply(&mut e, &mut s, START);
        tick(&mut e, &mut s);
        let before = s.sound.clips.len();
        apply(&mut e, &mut s, STOP);
        assert_eq!(s.sound.clips.len(), before);
        assert!(s.recording.as_ref().unwrap().note.contains("Too short"));
        apply(&mut e, &mut s, CLOSE);
        assert!(s.recording.is_none());
        // (a made-up input is kept: only a real microphone is let go)
        assert!(e.recorder.as_ref().is_some_and(|r| r.is_fake()));
    }
}
