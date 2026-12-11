//! Hand-off to video editors (S23-T23): a film finished in DaVinci Resolve, Premiere or
//! Kdenlive. Each cut of every scene is exported as its own file (an MP4 or ProRes video
//! without sound, or a PNG sequence), the sound clips are copied out as they were imported,
//! and an edit list says where each cut and sound clip goes, at the project's frame rate:
//!
//! - **OpenTimelineIO** (`.otio`): Resolve, Kdenlive, Premiere (through its plug-in), and
//!   anything with OTIO; PNG sequences as image sequences;
//! - **Final Cut Pro 7 XML** (`.xml`, xmeml): Premiere and Resolve;
//! - **EDL** (`.edl`, CMX 3600): almost every editor; each event names its clip.
//!
//! The scenes follow each other on one timeline, each cut where it starts in its scene; a
//! sound clip where it starts in its scene (the part before the scene, or after it, left
//! out), on an audio track of its own where two overlap, with its loudness (gain, fades,
//! volume keys) as level keyframes. Muted clips aren't handed off. Transitions between cuts
//! go in as the app plays them, centred on the cut; each cut's file has handles (its first
//! and last pictures held the frames a transition takes) for them to blend.
//!
//! The cuts are read from the saved project, on a thread of their own (as Batch export
//! does), so the window goes on being used; it asks for the project to be saved first.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use super::Engine;
use super::batch;
use super::export::burn::timecode;
use super::frames::cuts;
use crate::state::State;

pub use krayumi_export::Format;

pub const PREFIX: &str = "Hand-off: ";
pub const OPEN: &str = "Hand off to an editor…";
pub const CLOSE: &str = "Hand-off close";

/// The pictures each cut goes out as.
pub const PICTURES: [(Format, &str); 3] = [
    (Format::Mp4, "MP4 video"),
    (Format::Prores, "ProRes video"),
    (Format::Png, "PNG sequence"),
];

/// The window's state ([`State::handoff`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HandoffUi {
    pub open: bool,
    /// an index into [`PICTURES`]
    pub picture: usize,
    pub running: bool,
    /// cuts written and in all
    pub done: u32,
    pub total: u32,
    pub note: String,
    /// the folder written to (after a hand-off)
    pub out: Option<PathBuf>,
}

/// A clip on the edit list: its file, where it goes on the timeline (`rec`), where in its
/// file it starts (`src`), how long (frames at the list's rate).
#[derive(Debug, Clone, PartialEq)]
pub struct EditClip {
    pub name: String,
    pub path: PathBuf,
    pub rec: i64,
    pub src: i64,
    pub len: u32,
    /// a PNG sequence: its files' prefix (`name_`), digits, and how many
    pub seq: Option<(String, usize, u32)>,
    /// the file's own length (frames)
    pub file_len: u32,
    /// a sound clip's loudness along it: (frame in its file, gain: 1 as recorded), from its
    /// gain, fades and volume keys; empty: as recorded
    pub level: Vec<(i64, f32)>,
}

/// A transition between video clip `after` and the next, as the app plays it: centred on
/// the cut, `before` frames over the outgoing clip and `after_n` over the incoming one.
#[derive(Debug, Clone, PartialEq)]
pub struct EditTransition {
    pub after: usize,
    /// the app's kind (`cuts::TRANSITIONS`) and its name
    pub kind: String,
    pub name: String,
    pub before: u32,
    pub after_n: u32,
}

/// A cut to export: scene, cut, the label Batch finds it by, its file, and the frames its
/// first and last pictures are held before and after it (handles for the transitions).
#[derive(Debug, Clone, PartialEq)]
pub struct CutFile {
    pub si: usize,
    pub ci: usize,
    pub label: String,
    pub path: PathBuf,
    pub pad: (u32, u32),
}

/// The film as an editor gets it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EditList {
    pub name: String,
    pub fps: u32,
    pub size: (u32, u32),
    pub video: Vec<EditClip>,
    /// audio tracks, each with clips that don't overlap
    pub audio: Vec<Vec<EditClip>>,
    /// transitions between video clips, in order
    pub transitions: Vec<EditTransition>,
}

impl EditList {
    /// The transition after video clip `i` (into the next), if any.
    pub fn transition_after(&self, i: usize) -> Option<&EditTransition> {
        self.transitions.iter().find(|t| t.after == i)
    }

    /// The transition before video clip `i` (from the one before), if any.
    pub fn transition_before(&self, i: usize) -> Option<&EditTransition> {
        i.checked_sub(1).and_then(|p| self.transition_after(p))
    }
}

impl EditList {
    /// The timeline's length (frames).
    pub fn len(&self) -> i64 {
        self.video
            .iter()
            .chain(self.audio.iter().flatten())
            .map(|c| c.rec + c.len as i64)
            .max()
            .unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.video.is_empty()
    }
}

/// A file name with nothing a file system minds.
fn safe(n: &str) -> String {
    let t: String = n
        .chars()
        .map(|c| if "\\/:*?\"<>|".contains(c) { '-' } else { c })
        .collect();
    let t = t.trim().to_string();
    if t.is_empty() { "Cut".into() } else { t }
}

/// A cut's file stem: its number in the film, its scene and its name ("03 Scene 1 - Wake").
pub fn cut_stem(n: usize, scene: &str, cut: &str) -> String {
    format!("{:02} {} - {}", n + 1, safe(scene), safe(cut))
}

/// A sound clip placed: its file in the project, where it starts in the film, and its
/// scene's span (frames).
#[derive(Debug, Clone, PartialEq)]
pub struct SoundPlace {
    pub name: String,
    pub file: String,
    pub start: i64,
    pub scene: (i64, i64),
    /// its gain, and its fades and volume keys (S23-T16)
    pub gain: f32,
    pub mix: crate::shell::engine::sound::ClipMix,
}

/// How a transition between cuts goes to an editor: the frames before and after the cut it
/// takes (as the app plays it), for clips `len_a` and `len_b` long.
fn transition_span(kind: &str, len: Option<u32>, fps: u32, len_a: u32, len_b: u32) -> (u32, u32) {
    let (b, a) = if kind == "flash" {
        (cuts::FLASH_DIM.len() as u32, cuts::FLASH_WHITE.len() as u32)
    } else {
        let n = cuts::transition_frames(kind, len, fps);
        (n / 2, n - n / 2)
    };
    (b.min(len_a), a.min(len_b))
}

