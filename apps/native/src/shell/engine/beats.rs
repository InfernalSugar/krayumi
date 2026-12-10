//! Find beats: the beats of a sound clip found (`krayumi_sound::beats`, off the window's
//! thread) and placed as markers on the scene's frames, to time drawings to the music.
//!
//! The dialog shows the tempo and each beat's strength; markers can go on every beat, every
//! 2nd or 4th, or only on each bar's first beat (with the bar's number as the label). A
//! placed beat keeps its strength in the file (`Marker::strength`): the timeline draws
//! stronger beats taller, and "Replace" or "Remove beat markers" only touch those, never
//! markers placed by hand. Placing or removing is one undo step (the timeline's).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

use krayumi_sound::beats::{self, Beats};

use super::Engine;
use crate::state::State;

/// The dialog's actions.
pub const OPEN: &str = "Beats: open ";
pub const PLACE: &str = "Beats: place";
pub const REMOVE: &str = "Beats: remove";
pub const CLOSE: &str = "Beats: close";

/// Which beats get a marker.
pub const EVERY: [(u32, &str); 4] = [
    (1, "Every beat"),
    (2, "Every 2nd"),
    (4, "Every 4th"),
    (0, "Bars only"),
];

/// The Find beats dialog (in [`State::beats`]).
#[derive(Debug, Clone, PartialEq)]
pub struct BeatsUi {
    /// the clip (index in the open scene's clips)
    pub clip: usize,
    /// what was found (none: still listening, or nothing)
    pub found: Option<Arc<Beats>>,
    pub busy: bool,
    pub error: String,
    /// a marker on every beat (1), every 2nd (2), every 4th (4), or each bar's first (0)
    pub every: u32,
    /// beats a bar
    pub per_bar: u32,
    /// the beat bars start on, as found (`beats::bar_phase`), and moved on from it by hand
    pub phase: u32,
    pub shift: u32,
    /// the beat markers placed before go first
    pub replace: bool,
    /// a bar's first beat labelled "Bar n"
    pub label_bars: bool,
}

impl BeatsUi {
    fn new(clip: usize) -> BeatsUi {
        BeatsUi {
            clip,
            found: None,
            busy: true,
            error: String::new(),
            every: 1,
            per_bar: 4,
            phase: 0,
            shift: 0,
            replace: true,
            label_bars: true,
        }
    }

    /// The beat bars start on (0 to `per_bar` − 1).
    pub fn bar_start(&self) -> u32 {
        (self.phase + self.shift) % self.per_bar.max(1)
    }

    /// The design's example: a track at 128 BPM, found.
    pub fn demo() -> BeatsUi {
        let step = krayumi_sound::RATE as f64 * 60.0 / 128.0;
        let beats = (0..32)
            .map(|i| beats::Beat {
                sample: (12_000.0 + i as f64 * step) as u64,
                strength: if i % 4 == 0 {
                    1.0
                } else if i % 2 == 0 {
                    0.7
                } else {
                    0.45
                },
                low: if i % 4 == 0 { 1.0 } else { 0.5 },
            })
            .collect();
        BeatsUi {
            found: Some(Arc::new(Beats { bpm: 128.0, beats })),
            busy: false,
            ..BeatsUi::new(0)
        }
    }
}

/// A search for the beats going on.
#[derive(Default)]
pub struct BeatsJob {
    rx: Option<mpsc::Receiver<Option<Beats>>>,
    cancel: Arc<AtomicBool>,
}

