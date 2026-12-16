//! The colour script (S23-T30): the whole film's colour at a glance. Every cut of every
//! scene in film order as small pictures (one, or a few spread over each cut), each with its
//! average colour, and across the top one band of those colours as long as the film, so a
//! mood shift (day into night, warm into cold) reads at once.
//!
//! - **The pictures** are each cut's frames through its camera (as the shot board makes
//!   them), made a few a frame while the window is open and made again when what they show
//!   changes.
//! - **A picture's colour** is the average of its pixels; the band gives each picture its
//!   share of the film (its part of the cut's length). Under each picture are its **main
//!   colours** (S15-T12: up to four, each as wide as its share of the picture).
//! - **Graded (S15-T12):** the pictures show each cut's finishing look and grade, as it
//!   plays and is exported.
//! - **Pick a picture** to go to that cut (and that frame); **Export picture…** saves the
//!   strip and its band as a PNG.
//!
//! Actions: `Colour script…`, `Colour script: close`, `Colour script: per <1–4>`,
//! `Colour script: go <scene> <cut> <frame>`, `Colour script: png <path>`.

use std::collections::HashMap;
use std::sync::Arc;

use super::Engine;
use super::board;
use super::frames::cuts;
use crate::state::State;

pub const OPEN: &str = "Colour script…";
pub const CLOSE: &str = "Colour script: close";
pub const PREFIX: &str = "Colour script: ";
/// (spelt out: practice checks look for it)
pub const PER: &str = "Colour script: per ";
/// A picture's size (px).
pub const THUMB: (u32, u32) = (160, 90);
/// The most pictures a cut.
pub const MOST_PER: u32 = 4;
/// Pictures made a frame.
const A_TICK: usize = 4;

/// One picture of the script: which cut and frame, and its share of the film.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub scene: usize,
    pub cut: usize,
    /// the cut's frame it shows
    pub frame: u32,
    /// how many of the film's frames it stands for
    pub frames: u32,
}

/// A picture made: what it's of, its pixels (`THUMB`, RGBA) and its average colour.
#[derive(Debug, Clone, PartialEq)]
pub struct Pic {
    pub sig: u64,
    pub px: Arc<Vec<u8>>,
    pub colour: [u8; 3],
    /// its main colours, most first, with their share of the picture (0–1, adding to 1)
    pub main: Vec<([u8; 3], f32)>,
}

/// How many main colours a picture shows at most.
pub const MAIN: usize = 4;