/// A sound clip's loudness at the points it changes (frame in its file, gain), over the
/// part used (`src`, `len`); empty when it's as recorded all along.
pub fn level_points(p: &SoundPlace, file_len: u32, src: i64, len: u32) -> Vec<(i64, f32)> {
    let end = src + len as i64;
    let mut at: Vec<i64> = vec![
        src,
        end,
        p.mix.fade_in as i64,
        file_len as i64 - p.mix.fade_out as i64,
    ];
    at.extend(p.mix.keys.iter().map(|k| k.0));
    at.retain(|f| *f >= src && *f <= end);
    at.sort_unstable();
    at.dedup();
    let pts: Vec<(i64, f32)> = at
        .into_iter()
        .map(|f| (f, p.gain * p.mix.gain_at(f as f64, file_len)))
        .collect();
    if pts.iter().all(|(_, g)| (g - 1.0).abs() < 1e-4) {
        Vec::new()
    } else {
        pts
    }
}

/// The cuts to export (with their handles), the video clips and transitions, and the sound
/// clips to place, for a hand-off into `dir`.
pub fn plan(s: &State, dir: &Path, picture: Format) -> (Vec<CutFile>, EditList, Vec<SoundPlace>) {
    let fps = s.fps.max(1);
    let mut list = EditList {
        name: s.project.name.clone(),
        fps,
        ..Default::default()
    };
    let cam = cuts::camera_of(s, 0, 0);
    list.size = (cam.w.round().max(1.0) as u32, cam.h.round().max(1.0) as u32);
    // every cut in the film's order, and the transition out of each
    let mut film_cuts: Vec<(usize, usize, u32)> = Vec::new();
    for (si, sc) in s.cuts.scenes.iter().enumerate() {
        for ci in 0..sc.cuts.len() {
            film_cuts.push((si, ci, cuts::len_of(s, si, ci)));
        }
    }
    for k in 0..film_cuts.len().saturating_sub(1) {
        let (si, ci, len_a) = film_cuts[k];
        let len_b = film_cuts[k + 1].2;
        let Some((kind, len)) = cuts::transition_of(s, si, ci) else {
            continue;
        };
        if kind != "flash" && !cuts::known_transition(&kind) {
            continue;
        }
        let (before, after_n) = transition_span(&kind, len, fps, len_a, len_b);
        let name = cuts::TRANSITIONS
            .iter()
            .find(|t| t.0 == kind)
            .map_or_else(|| kind.clone(), |t| t.1.to_string());
        list.transitions.push(EditTransition {
            after: k,
            kind,
            name,
            before,
            after_n,
        });
    }
    let mut cuts_out = Vec::new();
    let mut sounds = Vec::new();
    let mut film = 0i64;
    let mut n = 0;
    for (si, sc) in s.cuts.scenes.iter().enumerate() {
        let scene_start = film;
        for (ci, c) in sc.cuts.iter().enumerate() {
            let len = film_cuts[n].2;
            // handles: the first picture held for the transition in, the last for the one out
            let head = list.transition_before(n).map_or(0, |t| t.before);
            let tail = list.transition_after(n).map_or(0, |t| t.after_n);
            let file_len = len + head + tail;
            let stem = cut_stem(n, &sc.name, &c.name);
            let (path, seq) = if picture == Format::Png {
                let d = dir.join("media").join(&stem);
                (
                    d.join(format!("{stem}.png")),
                    Some((
                        format!("{stem}_"),
                        4.max(file_len.to_string().len()),
                        file_len,
                    )),
                )
            } else {
                (
                    dir.join("media")
                        .join(format!("{stem}.{}", picture.extension())),
                    None,
                )
            };
            cuts_out.push(CutFile {
                si,
                ci,
                label: format!("{} {}", sc.name, c.name),
                path: path.clone(),
                pad: (head, tail),
            });
            list.video.push(EditClip {
                name: stem.clone(),
                // (a sequence: the first picture's file)
                path: match &seq {
                    Some((p, d, _)) => path.with_file_name(format!("{p}{:0d$}.png", 1)),
                    None => path,
                },
                rec: film,
                src: head as i64,
                len,
                seq,
                file_len,
                level: Vec::new(),
            });
            film += len as i64;
            n += 1;
        }
        // the scene's sound: the open scene's as the timeline has it
        let clips: Vec<&crate::shell::engine::sound::SoundClip> = if si == s.cuts.scene {
            s.sound.clips.iter().collect()
        } else {
            sc.audio.iter().collect()
        };
        for c in clips {
            if c.muted || c.file.is_empty() {
                continue;
            }
            sounds.push(SoundPlace {
                name: if c.name.is_empty() {
                    c.file.clone()
                } else {
                    c.name.clone()
                },
                file: c.file.clone(),
                start: scene_start + c.start,
                scene: (scene_start, film),
                gain: c.gain,
                mix: c.mix.clone(),
            });
        }
    }
    (cuts_out, list, sounds)
}

/// The sound clips laid on audio tracks, now their lengths (frames, by file) are known:
/// what's before or after its scene left out, two that overlap on tracks of their own.
pub fn place_sounds(
    list: &mut EditList,
    sounds: &[SoundPlace],
    lens: &HashMap<String, u32>,
    dir: &Path,
) {
    let mut tracks: Vec<Vec<EditClip>> = Vec::new();
    for p in sounds {
        let Some(&file_len) = lens.get(&p.file) else {
            continue;
        };
        let (mut rec, mut src) = (p.start, 0i64);
        if rec < p.scene.0 {
            src = p.scene.0 - rec;
            rec = p.scene.0;
        }
        let end = (p.start + file_len as i64).min(p.scene.1);
        if end <= rec {
            continue;
        }
        let len = (end - rec) as u32;
        let clip = EditClip {
            name: p.name.clone(),
            path: dir.join("sound").join(safe(&p.file)),
            rec,
            src,
            len,
            seq: None,
            file_len,
            level: level_points(p, file_len, src, len),
        };
        match tracks
            .iter_mut()
            .find(|t| t.last().is_none_or(|l| l.rec + l.len as i64 <= rec))
        {
            Some(t) => t.push(clip),
            None => tracks.push(vec![clip]),
        }
    }
    for t in &mut tracks {
        t.sort_by_key(|c| c.rec);
    }
    list.audio = tracks;
}