/// Opens the dialog on clip `clip` and starts listening.
pub fn open(e: &mut Engine, s: &mut State, clip: usize) {
    cancel(e);
    let Some(c) = s.sound.clips.get(clip) else {
        return;
    };
    let mut ui = BeatsUi::new(clip);
    let slot = e.sound.slot(&c.file).cloned();
    match (&c.failed, slot) {
        (Some(_), _) | (None, None) => {
            ui.busy = false;
            ui.error = "This sound can’t be read, so its beats can’t be found.".into();
        }
        (None, Some(slot)) => {
            let (tx, rx) = mpsc::channel();
            let stop = Arc::new(AtomicBool::new(false));
            let stop2 = stop.clone();
            let spawned = std::thread::Builder::new()
                .name("beats".into())
                .spawn(move || {
                    let found = slot.wait().ok().and_then(|pcm| beats::find(&pcm, &stop2));
                    let _ = tx.send(found);
                });
            if spawned.is_ok() {
                e.beats = BeatsJob {
                    rx: Some(rx),
                    cancel: stop,
                };
            } else {
                ui.busy = false;
                ui.error = "Couldn’t start listening.".into();
            }
        }
    }
    s.beats = Some(ui);
}

/// Stops listening (the dialog stays).
pub fn cancel(e: &mut Engine) {
    e.beats.cancel.store(true, Ordering::Relaxed);
    e.beats.rx = None;
}

/// Each frame: the beats, once found. Whether anything changed.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(rx) = &e.beats.rx else {
        return false;
    };
    let Ok(found) = rx.try_recv() else {
        return false;
    };
    e.beats.rx = None;
    if let Some(ui) = &mut s.beats {
        ui.busy = false;
        match found {
            Some(b) => {
                ui.phase = beats::bar_phase(&b, ui.per_bar as usize) as u32;
                ui.shift = 0;
                ui.found = Some(Arc::new(b));
            }
            None => {
                ui.error = "No steady beat was found in this sound.".into();
            }
        }
    }
    true
}

/// When [`tick`] next has something to do: soon while listening.
pub fn next_tick_at(e: &Engine) -> Option<std::time::Instant> {
    e.beats
        .rx
        .is_some()
        .then(|| std::time::Instant::now() + std::time::Duration::from_millis(50))
}

/// The markers the dialog would place: (scene frame, label, strength), in order, one a
/// frame.
pub fn plan(s: &State, ui: &BeatsUi) -> Vec<(u32, String, f32)> {
    let (Some(b), Some(c)) = (&ui.found, s.sound.clips.get(ui.clip)) else {
        return Vec::new();
    };
    let per = ui.per_bar.max(1) as i64;
    let first = ui.bar_start() as i64;
    let fps = s.fps.max(1);
    let mut out: Vec<(u32, String, f32)> = Vec::new();
    // the bars counted from the first bar line in the sound
    let mut bar = 0;
    for (i, beat) in b.beats.iter().enumerate() {
        let k = (i as i64 - first).rem_euclid(per);
        let downbeat = k == 0;
        if downbeat {
            bar += 1;
        }
        let keep = match ui.every {
            0 => downbeat,
            n => (i as i64 - first).rem_euclid(n as i64) == 0,
        };
        if !keep {
            continue;
        }
        let Some(at) = b.frame(i, fps).map(|f| c.start + f) else {
            continue;
        };
        let Ok(at) = u32::try_from(at) else {
            continue;
        };
        // a beat before the first bar line belongs to no bar
        let label = if downbeat && ui.label_bars && bar > 0 {
            format!("Bar {bar}")
        } else {
            String::new()
        };
        match out.last_mut() {
            // two beats on one frame (a very fast tempo): the stronger
            Some(last) if last.0 == at => {
                if beat.strength > last.2 {
                    *last = (at, label, beat.strength);
                }
            }
            _ => out.push((at, label, beat.strength)),
        }
    }
    out
}

/// The beat markers in the open scene (placed by Find beats).
pub fn placed(s: &State) -> usize {
    s.cuts
        .open_scene()
        .markers
        .iter()
        .filter(|m| m.strength.is_some())
        .count()
}

