//! Change the frame rate keeping the timing (S23-T24): a project moving between 12, 24, 25
//! and 30 fps keeps everything happening at the same second. Every cut of every scene gets
//! `round(length × new ÷ old)` frames and its exposures are re-spaced over them (as
//! [`super::retime`] does a range); motion keys, bone poses, camera shake keys, the cuts'
//! notes and transitions, the scenes' sync markers, the sound clips (where they start, their
//! fades and volume keys), animated clips' places, the reference video's start and frame
//! notes all move to the frame at the same time. Lip-sync mouths are drawings on the
//! timeline, so they're re-spaced with the rest and stay on their sounds.
//!
//! What couldn't keep its exact length is reported: going up (24 → 30) some drawings on ones
//! are held for two frames ("doubled"); going down (30 → 24), some can't keep a frame of
//! their own and are left out ("dropped"). One undo step, the rate included.

use super::cuts;
use super::retime::retime_cels;
use crate::shell::engine::Engine;
use crate::state::State;

/// "Frame rate: keep <fps>": the project to that rate, keeping the timing.
pub const PREFIX: &str = "Frame rate: keep ";
/// Closes the report.
pub const CLOSE: &str = "Frame rate: close report";

/// What changing the rate did (the report card, [`State::rate_report`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RateReport {
    pub from: u32,
    pub to: u32,
    /// drawings held longer than their share (going up), left out (going down)
    pub doubled: u32,
    pub dropped: u32,
    /// where: "Scene 1 · Cut 2 · Ink: 3 doubled"
    pub lines: Vec<String>,
}

/// Frame `f` at `from` fps, at `to` fps (the frame at the same time).
pub fn at_rate(f: i64, from: u32, to: u32) -> i64 {
    (f as f64 * to as f64 / from.max(1) as f64).round() as i64
}

fn at_u(f: u32, from: u32, to: u32) -> u32 {
    at_rate(f as i64, from, to).max(0) as u32
}

/// A length (frames, at least one) at the new rate.
fn len_at(n: u32, from: u32, to: u32) -> u32 {
    at_u(n, from, to).max(1)
}

/// Keyed things re-timed (two landing on one frame keep the first).
fn keyed<T>(v: &mut Vec<T>, frame: impl Fn(&mut T) -> &mut u32, from: u32, to: u32) {
    for k in v.iter_mut() {
        let f = frame(k);
        *f = at_u(*f, from, to);
    }
    let mut seen = std::collections::BTreeSet::new();
    v.retain_mut(|k| seen.insert(*frame(k)));
}

/// A track's drawings in order (a drawing held over two cels counts once), with each one's
/// frames.
fn runs(cels: &[super::Cel]) -> Vec<(u32, u32)> {
    let mut v: Vec<(u32, u32)> = Vec::new();
    for c in cels {
        match v.last_mut() {
            Some(last) if last.0 == c.drawing && c.mark == super::Mark::None => last.1 += c.hold,
            _ => v.push((c.drawing, c.hold)),
        }
    }
    v.retain(|r| r.0 != 0);
    v
}

/// A track's cels at the new rate: how many drawings got held longer than their share and
/// how many were left out.
pub fn convert_cels(
    cels: &[super::Cel],
    len: u32,
    from: u32,
    to: u32,
) -> (Vec<super::Cel>, u32, u32) {
    let end: u32 = cels.iter().map(|c| c.hold).sum();
    if cels.is_empty() || end == 0 {
        return (cels.to_vec(), 0, 0);
    }
    // (the whole track, past the cut's end too)
    let span = end.max(len);
    let now = retime_cels(cels, 0, span - 1, len_at(span, from, to), false);
    let (a, b) = (runs(cels), runs(&now));
    let dropped = a.len().saturating_sub(b.len()) as u32;
    let mut doubled = 0;
    if dropped == 0 && to > from {
        for (x, y) in a.iter().zip(&b) {
            // (more frames than its time takes at the new rate, rounded up)
            let fair = (x.1 as f64 * to as f64 / from as f64).ceil() as u32;
            if y.1 > fair.max(1) || (x.1 == 1 && y.1 >= 2) {
                doubled += 1;
            }
        }
    }
    (now, doubled, dropped)
}