/// Text escaped for a URL (`/` kept).
fn escaped(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A path as a `file://` URL (with `host`: `file://localhost/…`, as Final Cut XML has it).
/// A Windows drive (`C:`) keeps its colon.
pub fn file_url(p: &Path, host: &str) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut out = format!("file://{host}");
    if !s.starts_with('/') {
        out.push('/');
    }
    let (drive, rest) = match s.as_bytes() {
        [d, b':', ..] if d.is_ascii_alphabetic() => s.split_at(2),
        _ => ("", s.as_str()),
    };
    out.push_str(drive);
    out.push_str(&escaped(rest));
    out
}

fn xml(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

// ---- OpenTimelineIO ----

fn rt(v: i64, fps: u32) -> serde_json::Value {
    serde_json::json!({"OTIO_SCHEMA": "RationalTime.1", "rate": fps as f64, "value": v as f64})
}

fn range(start: i64, len: i64, fps: u32) -> serde_json::Value {
    serde_json::json!({
        "OTIO_SCHEMA": "TimeRange.1",
        "duration": rt(len, fps),
        "start_time": rt(start, fps),
    })
}

fn otio_track(
    name: &str,
    kind: &str,
    clips: &[EditClip],
    trans: &[EditTransition],
    fps: u32,
) -> serde_json::Value {
    let mut children = Vec::new();
    let mut at = 0i64;
    for (i, c) in clips.iter().enumerate() {
        if c.rec > at {
            children.push(serde_json::json!({
                "OTIO_SCHEMA": "Gap.1",
                "metadata": {},
                "name": "",
                "source_range": range(0, c.rec - at, fps),
                "effects": [],
                "markers": [],
            }));
        }
        let media = match &c.seq {
            Some((prefix, digits, count)) => {
                let base = c.path.parent().unwrap_or(Path::new(""));
                let mut url = file_url(base, "");
                url.push('/');
                serde_json::json!({
                    "OTIO_SCHEMA": "ImageSequenceReference.1",
                    "metadata": {},
                    "name": "",
                    "available_range": range(0, *count as i64, fps),
                    "target_url_base": url,
                    "name_prefix": escaped(prefix),
                    "name_suffix": ".png",
                    "start_frame": 1,
                    "frame_step": 1,
                    "rate": fps as f64,
                    "frame_zero_padding": digits,
                    "missing_frame_policy": "error",
                })
            }
            None => serde_json::json!({
                "OTIO_SCHEMA": "ExternalReference.1",
                "metadata": {},
                "name": "",
                "available_range": range(0, c.file_len as i64, fps),
                "target_url": file_url(&c.path, ""),
            }),
        };
        // (a sound clip's loudness: kept for tools that read it; editors mix it again)
        let metadata = if c.level.is_empty() {
            serde_json::json!({})
        } else {
            serde_json::json!({"krayumi": {"level": c.level}})
        };
        children.push(serde_json::json!({
            "OTIO_SCHEMA": "Clip.1",
            "metadata": metadata,
            "name": c.name,
            "source_range": range(c.src, c.len as i64, fps),
            "effects": [],
            "markers": [],
            "media_reference": media,
        }));
        at = c.rec + c.len as i64;
        // the transition into the next clip: over the handles either side of the cut
        if let Some(t) = trans.iter().find(|t| t.after == i) {
            children.push(serde_json::json!({
                "OTIO_SCHEMA": "Transition.1",
                "metadata": {"krayumi": {"kind": t.kind}},
                "name": t.name,
                "transition_type": if t.kind == "dissolve" {
                    "SMPTE_Dissolve"
                } else {
                    "Custom_Transition"
                },
                "in_offset": rt(t.before as i64, fps),
                "out_offset": rt(t.after_n as i64, fps),
            }));
        }
    }
    serde_json::json!({
        "OTIO_SCHEMA": "Track.1",
        "metadata": {},
        "name": name,
        "source_range": null,
        "effects": [],
        "markers": [],
        "kind": kind,
        "children": children,
    })
}

/// The edit list as OpenTimelineIO (JSON).
pub fn otio(l: &EditList) -> String {
    let mut tracks = vec![otio_track("V1", "Video", &l.video, &l.transitions, l.fps)];
    for (i, t) in l.audio.iter().enumerate() {
        tracks.push(otio_track(&format!("A{}", i + 1), "Audio", t, &[], l.fps));
    }
    let v = serde_json::json!({
        "OTIO_SCHEMA": "Timeline.1",
        "metadata": {"krayumi": {"fps": l.fps, "width": l.size.0, "height": l.size.1}},
        "name": l.name,
        "global_start_time": null,
        "tracks": {
            "OTIO_SCHEMA": "Stack.1",
            "metadata": {},
            "name": "tracks",
            "source_range": null,
            "effects": [],
            "markers": [],
            "children": tracks,
        },
    });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

// ---- Final Cut Pro 7 XML (xmeml) ----

/// A transition's effect as Final Cut Pro 7 XML names it.
fn xml_effect(kind: &str) -> String {
    let dip = |r: u8| {
        format!(
            "<effect><name>Dip to Color Dissolve</name><effectid>Dip to Color Dissolve</effectid><effectcategory>Dissolve</effectcategory><effecttype>transition</effecttype><mediatype>video</mediatype><parameter><parameterid>color</parameterid><name>Color</name><value><alpha>255</alpha><red>{r}</red><green>{r}</green><blue>{r}</blue></value></parameter></effect>"
        )
    };
    let plain = |name: &str, cat: &str| {
        format!(
            "<effect><name>{name}</name><effectid>{name}</effectid><effectcategory>{cat}</effectcategory><effecttype>transition</effecttype><mediatype>video</mediatype></effect>"
        )
    };
    match kind {
        "fade-black" => dip(0),
        "fade-white" | "flash" => dip(255),
        "wipe" => plain("Edge Wipe", "Wipe"),
        "iris" => plain("Iris Round", "Iris"),
        _ => plain("Cross Dissolve", "Dissolve"),
    }
}

/// The edit list as Final Cut Pro 7 XML (Premiere, Resolve).
pub fn xmeml(l: &EditList) -> String {
    let rate = format!(
        "<rate><timebase>{}</timebase><ntsc>FALSE</ntsc></rate>",
        l.fps
    );
    let mut ids = 0;
    // (`start`/`end` -1 where a transition is: the clip runs on under it, `in`/`out` into
    // its handles, as Final Cut writes them)
    let mut item = |c: &EditClip,
                    audio: bool,
                    (before, after): (Option<u32>, Option<u32>),
                    o: &mut String| {
        ids += 1;
        let media = if audio {
            "<audio><channelcount>2</channelcount></audio>".to_string()
        } else {
            format!(
                "<video><samplecharacteristics>{rate}<width>{}</width><height>{}</height></samplecharacteristics></video>",
                l.size.0, l.size.1
            )
        };
        let file_name = c
            .path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let start = before.map_or(c.rec, |_| -1);
        let end = after.map_or(c.rec + c.len as i64, |_| -1);
        let cin = c.src - before.unwrap_or(0) as i64;
        let cout = c.src + c.len as i64 + after.unwrap_or(0) as i64;
        let level = if c.level.is_empty() {
            String::new()
        } else {
            let keys: String = c
                .level
                .iter()
                .map(|(f, g)| format!("<keyframe><when>{f}</when><value>{g:.4}</value></keyframe>"))
                .collect();
            format!(
                "          <filter><effect><name>Audio Levels</name><effectid>audiolevels</effectid><effectcategory>audiolevels</effectcategory><effecttype>audiolevels</effecttype><mediatype>audio</mediatype><parameter><parameterid>level</parameterid><name>Level</name><valuemin>0</valuemin><valuemax>3.98109</valuemax><value>{:.4}</value>{keys}</parameter></effect></filter>\n",
                c.level[0].1
            )
        };
        o.push_str(&format!(
            "        <clipitem id=\"clipitem-{ids}\">\n          <name>{}</name>\n          <duration>{}</duration>\n          {rate}\n          <start>{start}</start>\n          <end>{end}</end>\n          <in>{cin}</in>\n          <out>{cout}</out>\n          <file id=\"file-{ids}\">\n            <name>{}</name>\n            <pathurl>{}</pathurl>\n            {rate}\n            <duration>{}</duration>\n            <media>{media}</media>\n          </file>\n{}{level}        </clipitem>\n",
            xml(&c.name),
            c.file_len,
            xml(&file_name),
            xml(&file_url(&c.path, "localhost")),
            c.file_len,
            if audio {
                "          <sourcetrack><mediatype>audio</mediatype><trackindex>1</trackindex></sourcetrack>\n"
            } else {
                ""
            },
        ));
    };
    let mut o = String::new();
    o.push_str(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xmeml>\n<xmeml version=\"5\">\n",
    );
    o.push_str(&format!(
        "  <sequence id=\"sequence-1\">\n    <name>{}</name>\n    <duration>{}</duration>\n    {rate}\n    <media>\n      <video>\n        <format><samplecharacteristics>{rate}<width>{}</width><height>{}</height></samplecharacteristics></format>\n        <track>\n",
        xml(&l.name),
        l.len(),
        l.size.0,
        l.size.1
    ));
    for (i, c) in l.video.iter().enumerate() {
        let before = l.transition_before(i).map(|t| t.before);
        let after = l.transition_after(i).map(|t| t.after_n);
        item(c, false, (before, after), &mut o);
        if let Some(t) = l.transition_after(i) {
            let cut = c.rec + c.len as i64;
            o.push_str(&format!(
                "        <transitionitem>\n          <start>{}</start>\n          <end>{}</end>\n          <alignment>{}</alignment>\n          {rate}\n          {}\n        </transitionitem>\n",
                cut - t.before as i64,
                cut + t.after_n as i64,
                "center",
                xml_effect(&t.kind)
            ));
        }
    }
    o.push_str("        </track>\n      </video>\n      <audio>\n");
    for t in &l.audio {
        o.push_str("        <track>\n");
        for c in t {
            item(c, true, (None, None), &mut o);
        }
        o.push_str("        </track>\n");
    }
    o.push_str("      </audio>\n    </media>\n  </sequence>\n</xmeml>\n");
    o
}

// ---- EDL ----

/// The edit list as a CMX 3600 EDL: a video event a cut (a transition as a dissolve event
/// into the incoming cut, its outgoing cut's event ending where it starts), an audio event
/// a sound clip, each naming its file.
pub fn edl(l: &EditList) -> String {
    let fps = l.fps;
    let tc = |f: i64| timecode(f.max(0) as u32, fps);
    let mut o = format!(
        "TITLE: {}\nFCM: NON-DROP FRAME\n\n",
        l.name.replace('\n', " ")
    );
    let file = |c: &EditClip| {
        c.path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    };
    let mut n = 0u32;
    for (i, c) in l.video.iter().enumerate() {
        n += 1;
        // (its event ends where the transition out of it starts)
        let cut_back = l.transition_after(i).map_or(0, |t| t.before as i64);
        let (rec_out, src_out) = (
            c.rec + c.len as i64 - cut_back,
            c.src + c.len as i64 - cut_back,
        );
        match l.transition_before(i) {
            Some(t) => {
                let p = &l.video[i - 1];
                let at = c.rec - t.before as i64;
                let p_out = p.src + p.len as i64 - t.before as i64;
                let len = t.before + t.after_n;
                o.push_str(&format!(
                    "{n:03}  AX       V     C        {} {} {} {}\n",
                    tc(p_out),
                    tc(p_out),
                    tc(at),
                    tc(at)
                ));
                o.push_str(&format!(
                    "{n:03}  AX       V     D {len:03}    {} {} {} {}\n",
                    tc(c.src - t.before as i64),
                    tc(src_out),
                    tc(at),
                    tc(rec_out)
                ));
                o.push_str(&format!(
                    "* FROM CLIP NAME: {}\n* TO CLIP NAME: {}\n* TRANSITION: {}\n\n",
                    file(p),
                    file(c),
                    t.name
                ));
            }
            None => {
                o.push_str(&format!(
                    "{n:03}  AX       V     C        {} {} {} {}\n",
                    tc(c.src),
                    tc(src_out),
                    tc(c.rec),
                    tc(rec_out)
                ));
                o.push_str(&format!("* FROM CLIP NAME: {}\n\n", file(c)));
            }
        }
    }
    // (the sound from the timeline's start: a black filler before its first clip, so a
    // reader that starts each track at its first event keeps the clips' places)
    let mut sound: Vec<&EditClip> = l.audio.iter().flatten().collect();
    sound.sort_by_key(|c| c.rec);
    if let Some(first) = sound.first()
        && first.rec > 0
    {
        n += 1;
        o.push_str(&format!(
            "{n:03}  BL       AA    C        {} {} {} {}\n\n",
            tc(0),
            tc(first.rec),
            tc(0),
            tc(first.rec)
        ));
    }
    for c in sound {
        n += 1;
        o.push_str(&format!(
            "{n:03}  AX       AA    C        {} {} {} {}\n",
            tc(c.src),
            tc(c.src + c.len as i64),
            tc(c.rec),
            tc(c.rec + c.len as i64)
        ));
        o.push_str(&format!("* FROM CLIP NAME: {}\n\n", file(c)));
    }
    o
}

// ---- the hand-off ----

/// From the hand-off's thread.
pub enum Msg {
    Progress(u32, u32),
    Done(Result<String, String>),
}

/// A hand-off under way ([`Engine::handoff`]).
pub struct Running {
    pub rx: mpsc::Receiver<Msg>,
    pub stop: Arc<AtomicBool>,
}

impl std::fmt::Debug for Running {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("handoff::Running")
    }
}

/// The folder a hand-off goes in: beside the project, after its name.
pub fn folder_for(s: &State) -> Option<PathBuf> {
    let p = s.project.path.as_ref()?;
    let stem = p.file_stem().map_or_else(
        || "Project".to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    Some(p.with_file_name(format!("{stem} hand-off")))
}

/// Writes the sound files and the edit lists, then exports each cut. Returns what it wrote.
#[allow(clippy::too_many_arguments)]
pub fn write(
    project: &Path,
    dir: &Path,
    picture: Format,
    cuts: &[CutFile],
    mut list: EditList,
    sounds: &[SoundPlace],
    audio: &[String],
    settings: &crate::settings::Settings,
    stop: &AtomicBool,
    progress: &mut dyn FnMut(u32, u32),
) -> Result<String, String> {
    std::fs::create_dir_all(dir.join("media"))
        .map_err(|e| format!("couldn't make the folder: {e}"))?;
    // the sound files, as imported, and their lengths
    let mut lens: HashMap<String, u32> = HashMap::new();
    if !audio.is_empty() {
        std::fs::create_dir_all(dir.join("sound")).map_err(|e| e.to_string())?;
    }
    let ff = krayumi_export::find_ffmpeg();
    let mut opened = std::fs::File::open(project)
        .ok()
        .and_then(|f| ppstudio::Opened::read(std::io::BufReader::new(f)).ok());
    for file in audio {
        let Some(bytes) = opened
            .as_mut()
            .and_then(|o| o.entry(&format!("audio/{file}"), ppstudio::AUDIO_MAX).ok())
        else {
            continue;
        };
        let bytes = &bytes;
        std::fs::write(dir.join("sound").join(safe(file)), bytes).map_err(|e| e.to_string())?;
        let ext = Path::new(file)
            .extension()
            .map_or_else(String::new, |x| x.to_string_lossy().to_ascii_lowercase());
        if let Ok(pcm) = krayumi_sound::decode::decode(bytes, &ext, ff.as_deref()) {
            lens.insert(file.clone(), pcm.frames(list.fps));
        }
    }
    place_sounds(&mut list, sounds, &lens, dir);
    // the edit lists
    let stem = safe(&list.name);
    std::fs::write(dir.join(format!("{stem}.otio")), otio(&list)).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(format!("{stem}.xml")), xmeml(&list)).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(format!("{stem}.edl")), edl(&list)).map_err(|e| e.to_string())?;
    // each cut, as Batch export would
    let total = cuts.len() as u32;
    for (k, c) in cuts.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return Err("stopped".into());
        }
        progress(k as u32, total);
        if let Some(d) = c.path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let mut item = batch::Item::new(project.to_path_buf(), Some((c.si, c.ci, c.label.clone())));
        item.format = picture;
        item.silent = true;
        item.pad = c.pad;
        batch::export_one(&item, &c.path, settings, stop, &mut |_, _| {})
            .map_err(|e| format!("{}: {e}", c.label))?;
    }
    progress(total, total);
    let tr = list.transitions.len();
    Ok(format!(
        "{total} cut{}, {} sound clip{}, {tr} transition{} and the edit lists (.otio, .xml, .edl).",
        if total == 1 { "" } else { "s" },
        list.audio.iter().map(Vec::len).sum::<usize>(),
        if list.audio.iter().map(Vec::len).sum::<usize>() == 1 {
            ""
        } else {
            "s"
        },
        if tr == 1 { "" } else { "s" },
    ))
}