/// Places the markers (replacing the beat markers placed before, if asked) and closes the
/// dialog: one undo step.
pub fn place(e: &mut Engine, s: &mut State) {
    let Some(ui) = s.beats.clone() else {
        return;
    };
    let want = plan(s, &ui);
    if want.is_empty() {
        return;
    }
    let si = s.cuts.scene;
    let bpm = ui.found.as_ref().map_or(0.0, |b| b.bpm);
    let scenes = s.cuts.edit();
    let Some(sc) = scenes.get_mut(si) else {
        return;
    };
    if ui.replace {
        sc.markers.retain(|m| m.strength.is_none());
    }
    let mut n = 0;
    for (frame, label, strength) in want {
        // a marker already there (one placed by hand) stays as it is
        if sc.markers.iter().any(|m| m.frame == frame) {
            continue;
        }
        sc.markers.push(ppstudio::Marker {
            frame,
            label,
            strength: Some(strength),
        });
        n += 1;
    }
    sc.markers.sort_by_key(|m| m.frame);
    cancel(e);
    s.beats = None;
    s.project.note = format!(
        "Placed {n} beat marker{} ({:.0} beats a minute).",
        if n == 1 { "" } else { "s" },
        bpm
    );
}

/// Takes off the beat markers Find beats placed (markers placed by hand stay): one undo
/// step.
pub fn remove(s: &mut State) {
    let n = placed(s);
    if n == 0 {
        return;
    }
    let si = s.cuts.scene;
    if let Some(sc) = s.cuts.edit().get_mut(si) {
        sc.markers.retain(|m| m.strength.is_none());
    }
    s.project.note = format!("Removed {n} beat marker{}.", if n == 1 { "" } else { "s" });
}