/// The project to `to` fps, keeping the timing. Whether anything changed.
pub fn convert(e: &mut Engine, s: &mut State, to: u32) -> bool {
    let from = s.fps.max(1);
    if to == 0 || to == from || to > crate::settings::FPS_MAX {
        return false;
    }
    let mut report = RateReport {
        from,
        to,
        ..Default::default()
    };
    let (open_si, open_ci) = (s.cuts.scene, s.cuts.cut);
    let names: Vec<(u32, String)> = s
        .sheet
        .tracks
        .iter()
        .zip(&s.layers)
        .map(|(t, l)| (t.layer, l.name.clone()))
        .collect();
    let layer_name = |id: u32| {
        names
            .iter()
            .find(|n| n.0 == id)
            .map_or_else(|| "a layer".to_string(), |n| n.1.clone())
    };
    let note = |report: &mut RateReport, scene: &str, cut: &str, layer: u32, d: u32, x: u32| {
        report.doubled += d;
        report.dropped += x;
        let mut parts = Vec::new();
        if d > 0 {
            parts.push(format!("{d} held longer"));
        }
        if x > 0 {
            parts.push(format!("{x} left out"));
        }
        if !parts.is_empty() {
            report.lines.push(format!(
                "{scene} · {cut} · {}: {}",
                layer_name(layer),
                parts.join(", ")
            ));
        }
    };
    // the open cut: the sheet's tracks
    let open_len = s.frames.max(1);
    let (scene_name, cut_name) = (
        s.cuts.open_scene().name.clone(),
        s.cuts.open_cut().name.clone(),
    );
    for t in s.sheet.tracks.iter_mut().filter(|t| t.kind != 'S') {
        let (cels, d, x) = convert_cels(&t.cels, open_len, from, to);
        t.cels = cels;
        note(&mut report, &scene_name, &cut_name, t.layer, d, x);
    }
    s.frames = len_at(open_len, from, to);
    // the other cuts (as they keep their tracks), and every cut's own frame numbers
    let still: Vec<u32> = s
        .sheet
        .tracks
        .iter()
        .filter(|t| t.kind == 'S')
        .map(|t| t.layer)
        .collect();
    let is_static = |l: u32| still.contains(&l);
    let scenes = s.cuts.edit();
    for (si, sc) in scenes.iter_mut().enumerate() {
        let scene = sc.name.clone();
        for (ci, c) in sc.cuts.iter_mut().enumerate() {
            if (si, ci) != (open_si, open_ci) {
                let len = cuts::cut_len(c, &is_static);
                for (layer, cels) in c.tracks.iter_mut() {
                    if is_static(*layer) {
                        continue;
                    }
                    let (now, d, x) = convert_cels(cels, len, from, to);
                    *cels = now;
                    note(&mut report, &scene, &c.name, *layer, d, x);
                }
            }
            let remap = |m: &std::collections::BTreeMap<u32, String>| {
                let mut out = std::collections::BTreeMap::new();
                for (f, t) in m {
                    out.entry(at_u(*f, from, to)).or_insert_with(|| t.clone());
                }
                out
            };
            c.action = remap(&c.action);
            c.dialogue = remap(&c.dialogue);
            keyed(&mut c.shake, |k| &mut k.frame, from, to);
            keyed(&mut c.camera_keys, |k| &mut k.frame, from, to);
            c.transition_len = c.transition_len.map(|n| len_at(n, from, to).max(2));
        }
        for m in sc.markers.iter_mut() {
            m.frame = at_u(m.frame, from, to);
        }
        for a in sc.audio.iter_mut() {
            sound_clip(a, from, to);
        }
    }
    // the open scene's sound (the timeline's own copy)
    for a in s.sound.clips.iter_mut() {
        sound_clip(a, from, to);
    }
    // motion keys and bone poses (each layer's, the same in every cut)
    for keys in s.motion.values_mut() {
        keyed(keys, |k| &mut k.frame, from, to);
    }
    for rig in s.rigs.values_mut() {
        keyed(&mut rig.keys, |k| &mut k.frame, from, to);
        keyed(&mut rig.root, |k| &mut k.frame, from, to);
        keyed(&mut rig.stretch, |k| &mut k.frame, from, to);
        for sl in &mut rig.sliders {
            keyed(&mut sl.keys, |k| &mut k.frame, from, to);
        }
        for d in &mut rig.deformers {
            keyed(&mut d.keys, |k| &mut k.frame, from, to);
        }
        for p in &mut rig.plants {
            let a = at_u(p.from, from, to);
            p.to = at_u(p.to + 1, from, to).max(a + 1) - 1;
            p.from = a;
        }
        if let Some(w) = &mut rig.wind {
            w.last = at_u(w.last, from, to);
        }
    }
    // the loop range, the playhead, frame notes, animated clips, the reference video, titles
    s.sheet.loop_range = s.sheet.loop_range.map(|(a, b)| {
        let a2 = at_u(a, from, to);
        (a2, (at_u(b + 1, from, to).max(a2 + 1)) - 1)
    });
    s.frame = at_u(s.frame, from, to).min(s.frames - 1);
    for n in s.notes.iter_mut() {
        n.frame = at_u(n.frame, from, to);
    }
    for c in s.anim_clips.iter_mut() {
        let a = at_u(c.from, from, to);
        c.to = (at_u(c.to + 1, from, to).max(a + 1)) - 1;
        c.from = a;
    }
    for u in s.clip_uses.iter_mut() {
        u.start = at_u(u.start, from, to);
        u.len = len_at(u.len, from, to);
        u.offset = at_u(u.offset, from, to);
    }
    if let Some(v) = s.video_ref.as_mut() {
        v.offset = at_rate(v.offset, from, to);
    }
    crate::shell::engine::titles::rate_changed(s, from, to);
    s.fps = to;
    s.project.unsaved = true;
    super::derive(s);
    cuts::refresh(s);
    crate::shell::engine::sound::scene_changed(e, s);
    report.lines.sort();
    s.rate_report = Some(report);
    true
}