/// Starts a hand-off of the saved project.
pub fn start(e: &mut Engine, s: &mut State) {
    if e.handoff.is_some() {
        return;
    }
    let (Some(project), Some(dir)) = (s.project.path.clone(), folder_for(s)) else {
        s.handoff.note = "Save the project first: the cuts are read from its file.".into();
        return;
    };
    if s.project.unsaved {
        s.handoff.note = "Save the project first, so the files match what you see.".into();
        return;
    }
    let picture = PICTURES[s.handoff.picture.min(PICTURES.len() - 1)].0;
    let (cuts, list, sounds) = plan(s, &dir, picture);
    // the sound files (read from the saved project on the hand-off's thread)
    let mut audio: Vec<String> = sounds.iter().map(|p| p.file.clone()).collect();
    audio.sort();
    audio.dedup();
    let settings = s.settings.clone();
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let dir2 = dir.clone();
    std::thread::Builder::new()
        .name("hand-off".into())
        .spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                write(
                    &project,
                    &dir2,
                    picture,
                    &cuts,
                    list,
                    &sounds,
                    &audio,
                    &settings,
                    &stop2,
                    &mut |d, n| {
                        let _ = tx.send(Msg::Progress(d, n));
                    },
                )
            }))
            .unwrap_or_else(|_| Err("the hand-off crashed".into()));
            let _ = tx.send(Msg::Done(r));
        })
        .ok();
    e.handoff = Some(Running { rx, stop });
    s.handoff.running = true;
    s.handoff.done = 0;
    s.handoff.total = s.cuts.scenes.iter().map(|sc| sc.cuts.len() as u32).sum();
    s.handoff.out = Some(dir);
    s.handoff.note.clear();
}