/// The marker nearest scene frame `at` in this cut, within `reach` frames (cut frames).
pub fn snap(s: &State, at: i64, reach: i64) -> Option<i64> {
    super::frames::cut_markers(s)
        .into_iter()
        .map(|(f, _)| f as i64)
        .filter(|f| (f - at).abs() <= reach)
        .min_by_key(|f| (f - at).abs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::sound::SoundClip;
    use krayumi_sound::beats::Beat;

    fn with_clip(start: i64) -> State {
        let mut s = State::demo();
        s.fps = 24;
        s.sound.clips = vec![SoundClip {
            mix: Default::default(),
            name: "song".into(),
            file: "song.wav".into(),
            start,
            gain: 1.0,
            muted: false,
            frames: 200,
            peaks: Arc::default(),
            failed: None,
        }];
        s
    }

    /// Beats every half second (12 frames at 24 fps) from 0.25 s, the first of each four
    /// strongest.
    fn found(n: usize) -> Arc<Beats> {
        let r = krayumi_sound::RATE as u64;
        Arc::new(Beats {
            bpm: 120.0,
            beats: (0..n)
                .map(|i| Beat {
                    sample: r / 4 + i as u64 * r / 2,
                    strength: if i % 4 == 1 { 1.0 } else { 0.5 },
                    low: 0.5,
                })
                .collect(),
        })
    }

    #[test]
    fn the_plan_follows_the_choices() {
        let s = with_clip(10);
        let mut ui = BeatsUi::new(0);
        ui.found = Some(found(9));
        ui.busy = false;
        // bars start on the second beat found
        ui.phase = 1;
        let frames = |p: Vec<(u32, String, f32)>| p.into_iter().map(|m| m.0).collect::<Vec<_>>();
        // 0.25 s = frame 6, then every 12; the clip starts on scene frame 10
        assert_eq!(
            frames(plan(&s, &ui)),
            [16, 28, 40, 52, 64, 76, 88, 100, 112]
        );
        let p = plan(&s, &ui);
        assert_eq!(p[0].1, "", "a beat before the first bar line has no bar");
        assert_eq!(p[1].1, "Bar 1");
        assert_eq!(p[5].1, "Bar 2");
        assert_eq!(p[1].2, 1.0);
        ui.every = 2;
        assert_eq!(frames(plan(&s, &ui)), [28, 52, 76, 100]);
        ui.every = 0;
        assert_eq!(frames(plan(&s, &ui)), [28, 76]);
        // the bar line moved on a beat; three beats a bar
        ui.shift = 1;
        assert_eq!(frames(plan(&s, &ui)), [40, 88]);
        ui.shift = 0;
        ui.per_bar = 3;
        assert_eq!(frames(plan(&s, &ui)), [28, 64, 100]);
        ui.label_bars = false;
        assert!(plan(&s, &ui).iter().all(|m| m.1.is_empty()));
    }

    #[test]
    fn beats_before_the_scene_are_left_out() {
        let s = with_clip(-20);
        let mut ui = BeatsUi::new(0);
        ui.found = Some(found(4));
        // frames 6, 18, 30, 42 of the sound: -14, -2, 10, 22 of the scene
        assert_eq!(
            plan(&s, &ui).into_iter().map(|m| m.0).collect::<Vec<_>>(),
            [10, 22]
        );
    }

    #[test]
    fn placing_keeps_hand_markers_and_replaces_beats() {
        let mut e = Engine::new(64, 64);
        let mut s = with_clip(0);
        // a marker by hand on frame 18 (a beat falls there too) and one on 3
        let si = s.cuts.scene;
        s.cuts.edit()[si].markers = vec![
            ppstudio::Marker {
                frame: 3,
                label: "hit".into(),
                strength: None,
            },
            ppstudio::Marker {
                frame: 18,
                label: "line".into(),
                strength: None,
            },
        ];
        let mut ui = BeatsUi::new(0);
        ui.found = Some(found(4));
        ui.busy = false;
        s.beats = Some(ui.clone());
        place(&mut e, &mut s);
        assert!(s.beats.is_none());
        let m = &s.cuts.open_scene().markers;
        assert_eq!(
            m.iter()
                .map(|m| (m.frame, m.label.as_str()))
                .collect::<Vec<_>>(),
            [(3, "hit"), (6, "Bar 1"), (18, "line"), (30, ""), (42, "")]
        );
        assert_eq!(placed(&s), 3);
        // again, every 2nd: the old beats go, the hand markers stay
        ui.every = 2;
        s.beats = Some(ui);
        place(&mut e, &mut s);
        assert_eq!(
            s.cuts
                .open_scene()
                .markers
                .iter()
                .map(|m| m.frame)
                .collect::<Vec<_>>(),
            [3, 6, 18, 30]
        );
        remove(&mut s);
        assert_eq!(
            s.cuts
                .open_scene()
                .markers
                .iter()
                .map(|m| m.frame)
                .collect::<Vec<_>>(),
            [3, 18]
        );
    }

    #[test]
    fn placing_is_one_undo_step() {
        use crate::state::Action;
        use std::time::Instant;
        let mut s = with_clip(0);
        s.sheet.demo = false;
        let mut e = Engine::new(64, 64);
        e.tick(&mut s, Instant::now());
        let mut ui = BeatsUi::new(0);
        ui.found = Some(found(4));
        ui.busy = false;
        s.beats = Some(ui);
        e.apply(&mut s, &Action::Other(PLACE.into()));
        e.tick(&mut s, Instant::now());
        assert_eq!(placed(&s), 4);
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        assert_eq!(placed(&s), 0);
        e.apply(&mut s, &Action::Redo);
        e.tick(&mut s, Instant::now());
        assert_eq!(placed(&s), 4);
    }

    #[test]
    fn snapping_finds_the_nearest_marker_in_reach() {
        let mut s = with_clip(0);
        let si = s.cuts.scene;
        let start = super::super::frames::cuts::cut_start(&s, si, s.cuts.cut) as u32;
        s.cuts.edit()[si].markers = [5u32, 12]
            .iter()
            .map(|f| ppstudio::Marker {
                frame: start + f,
                label: String::new(),
                strength: Some(1.0),
            })
            .collect();
        assert_eq!(snap(&s, 7, 2), Some(5));
        assert_eq!(snap(&s, 9, 2), None);
        assert_eq!(snap(&s, 10, 2), Some(12));
    }
}