/// A sound clip's start, fades and volume keys at the new rate.
fn sound_clip(a: &mut crate::shell::engine::sound::SoundClip, from: u32, to: u32) {
    a.start = at_rate(a.start, from, to);
    a.mix.fade_in = at_u(a.mix.fade_in, from, to);
    a.mix.fade_out = at_u(a.mix.fade_out, from, to);
    for k in a.mix.keys.iter_mut() {
        k.0 = at_rate(k.0, from, to);
    }
    a.mix.keys.dedup_by_key(|k| k.0);
}

/// Carries out "Frame rate: keep …" and closes the report.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == CLOSE {
        s.rate_report = None;
        return true;
    }
    let Some(n) = name.strip_prefix(PREFIX) else {
        return false;
    };
    if let Ok(to) = n.trim().parse::<u32>() {
        convert(e, s, to);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::frames::{Cel, Mark};
    use crate::state::State;

    /// Where each drawing of a track starts (frame), in order.
    fn starts(cels: &[Cel]) -> Vec<(u32, u32)> {
        let mut at = 0;
        let mut v = Vec::new();
        for c in cels {
            if c.drawing != 0 {
                v.push((c.drawing, at));
            }
            at += c.hold;
        }
        v
    }

    #[test]
    fn a_24_fps_scene_at_30_fps_stays_in_sync_with_its_sound() {
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(64, 64);
        e.tick(&mut s, std::time::Instant::now());
        s.fps = 24;
        // a cut two seconds long: a hit on 0:00.5, a reaction on 0:01, a look on 0:01.5
        let t = &mut s.sheet.tracks[0];
        t.cels = vec![
            Cel::new(1, 12, Mark::Key),
            Cel::new(2, 12, Mark::Key),
            Cel::new(3, 12, Mark::Key),
            Cel::new(4, 12, Mark::Key),
        ];
        let layer = t.layer;
        s.frames = 48;
        super::super::derive(&mut s);
        // the sound of the hit starts on 0:00.5, and fades in over a quarter second
        s.sound.clips.clear();
        s.cuts.edit()[0].markers.clear();
        s.sound.clips.push(crate::shell::engine::sound::SoundClip {
            name: "hit".into(),
            file: "hit.wav".into(),
            start: 12,
            gain: 1.0,
            muted: false,
            frames: 24,
            peaks: Default::default(),
            failed: None,
            mix: crate::shell::engine::sound::ClipMix {
                fade_in: 6,
                keys: vec![(12, 0.5)],
                ..Default::default()
            },
        });
        s.cuts.edit()[0].markers.push(ppstudio::Marker {
            frame: 24,
            label: "beat".into(),
            strength: None,
        });
        s.motion.insert(
            layer,
            vec![
                ppstudio::MotionKey::plain(0, 1.0, (0.0, 0.0), 1.0, 0.0, "linear"),
                ppstudio::MotionKey::plain(36, 1.0, (10.0, 0.0), 1.0, 0.0, "linear"),
            ],
        );
        e.tick(&mut s, std::time::Instant::now());
        e.apply(&mut s, &crate::state::Action::Other(format!("{PREFIX}30")));
        e.tick(&mut s, std::time::Instant::now());
        assert_eq!(s.fps, 30);
        assert_eq!(s.frames, 60, "still two seconds");
        // each drawing starts at the same second as the sound and the marker
        let st = starts(&s.sheet.tracks[0].cels);
        assert_eq!(st, vec![(1, 0), (2, 15), (3, 30), (4, 45)]);
        let clip = &s.sound.clips[0];
        assert_eq!(clip.start, 15, "the hit's sound on 0:00.5 still");
        assert_eq!(clip.start as u32, st[1].1);
        assert_eq!(clip.mix.fade_in, 8);
        assert_eq!(clip.mix.keys, vec![(15, 0.5)]);
        assert_eq!(s.cuts.scenes[0].markers[0].frame, st[2].1);
        assert_eq!(s.motion[&layer][1].frame, 45);
        let r = s.rate_report.clone().expect("a report");
        assert_eq!((r.from, r.to, r.doubled, r.dropped), (24, 30, 0, 0));
        // one undo step: the rate, the drawings, the sound back as they were
        e.apply(&mut s, &crate::state::Action::Undo);
        e.tick(&mut s, std::time::Instant::now());
        assert_eq!(s.fps, 24);
        assert_eq!(starts(&s.sheet.tracks[0].cels)[1], (2, 12));
        assert_eq!(s.sound.clips[0].start, 12);
        assert_eq!(s.motion[&layer][1].frame, 36);
    }

    #[test]
    fn frames_at_another_rate_are_at_the_same_time() {
        assert_eq!(at_rate(24, 24, 30), 30);
        assert_eq!(at_rate(48, 24, 25), 50);
        assert_eq!(at_rate(30, 30, 24), 24);
        assert_eq!(at_rate(-12, 24, 30), -15);
    }

    #[test]
    fn ones_going_up_hold_some_drawings_longer_and_going_down_leave_some_out() {
        let ones: Vec<Cel> = (1..=24).map(|d| Cel::new(d, 1, Mark::None)).collect();
        let (up, doubled, dropped) = convert_cels(&ones, 24, 24, 30);
        assert_eq!(up.iter().map(|c| c.hold).sum::<u32>(), 30);
        assert_eq!(dropped, 0);
        assert_eq!(doubled, 6, "six of 24 drawings get a second frame");
        let ones30: Vec<Cel> = (1..=30).map(|d| Cel::new(d, 1, Mark::None)).collect();
        let (down, doubled, dropped) = convert_cels(&ones30, 30, 30, 24);
        assert_eq!(down.iter().map(|c| c.hold).sum::<u32>(), 24);
        assert_eq!((doubled, dropped), (0, 6));
        // twos at 24 → 25: the same drawings, still in order
        let twos: Vec<Cel> = (1..=12).map(|d| Cel::new(d, 2, Mark::None)).collect();
        let (c, _, dropped) = convert_cels(&twos, 24, 24, 25);
        assert_eq!(dropped, 0);
        assert_eq!(c.iter().map(|c| c.hold).sum::<u32>(), 25);
        let order: Vec<u32> = c.iter().map(|c| c.drawing).collect();
        assert_eq!(order, (1..=12).collect::<Vec<u32>>());
    }
}