/// The hand-off's news in. Whether anything changed.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(r) = &e.handoff else {
        return false;
    };
    let mut changed = false;
    let mut over = None;
    while let Ok(m) = r.rx.try_recv() {
        changed = true;
        match m {
            Msg::Progress(d, n) => (s.handoff.done, s.handoff.total) = (d, n),
            Msg::Done(r) => over = Some(r),
        }
    }
    if let Some(r) = over {
        e.handoff = None;
        s.handoff.running = false;
        s.handoff.note = match r {
            Ok(m) => format!("Done: {m}"),
            Err(why) if why == "stopped" => "Stopped.".into(),
            Err(why) => format!("It stopped: {why}"),
        };
    }
    changed
}

/// Carries out "Hand-off: …" and opens and closes the window.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        s.handoff.open = true;
        return true;
    }
    if name == CLOSE {
        s.handoff.open = false;
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    match rest.trim() {
        "start" => start(e, s),
        "stop" => {
            if let Some(r) = &e.handoff {
                r.stop.store(true, Ordering::Relaxed);
            }
        }
        "show" => {
            if let Some(d) = &s.handoff.out {
                super::export::show_in_folder(d);
            }
        }
        p => {
            if let Some(i) = p
                .strip_prefix("picture ")
                .and_then(|v| v.parse::<usize>().ok())
                .filter(|i| *i < PICTURES.len())
            {
                s.handoff.picture = i;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::frames::cuts::CutData;
    use crate::shell::engine::frames::{Cel, Mark};

    /// A project of two scenes, ten cuts of different lengths, and sound clips.
    fn ten_cuts() -> State {
        let mut s = State::demo();
        s.fps = 24;
        s.project.name = "Morning".into();
        let scenes = s.cuts.edit();
        scenes.truncate(1);
        scenes.push(Default::default());
        for (si, sc) in scenes.iter_mut().enumerate() {
            sc.id = si as u32 + 1;
            sc.name = format!("Scene {}", si + 1);
            sc.cuts.clear();
            for k in 0..5u32 {
                let mut c = CutData {
                    id: k + 1,
                    name: format!("Cut {}", k + 1),
                    ..Default::default()
                };
                c.tracks
                    .insert(999, vec![Cel::new(1, 12 + 6 * k + si as u32, Mark::Key)]);
                sc.cuts.push(c);
            }
            sc.audio.clear();
        }
        // a scene's sound: one from before the scene, one overlapping it
        scenes[1]
            .audio
            .push(crate::shell::engine::sound::SoundClip {
                name: "Rain".into(),
                file: "rain.wav".into(),
                start: -12,
                gain: 1.0,
                muted: false,
                frames: 0,
                peaks: Default::default(),
                failed: None,
                mix: Default::default(),
            });
        let mut hit = scenes[1].audio[0].clone();
        hit.name = "Hit".into();
        hit.file = "hit.wav".into();
        hit.start = 30;
        scenes[1].audio.push(hit);
        let mut muted = scenes[1].audio[0].clone();
        muted.name = "Muted".into();
        muted.muted = true;
        scenes[1].audio.push(muted);
        // (the open cut is scene 2's first: its sound is the timeline's)
        s.cuts.scene = 1;
        s.cuts.cut = 0;
        s.frames = 12 + 1;
        s.sound.clips = s.cuts.scenes[1].audio.clone();
        s
    }

    #[test]
    fn ten_cuts_and_their_sound_go_where_they_are_in_the_film() {
        let s = ten_cuts();
        let dir = Path::new("/films/Morning hand-off");
        let (cuts, mut list, sounds) = plan(&s, dir, Format::Mp4);
        assert_eq!(cuts.len(), 10);
        assert_eq!(list.video.len(), 10);
        // butted one after another, each as long as its cut
        let mut at = 0;
        for (k, c) in list.video.iter().enumerate() {
            let (si, ci) = (cuts[k].si, cuts[k].ci);
            assert_eq!(c.rec, at, "cut {k}");
            assert_eq!(c.len, cuts::len_of(&s, si, ci));
            at += c.len as i64;
        }
        assert_eq!(list.video[0].name, "01 Scene 1 - Cut 1");
        assert!(list.video[9].path.ends_with("media/10 Scene 2 - Cut 5.mp4"));
        let scene2 = list.video[5].rec;
        // sound: rain started before scene 2 (12 frames cut off), the hit on its frame 30;
        // the muted one left out; rain and the hit overlap: two tracks
        assert_eq!(sounds.len(), 2);
        let lens = HashMap::from([
            ("rain.wav".to_string(), 200u32),
            ("hit.wav".to_string(), 10),
        ]);
        place_sounds(&mut list, &sounds, &lens, dir);
        assert_eq!(list.audio.len(), 2);
        let rain = &list.audio[0][0];
        assert_eq!((rain.rec, rain.src), (scene2, 12));
        let scene2_end = list.video[9].rec + list.video[9].len as i64;
        assert_eq!(
            rain.rec + rain.len as i64,
            scene2_end.min(scene2 - 12 + 200)
        );
        let hit = &list.audio[1][0];
        assert_eq!((hit.rec, hit.src, hit.len), (scene2 + 30, 0, 10));
        // the three lists say the same
        let o: serde_json::Value = serde_json::from_str(&otio(&list)).unwrap();
        let v1 = &o["tracks"]["children"][0]["children"];
        assert_eq!(v1.as_array().unwrap().len(), 10, "no gaps between cuts");
        assert_eq!(
            v1[3]["source_range"]["duration"]["value"],
            list.video[3].len as f64
        );
        let a2 = o["tracks"]["children"][2]["children"].as_array().unwrap();
        assert_eq!(a2[0]["OTIO_SCHEMA"], "Gap.1");
        assert_eq!(
            a2[0]["source_range"]["duration"]["value"],
            (scene2 + 30) as f64
        );
        assert_eq!(a2[1]["name"], "Hit");
        assert!(
            a2[1]["media_reference"]["target_url"]
                .as_str()
                .unwrap()
                .ends_with("/films/Morning%20hand-off/sound/hit.wav")
        );
        let x = xmeml(&list);
        assert_eq!(x.matches("<clipitem").count(), 12);
        assert!(x.contains(&format!("<start>{}</start>", scene2 + 30)));
        assert!(x.contains("<pathurl>file://localhost/films/Morning%20hand-off/media/01%20Scene%201%20-%20Cut%201.mp4</pathurl>"));
        let e = edl(&list);
        assert_eq!(e.matches("* FROM CLIP NAME:").count(), 12);
        assert_eq!(
            e.matches("  BL  ").count(),
            1,
            "black up to the first sound"
        );
        let hit_tc = timecode((scene2 + 30) as u32, 24);
        assert!(
            e.contains(&format!("00:00:00:00 00:00:00:10 {hit_tc}")),
            "{e}"
        );
        // PNG sequences: image sequences in OTIO, the first picture elsewhere
        let (_, list, _) = plan(&s, dir, Format::Png);
        let o: serde_json::Value = serde_json::from_str(&otio(&list)).unwrap();
        let m = &o["tracks"]["children"][0]["children"][0]["media_reference"];
        assert_eq!(m["OTIO_SCHEMA"], "ImageSequenceReference.1");
        assert_eq!(m["name_prefix"], "01%20Scene%201%20-%20Cut%201_");
        assert!(
            list.video[0]
                .path
                .ends_with("media/01 Scene 1 - Cut 1/01 Scene 1 - Cut 1_0001.png")
        );
    }

    /// A saved project: two scenes of five cuts (each its own length), a sound clip in each
    /// scene. Its path, and how long each cut is.
    pub fn saved_ten_cuts(dir: &Path) -> (PathBuf, Vec<u32>) {
        let (w, h) = (64u32, 48u32);
        let mut p = ppstudio::Project::new("Morning", "2026-12-11T10:00:00Z", w, h, 24);
        let layer: ppstudio::Layer = serde_json::from_value(serde_json::json!({
            "id": 1, "name": "Ink", "visible": true, "opacity": 1.0, "blend": "normal",
            "locked": false, "alphaLock": false, "clip": false
        }))
        .unwrap();
        p.manifest.layers = vec![layer];
        // half a second of sound at 48 kHz
        let wav = krayumi_sound::decode::wav_i16(&vec![0i16; 24_000], 1, 48_000);
        let file = p.put_audio(&wav, "wav").unwrap();
        let mut lens = Vec::new();
        let mut scenes = Vec::new();
        for si in 0..2u32 {
            let mut cuts = Vec::new();
            for k in 0..5u32 {
                let mut px = vec![0u8; (w * h * 4) as usize];
                for y in 10..30 {
                    for x in (k * 6)..(k * 6 + 12) {
                        let i = ((y * w + x) * 4) as usize;
                        px[i..i + 4].copy_from_slice(&[230, 70, 50, 255]);
                    }
                }
                let id = format!("D{si}{k}");
                p.put_drawing(&id, &px, None).unwrap();
                let len = 6 + k + si;
                lens.push(len);
                // (scene 1's first cut dissolves into its second over 4 frames)
                let mut cj = serde_json::json!({
                    "name": format!("Cut {}", k + 1),
                    "tracks": {"1": [{"drawing": id, "length": len}]},
                });
                if si == 0 && k == 0 {
                    cj["transition"] = "dissolve".into();
                    cj["transitionFrames"] = 4.into();
                }
                let c: ppstudio::Cut = serde_json::from_value(cj).unwrap();
                cuts.push(c);
            }
            let audio: Vec<ppstudio::AudioClip> = vec![ppstudio::AudioClip {
                name: format!("Line {}", si + 1),
                file: file.clone(),
                start: 3,
                ..Default::default()
            }];
            scenes.push(ppstudio::Scene {
                name: format!("Scene {}", si + 1),
                cuts,
                audio,
                markers: Vec::new(),
            });
        }
        p.manifest.timeline.scenes = scenes;
        let mut buf = std::io::Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        let path = dir.join("Morning.ppstudio");
        std::fs::write(&path, buf.into_inner()).unwrap();
        (path, lens)
    }

    #[test]
    fn a_ten_cut_project_is_handed_off_with_every_cut_and_sound_clip_in_place() {
        let d = std::env::temp_dir().join(format!("pp-handoff-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (path, lens) = saved_ten_cuts(&d);
        let mut s = State::demo();
        let mut e = Engine::new(64, 64);
        let bytes = std::fs::read(&path).unwrap();
        let (doc, _) = super::super::files::load::open_bytes(
            &mut e,
            &mut s,
            &bytes,
            None,
            std::time::Instant::now(),
        )
        .unwrap();
        e.files.doc = doc;
        // (another document: its sound is read, as opening a file does)
        s.doc_id += 1;
        let t = std::time::Instant::now();
        while !e.frames.ready && t.elapsed() < std::time::Duration::from_secs(30) {
            e.tick(&mut s, std::time::Instant::now());
        }
        e.tick(&mut s, std::time::Instant::now());
        s.project.path = Some(path.clone());
        s.project.name = "Morning".into();
        s.project.unsaved = false;
        assert!(apply(&mut e, &mut s, OPEN));
        assert!(apply(&mut e, &mut s, &format!("{PREFIX}picture 2")));
        assert!(apply(&mut e, &mut s, &format!("{PREFIX}start")));
        assert!(s.handoff.running, "{}", s.handoff.note);
        let t = std::time::Instant::now();
        while s.handoff.running && t.elapsed() < std::time::Duration::from_secs(300) {
            e.tick(&mut s, std::time::Instant::now());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(s.handoff.note.starts_with("Done"), "{}", s.handoff.note);
        let out = d.join("Morning hand-off");
        // each cut's pictures, as many as its frames
        for (k, len) in lens.iter().enumerate() {
            let (si, ci) = (k / 5, k % 5);
            let stem = cut_stem(k, &format!("Scene {}", si + 1), &format!("Cut {}", ci + 1));
            // (cut 1 and cut 2 have two pictures held more each side of their dissolve)
            let len = len + if k < 2 { 2 } else { 0 };
            let n = std::fs::read_dir(out.join("media").join(&stem))
                .unwrap_or_else(|e| {
                    panic!(
                        "{stem}: {e}; media has {:?}",
                        std::fs::read_dir(out.join("media"))
                            .map(|r| r.map(|x| x.unwrap().file_name()).collect::<Vec<_>>())
                    )
                })
                .count();
            assert_eq!(n as u32, len, "{stem}");
        }
        // the sound, and the lists placing both lines where their scenes have them
        let sound: Vec<_> = std::fs::read_dir(out.join("sound")).unwrap().collect();
        assert_eq!(sound.len(), 1);
        let o: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("Morning.otio")).unwrap())
                .unwrap();
        let tracks = o["tracks"]["children"].as_array().unwrap();
        assert_eq!(
            tracks[0]["children"].as_array().unwrap().len(),
            11,
            "10 cuts, a dissolve"
        );
        let a1: Vec<&serde_json::Value> = tracks[1]["children"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["OTIO_SCHEMA"] == "Clip.1")
            .collect();
        assert_eq!(a1.len(), 2);
        // (scene 2 starts after scene 1's five cuts; each line 3 frames in, half a second
        // long)
        let scene2: u32 = lens[..5].iter().sum();
        let mut at = 0f64;
        let mut starts = Vec::new();
        for c in tracks[1]["children"].as_array().unwrap() {
            if c["OTIO_SCHEMA"] == "Clip.1" {
                starts.push(at);
                assert_eq!(c["source_range"]["duration"]["value"], 12.0);
            }
            at += c["source_range"]["duration"]["value"].as_f64().unwrap();
        }
        assert_eq!(starts, vec![3.0, (scene2 + 3) as f64]);
        let xml = std::fs::read_to_string(out.join("Morning.xml")).unwrap();
        assert_eq!(xml.matches("<clipitem").count(), 12);
        let edl = std::fs::read_to_string(out.join("Morning.edl")).unwrap();
        assert_eq!(edl.matches("* FROM CLIP NAME:").count(), 12);
        // (kept for a check by OpenTimelineIO itself, when asked)
        if let Some(keep) = std::env::var_os("KRAYUMI_HANDOFF_KEEP") {
            let _ = std::fs::remove_dir_all(&keep);
            std::fs::rename(&out, &keep).unwrap();
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn transitions_go_over_handles_and_sound_keeps_its_levels() {
        let mut s = ten_cuts();
        // scene 1: cut 1 dissolves into cut 2 over 12 frames, cut 2 fades through black
        // into cut 3 (its default: half a second); scene 2's rain half as loud, faded in
        {
            let sc = &mut s.cuts.edit()[0];
            sc.cuts[0].transition = Some("dissolve".into());
            sc.cuts[0].transition_len = Some(12);
            sc.cuts[1].transition = Some("fade-black".into());
        }
        s.sound.clips[0].gain = 0.5;
        s.sound.clips[0].mix.fade_in = 4;
        s.sound.clips[1].mix.keys = vec![(0, 1.0), (5, 2.0)];
        let dir = Path::new("/f");
        let (cuts, mut list, sounds) = plan(&s, dir, Format::Mp4);
        assert_eq!(list.transitions.len(), 2);
        let (d, f) = (&list.transitions[0], &list.transitions[1]);
        assert_eq!(
            (d.after, d.kind.as_str(), d.before, d.after_n),
            (0, "dissolve", 6, 6)
        );
        assert_eq!((f.after, f.before, f.after_n), (1, 6, 6));
        // handles: cut 1 its last picture 6 more; cut 2 its first 6 more and its last 6
        assert_eq!(cuts[0].pad, (0, 6));
        assert_eq!(cuts[1].pad, (6, 6));
        assert_eq!(cuts[2].pad, (6, 0));
        assert_eq!(
            (list.video[1].src, list.video[1].file_len),
            (6, list.video[1].len + 12)
        );
        // the timeline's places don't move: butted as before
        assert_eq!(list.video[1].rec, list.video[0].len as i64);
        let lens = HashMap::from([
            ("rain.wav".to_string(), 200u32),
            ("hit.wav".to_string(), 10),
        ]);
        place_sounds(&mut list, &sounds, &lens, dir);
        let rain = &list.audio[0][0];
        // (from frame 12 of the file: past the fade, half as loud)
        assert!(
            rain.level.iter().all(|(_, g)| (g - 0.5).abs() < 1e-4),
            "{:?}",
            rain.level
        );
        let hit = &list.audio[1][0];
        assert_eq!(hit.level.first().map(|p| p.0), Some(0));
        assert!(
            (hit.level.last().unwrap().1 - 2.0).abs() < 1e-4,
            "{:?}",
            hit.level
        );
        // OTIO: a dissolve and a custom fade, between their clips
        let o: serde_json::Value = serde_json::from_str(&otio(&list)).unwrap();
        let v = o["tracks"]["children"][0]["children"].as_array().unwrap();
        assert_eq!(v[1]["OTIO_SCHEMA"], "Transition.1");
        assert_eq!(v[1]["transition_type"], "SMPTE_Dissolve");
        assert_eq!(v[1]["in_offset"]["value"], 6.0);
        assert_eq!(v[3]["transition_type"], "Custom_Transition");
        assert_eq!(v[3]["name"], "Fade through black");
        // FCP XML: the clips run on under the transition, into their handles
        let x = xmeml(&list);
        assert_eq!(x.matches("<transitionitem>").count(), 2);
        assert!(x.contains("Cross Dissolve") && x.contains("Dip to Color Dissolve"));
        assert!(x.contains("<end>-1</end>") && x.contains("<start>-1</start>"));
        assert!(x.contains("<effectid>audiolevels</effectid>"));
        // EDL: two dissolve events
        let e = edl(&list);
        assert_eq!(e.matches(" D 012 ").count(), 2, "{e}");
    }

    #[test]
    fn file_urls_are_escaped() {
        assert_eq!(
            file_url(Path::new("C:/Films/a b.mp4"), ""),
            "file:///C:/Films/a%20b.mp4"
        );
        assert_eq!(
            file_url(Path::new("/a b/c#d.mp4"), ""),
            "file:///a%20b/c%23d.mp4"
        );
        assert_eq!(
            file_url(Path::new("/x/é.wav"), "localhost"),
            "file://localhost/x/%C3%A9.wav"
        );
    }
}