/// A picture's main colours (straight RGBA): its pixels gathered round up to [`MAIN`]
/// colours (k-means, started from the picture's darkest to lightest), most first, with
/// their share; ones under 3 % of the picture are left out (the rest share it).
pub fn main_colours(px: &[u8]) -> Vec<([u8; 3], f32)> {
    let all: Vec<[f32; 3]> = px
        .as_chunks::<4>()
        .0
        .iter()
        .step_by(3)
        .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
        .collect();
    if all.is_empty() {
        return Vec::new();
    }
    let luma = |c: &[f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let mut sorted = all.clone();
    sorted.sort_by(|a, b| luma(a).total_cmp(&luma(b)));
    let mut centres: Vec<[f32; 3]> = (0..MAIN)
        .map(|i| sorted[(sorted.len() - 1) * (2 * i + 1) / (2 * MAIN)])
        .collect();
    let mut owner = vec![0usize; all.len()];
    for _ in 0..8 {
        for (o, c) in owner.iter_mut().zip(&all) {
            *o = (0..centres.len())
                .min_by(|a, b| {
                    let d = |k: usize| (0..3).map(|i| (c[i] - centres[k][i]).powi(2)).sum::<f32>();
                    d(*a).total_cmp(&d(*b))
                })
                .unwrap_or(0);
        }
        let mut sum = vec![[0.0f32; 4]; centres.len()];
        for (o, c) in owner.iter().zip(&all) {
            for i in 0..3 {
                sum[*o][i] += c[i];
            }
            sum[*o][3] += 1.0;
        }
        for (k, s) in sum.iter().enumerate() {
            if s[3] > 0.0 {
                centres[k] = [s[0] / s[3], s[1] / s[3], s[2] / s[3]];
            }
        }
    }
    let mut count = vec![0usize; centres.len()];
    for o in &owner {
        count[*o] += 1;
    }
    // (the same colour twice: one)
    let mut out: Vec<([u8; 3], f32)> = Vec::new();
    for (k, c) in centres.iter().enumerate() {
        let rgb = c.map(|v| v.round().clamp(0.0, 255.0) as u8);
        let share = count[k] as f32 / all.len() as f32;
        match out
            .iter_mut()
            .find(|(o, _)| (0..3).all(|i| (o[i] as i32 - rgb[i] as i32).abs() <= 6))
        {
            Some(o) => o.1 += share,
            None => out.push((rgb, share)),
        }
    }
    out.retain(|(_, s)| *s >= 0.03);
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    let total: f32 = out.iter().map(|(_, s)| s).sum();
    if total > 0.0 {
        for o in &mut out {
            o.1 /= total;
        }
    }
    out
}

/// The window ([`State::colour_script`]).
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptUi {
    pub open: bool,
    /// pictures a cut (1–[`MOST_PER`])
    pub per: u32,
    /// the first row shown
    pub row: usize,
    pub pics: HashMap<(usize, usize, u32), Pic>,
    pub note: String,
}

impl Default for ScriptUi {
    fn default() -> Self {
        ScriptUi {
            open: false,
            per: 1,
            row: 0,
            pics: HashMap::new(),
            note: String::new(),
        }
    }
}

/// Every picture of the script, in film order: `per` spread over each cut (at the middles of
/// equal parts; fewer in a cut shorter than that).
pub fn samples(s: &State, per: u32) -> Vec<Sample> {
    let mut v = Vec::new();
    for (si, sc) in s.cuts.scenes.iter().enumerate() {
        for ci in 0..sc.cuts.len() {
            let len = cuts::len_of(s, si, ci).max(1);
            let n = per.clamp(1, MOST_PER).min(len);
            for k in 0..n {
                let (a, b) = (len * k / n, len * (k + 1) / n);
                v.push(Sample {
                    scene: si,
                    cut: ci,
                    frame: (a + b) / 2,
                    frames: b - a,
                });
            }
        }
    }
    v
}

/// The average colour of a picture (straight RGBA over white, as the pictures are).
pub fn average(px: &[u8]) -> [u8; 3] {
    let mut sum = [0u64; 3];
    let n = (px.len() / 4).max(1) as u64;
    for p in px.as_chunks::<4>().0 {
        for k in 0..3 {
            sum[k] += p[k] as u64;
        }
    }
    sum.map(|v| (v / n) as u8)
}

fn sig(e: &Engine, s: &State, sm: &Sample) -> u64 {
    use std::hash::{Hash, Hasher};
    let pairs = cuts::pairs_at(s, (sm.scene, sm.cut, sm.frame));
    let mut h = std::collections::hash_map::DefaultHasher::new();
    pairs.hash(&mut h);
    let c = cuts::camera_at(s, sm.scene, sm.cut, sm.frame);
    [c.x, c.y, c.w, c.h].map(f64::to_bits).hash(&mut h);
    // (graded again when the cut's finish changes)
    super::finish::finish_of(s, (sm.scene, sm.cut))
        .and_then(|f| serde_json::to_string(f).ok())
        .hash(&mut h);
    h.finish() ^ e.frames.revs_sig(&pairs)
}

/// One picture made.
fn make(e: &mut Engine, s: &State, sm: &Sample) -> Pic {
    let mut px = board::picture_frame(e, s, (sm.scene, sm.cut, sm.frame), THUMB, false, true);
    // (as it plays: the cut's look and grade, without the grain)
    if let Some(f) = super::finish::finish_of(s, (sm.scene, sm.cut)) {
        super::finish::look_stage(&mut px, THUMB, f);
    }
    Pic {
        sig: sig(e, s, sm),
        colour: average(&px),
        main: main_colours(&px),
        px: Arc::new(px),
    }
}

/// While the window is open: the pictures not made yet (or out of date), a few a frame.
/// Whether more are to come.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    if !s.colour_script.open {
        return false;
    }
    let mut made = 0;
    for sm in samples(s, s.colour_script.per) {
        let k = (sm.scene, sm.cut, sm.frame);
        let now = sig(e, s, &sm);
        if s.colour_script.pics.get(&k).is_some_and(|p| p.sig == now) {
            continue;
        }
        if made == A_TICK {
            return true;
        }
        let pic = make(e, s, &sm);
        s.colour_script.pics.insert(k, pic);
        made += 1;
    }
    false
}

/// The film's band: each picture's colour and its share of the film (0–1), in order (those
/// not made yet: None).
pub fn band(s: &State) -> Vec<(Option<[u8; 3]>, f32)> {
    let all = samples(s, s.colour_script.per);
    let total: u32 = all.iter().map(|x| x.frames).sum::<u32>().max(1);
    all.iter()
        .map(|sm| {
            (
                s.colour_script
                    .pics
                    .get(&(sm.scene, sm.cut, sm.frame))
                    .map(|p| p.colour),
                sm.frames as f32 / total as f32,
            )
        })
        .collect()
}

/// Every picture made now (for an export or a test).
pub fn make_all(e: &mut Engine, s: &mut State) {
    let was = s.colour_script.open;
    s.colour_script.open = true;
    while tick(e, s) {}
    s.colour_script.open = was;
}

/// The script as one picture: the film's band across the top, then the pictures in rows
/// (a scene to a row, wrapped), each with its colour under it. RGBA, and its size.
pub fn sheet(s: &State) -> (Vec<u8>, u32, u32) {
    let (tw, th) = THUMB;
    let all = samples(s, s.colour_script.per);
    // (as many a row as the longest scene has, up to eight)
    let mut most = 0u32;
    let mut run = (usize::MAX, 0u32);
    for sm in &all {
        run = if sm.scene == run.0 {
            (run.0, run.1 + 1)
        } else {
            (sm.scene, 1)
        };
        most = most.max(run.1);
    }
    let (gap, chip, band_h, cols) = (8u32, 14u32, 36u32, most.clamp(1, 8));
    // (a scene starts a new row)
    let mut rows: Vec<Vec<Sample>> = Vec::new();
    let mut last_scene = usize::MAX;
    for sm in all {
        if sm.scene != last_scene || rows.last().is_none_or(|r| r.len() as u32 == cols) {
            rows.push(Vec::new());
            last_scene = sm.scene;
        }
        if let Some(r) = rows.last_mut() {
            r.push(sm);
        }
    }
    let w = gap + cols * (tw + gap);
    let h = gap + band_h + gap + rows.len() as u32 * (th + chip + gap) + gap;
    let mut out = vec![0u8; (w * h * 4) as usize];
    let paper = [0xFB, 0xF8, 0xF3];
    let rect = |out: &mut [u8], x0: u32, y0: u32, rw: u32, rh: u32, c: [u8; 3]| {
        for y in y0..(y0 + rh).min(h) {
            for x in x0..(x0 + rw).min(w) {
                let o = ((y * w + x) * 4) as usize;
                out[o..o + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
    };
    rect(&mut out, 0, 0, w, h, paper);
    // the band
    let bw = w - 2 * gap;
    let mut x = gap as f32;
    for (c, share) in band(s) {
        let x1 = x + share * bw as f32;
        rect(
            &mut out,
            x.round() as u32,
            gap,
            (x1.round() - x.round()).max(1.0) as u32,
            band_h,
            c.unwrap_or([0xDD, 0xDD, 0xDD]),
        );
        x = x1;
    }
    // the pictures
    for (r, row) in rows.iter().enumerate() {
        let y0 = gap + band_h + gap + r as u32 * (th + chip + gap);
        for (i, sm) in row.iter().enumerate() {
            let x0 = gap + i as u32 * (tw + gap);
            if let Some(p) = s.colour_script.pics.get(&(sm.scene, sm.cut, sm.frame)) {
                for y in 0..th {
                    let src = ((y * tw) * 4) as usize;
                    let dst = (((y0 + y) * w + x0) * 4) as usize;
                    out[dst..dst + (tw * 4) as usize]
                        .copy_from_slice(&p.px[src..src + (tw * 4) as usize]);
                }
                // its main colours, each as wide as its share
                let mut cx = x0;
                for (k, (c, share)) in p.main.iter().enumerate() {
                    let cw = if k + 1 == p.main.len() {
                        x0 + tw - cx
                    } else {
                        ((tw as f32 * share).round() as u32).min(x0 + tw - cx)
                    };
                    rect(&mut out, cx, y0 + th, cw, chip, *c);
                    cx += cw;
                }
                if p.main.is_empty() {
                    rect(&mut out, x0, y0 + th, tw, chip, p.colour);
                }
            }
        }
    }
    (out, w, h)
}

/// Opens, closes, goes to a cut or exports. Returns whether it was its action.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        s.colour_script.open = true;
        s.colour_script.note.clear();
        tick(e, s);
        return true;
    }
    if name == CLOSE {
        s.colour_script = ScriptUi {
            per: s.colour_script.per,
            ..Default::default()
        };
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let (word, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    match word {
        "per" => {
            if let Ok(n) = arg.trim().parse::<u32>() {
                s.colour_script.per = n.clamp(1, MOST_PER);
                s.colour_script.row = 0;
            }
        }
        "go" => {
            let v: Vec<u32> = arg
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            if let [si, ci, f] = v[..] {
                let (si, ci) = (si as usize, ci as usize);
                if cuts::go(e, s, si, ci, f) {
                    s.frame = f.min(s.frames.saturating_sub(1));
                    super::frames::show(e, s);
                    s.colour_script.open = false;
                    s.colour_script.pics.clear();
                }
            }
        }
        "png" => {
            make_all(e, s);
            let path = std::path::Path::new(arg.trim());
            let (px, w, h) = sheet(s);
            s.colour_script.note = match image::RgbaImage::from_raw(w, h, px)
                .ok_or_else(|| "the picture didn't come out".to_string())
                .and_then(|img| img.save(path).map_err(|e| e.to_string()))
            {
                Ok(()) => format!(
                    "Saved {}.",
                    path.file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into())
                ),
                Err(e) => format!("Couldn't save the colour script: {e}"),
            };
        }
        _ => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::frames::{self, Cel, Mark};
    use std::time::Instant;

    /// Day into night: cut `k` of `n`'s sky, from a pale day blue to a deep night blue.
    fn sky(k: usize, n: usize) -> [u8; 3] {
        let t = k as f32 / (n - 1) as f32;
        let day = [0x9C, 0xD4, 0xF5];
        let night = [0x10, 0x16, 0x3A];
        [0, 1, 2].map(|i| (day[i] as f32 + (night[i] as f32 - day[i] as f32) * t) as u8)
    }

    /// A 30-cut film (three scenes of ten): each cut a sky, a few frames long.
    fn film() -> (Engine, State) {
        let (w, h) = (128, 72);
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(w, h);
        e.tick(&mut s, Instant::now());
        let layer = s.sheet.tracks[0].layer;
        for t in s.sheet.tracks.iter_mut() {
            t.cels.clear();
        }
        s.sheet.tracks[0].kind = 'C';
        let n = 30;
        let ds: Vec<u32> = (0..n)
            .map(|k| {
                let c = sky(k, n);
                let px: Vec<u8> = (0..w * h).flat_map(|_| [c[0], c[1], c[2], 255]).collect();
                let d = e.painter.new_drawing();
                assert!(e.painter.put_drawing(d, &px));
                d
            })
            .collect();
        let scenes: Vec<cuts::SceneData> = (0..3)
            .map(|sc| cuts::SceneData {
                id: sc as u32 + 1,
                name: format!("Scene {}", sc + 1),
                cuts: (0..10)
                    .map(|c| {
                        let k = sc * 10 + c;
                        let mut tracks = std::collections::BTreeMap::new();
                        tracks.insert(layer, vec![Cel::new(ds[k], 6 + (k % 3) as u32, Mark::None)]);
                        cuts::CutData {
                            id: k as u32 + 1,
                            name: format!("Cut {}", c + 1),
                            tracks,
                            ..Default::default()
                        }
                    })
                    .collect(),
                ..Default::default()
            })
            .collect();
        s.cuts.scenes = Arc::new(scenes);
        s.cuts.scene = 0;
        s.cuts.cut = 0;
        s.sheet.tracks[0].cels = vec![Cel::new(ds[0], 6, Mark::None)];
        frames::sync(&mut e, &mut s);
        e.tick(&mut s, Instant::now());
        (e, s)
    }

    #[test]
    fn a_30_cut_film_shows_day_turning_to_night_in_its_band() {
        let (mut e, mut s) = film();
        assert!(apply(&mut e, &mut s, OPEN));
        make_all(&mut e, &mut s);
        let b = band(&s);
        assert_eq!(b.len(), 30, "one picture a cut");
        let total: f32 = b.iter().map(|x| x.1).sum();
        assert!((total - 1.0).abs() < 1e-4);
        // each picture's colour is its cut's sky, so the band goes from day to night
        let lum = |c: [u8; 3]| 0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32;
        for (k, (c, _)) in b.iter().enumerate() {
            let c = c.expect("made");
            let want = sky(k, 30);
            assert!(apart(c, want) <= 2, "cut {k}: {c:?} vs {want:?}");
            if k > 0 {
                assert!(lum(c) < lum(b[k - 1].0.unwrap()), "darker each cut");
            }
        }
        // several a cut: four a cut where they fit
        assert!(apply(&mut e, &mut s, &format!("{PER}4")));
        assert_eq!(samples(&s, 4).len(), 120);
        // the export (one a cut again): the band across the top, day on the left, night on
        // the right
        assert!(apply(&mut e, &mut s, &format!("{PER}1")));
        let (px, w, _) = sheet(&s);
        let at = |x: u32, y: u32| {
            let o = ((y * w + x) * 4) as usize;
            [px[o], px[o + 1], px[o + 2]]
        };
        assert!(apart(at(10, 20), sky(0, 30)) <= 4, "{:?}", at(10, 20));
        assert!(
            apart(at(w - 10, 20), sky(29, 30)) <= 4,
            "{:?}",
            at(w - 10, 20)
        );
        // picking a picture goes to its cut and frame
        assert!(apply(&mut e, &mut s, &format!("{PREFIX}go 2 4 3")));
        assert_eq!((s.cuts.scene, s.cuts.cut, s.frame), (2, 4, 3));
        assert!(!s.colour_script.open);
    }

    fn apart(a: [u8; 3], b: [u8; 3]) -> u8 {
        (0..3).map(|k| a[k].abs_diff(b[k])).max().unwrap()
    }

    #[test]
    fn samples_spread_over_each_cut() {
        let (_e, s) = film();
        let v = samples(&s, 3);
        // cut 1 is 6 frames: 0–1, 2–3, 4–5
        assert_eq!(
            v.iter()
                .take(3)
                .map(|x| (x.frame, x.frames))
                .collect::<Vec<_>>(),
            [(1, 2), (3, 2), (5, 2)]
        );
    }

    /// S15-T12: a picture's main colours, with their shares.
    #[test]
    fn main_colours_are_found_with_their_shares() {
        // two thirds red, one third blue
        let px: Vec<u8> = (0..90 * 60)
            .flat_map(|i| {
                if i % 90 < 60 {
                    [220, 30, 30, 255]
                } else {
                    [20, 40, 200, 255]
                }
            })
            .collect();
        let m = main_colours(&px);
        assert_eq!(m.len(), 2, "{m:?}");
        assert!(
            apart(m[0].0, [220, 30, 30]) <= 2 && (m[0].1 - 2.0 / 3.0).abs() < 0.03,
            "{m:?}"
        );
        assert!(apart(m[1].0, [20, 40, 200]) <= 2, "{m:?}");
        let total: f32 = m.iter().map(|x| x.1).sum();
        assert!((total - 1.0).abs() < 1e-4);
        // one colour: one
        let flat: Vec<u8> = (0..400).flat_map(|_| [10, 200, 30, 255]).collect();
        assert_eq!(main_colours(&flat).len(), 1);
        assert!(main_colours(&[]).is_empty());
    }

    /// S15-T12: the colour script shows a cut's grade, and makes its pictures again when
    /// the grade changes.
    #[test]
    fn a_graded_cut_shows_graded_in_the_colour_script() {
        let (mut e, mut s) = film();
        assert!(apply(&mut e, &mut s, OPEN));
        make_all(&mut e, &mut s);
        let before = band(&s)[0].0.expect("made");
        assert!(apart(before, sky(0, 30)) <= 2);
        s.cuts.edit()[0].cuts[0].finish = Some(ppstudio::Finish {
            map_dark: "#ff0000".into(),
            map_light: "#ff0000".into(),
            map_amount: 1.0,
            ..Default::default()
        });
        make_all(&mut e, &mut s);
        let after = band(&s)[0].0.expect("made");
        assert!(apart(after, [255, 0, 0]) <= 3, "{after:?}");
        // the next cut, ungraded, is as it was
        assert!(apart(band(&s)[1].0.expect("made"), sky(1, 30)) <= 2);
    }
}
