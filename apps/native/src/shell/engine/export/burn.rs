//! Review exports with burn-in (S23-T29): the export dialog's option to print on every frame
//! what reviewers give notes by — the project, scene and cut names, the cut's frame number,
//! the timecode, the date — and an optional watermark across the middle, at a corner or edge
//! and a size chosen. Only the frames of an export with it on carry it; the normal export
//! is untouched.
//!
//! The text of each output frame is worked out on the window's thread (the frames' cuts are
//! known there); the export's renderer draws it on each frame (a held drawing becomes as
//! many frames, each with its own number), with the app's own font, the same everywhere.

use crate::shell::engine::frames::cuts::OutFrame;
use crate::shell::engine::tools::text::{TextSpec, Typesetter};
use crate::state::State;

/// Where the text goes: (id, name).
pub const PLACES: [(&str, &str); 6] = [
    ("top-left", "Top left"),
    ("top", "Top"),
    ("top-right", "Top right"),
    ("bottom-left", "Bottom left"),
    ("bottom", "Bottom"),
    ("bottom-right", "Bottom right"),
];

/// The sizes offered: the text's height as a share of the frame's (per mille).
pub const SIZES: [(u32, &str); 3] = [(25, "Small"), (35, "Medium"), (50, "Large")];

/// What the dialog asks for ([`super::ExportUi::burn`]).
#[derive(Debug, Clone, PartialEq)]
pub struct BurnSpec {
    pub on: bool,
    pub project: bool,
    pub scene: bool,
    pub cut: bool,
    pub frame: bool,
    pub timecode: bool,
    pub date: bool,
    /// across the middle, faint ("" none)
    pub watermark: String,
    /// an index into [`PLACES`]
    pub place: usize,
    /// an index into [`SIZES`]
    pub size: usize,
}

impl Default for BurnSpec {
    fn default() -> Self {
        BurnSpec {
            on: false,
            project: false,
            scene: true,
            cut: true,
            frame: true,
            timecode: true,
            date: false,
            watermark: String::new(),
            place: 3,
            size: 1,
        }
    }
}

/// What the renderer draws: each output frame's text, the watermark, where and how big.
#[derive(Debug, Clone, PartialEq)]
pub struct Burn {
    pub lines: Vec<String>,
    pub watermark: String,
    pub place: usize,
    /// text height ÷ frame height
    pub size: f32,
}

/// A timecode (HH:MM:SS:FF) for output frame `n` at `fps`.
pub fn timecode(n: u32, fps: u32) -> String {
    let fps = fps.max(1);
    let (ff, s) = (n % fps, n / fps);
    format!(
        "{:02}:{:02}:{:02}:{:0w$}",
        s / 3600,
        (s / 60) % 60,
        s % 60,
        ff,
        w = if fps > 99 { 3 } else { 2 }
    )
}

/// Today as YYYY-MM-DD (UTC).
fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    let days = secs.div_euclid(86_400);
    // (civil from days, Howard Hinnant's)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{m:02}-{d:02}", if m <= 2 { y + 1 } else { y })
}

/// The burn-in for these output frames (at `fps` out), if the dialog has it on.
pub fn for_export(s: &State, out: &[OutFrame], fps: u32) -> Option<Burn> {
    let b = &s.export.burn;
    if !b.on {
        return None;
    }
    let date = today();
    let lines = out
        .iter()
        .enumerate()
        .map(|(n, o)| {
            let (si, ci, f) = o.src;
            let mut parts: Vec<String> = Vec::new();
            if b.project {
                parts.push(s.project.name.clone());
            }
            let sc = s.cuts.scenes.get(si);
            if b.scene
                && let Some(sc) = sc
            {
                parts.push(sc.name.clone());
            }
            if b.cut
                && let Some(c) = sc.and_then(|sc| sc.cuts.get(ci))
            {
                parts.push(c.name.clone());
            }
            if b.frame {
                parts.push(format!("Frame {}", f + 1));
            }
            if b.timecode {
                parts.push(timecode(n as u32, fps));
            }
            if b.date {
                parts.push(date.clone());
            }
            parts.join("  ·  ")
        })
        .collect();
    Some(Burn {
        lines,
        watermark: b.watermark.trim().to_string(),
        place: b.place.min(PLACES.len() - 1),
        size: SIZES[b.size.min(SIZES.len() - 1)].0 as f32 / 1000.0,
    })
}

/// `src` (straight RGBA8, `sw` wide) laid over `dst` at (x, y), times `alpha`.
fn over(dst: &mut [u8], (w, h): (u32, u32), src: &[u8], sw: u32, (x, y): (i32, i32), alpha: f32) {
    let sh = (src.len() / 4) as u32 / sw.max(1);
    for row in 0..sh {
        let dy = y + row as i32;
        if dy < 0 || dy >= h as i32 {
            continue;
        }
        for col in 0..sw {
            let dx = x + col as i32;
            if dx < 0 || dx >= w as i32 {
                continue;
            }
            let si = ((row * sw + col) * 4) as usize;
            let a = src[si + 3] as f32 / 255.0 * alpha;
            if a <= 0.0 {
                continue;
            }
            let di = ((dy as u32 * w + dx as u32) * 4) as usize;
            let da = dst[di + 3] as f32 / 255.0;
            let oa = a + da * (1.0 - a);
            for k in 0..3 {
                let c = src[si + k] as f32 * a + dst[di + k] as f32 * da * (1.0 - a);
                dst[di + k] = if oa > 0.0 {
                    (c / oa).round().clamp(0.0, 255.0) as u8
                } else {
                    0
                };
            }
            dst[di + 3] = (oa * 255.0).round() as u8;
        }
    }
}

/// A dark box over `dst` (x, y, w, h), at `alpha`.
fn shade(dst: &mut [u8], (w, h): (u32, u32), r: (i32, i32, i32, i32), alpha: f32) {
    let (x0, y0) = (r.0.max(0), r.1.max(0));
    let (x1, y1) = ((r.0 + r.2).min(w as i32), (r.1 + r.3).min(h as i32));
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y as u32 * w + x as u32) * 4) as usize;
            for k in 0..3 {
                dst[i + k] = (dst[i + k] as f32 * (1.0 - alpha)).round() as u8;
            }
            dst[i + 3] = (dst[i + 3] as f32 + (255.0 - dst[i + 3] as f32) * alpha).round() as u8;
        }
    }
}

impl Burn {
    /// Draws output frame `n`'s text (and the watermark) on `px` (straight RGBA8, `size`).
    pub fn draw(&self, ts: &mut Typesetter, px: &mut [u8], (w, h): (u32, u32), n: u32) {
        if px.len() < (w * h * 4) as usize || w == 0 || h == 0 {
            return;
        }
        // the watermark: big and faint across the middle
        if !self.watermark.is_empty() {
            let spec = TextSpec {
                text: self.watermark.clone(),
                font: "sans-serif".into(),
                size: (h as f32 * 0.09).max(8.0),
                color: "#ffffff".into(),
                bold: true,
                outline: (h as f32 * 0.004).max(1.0),
                outline_color: Some("#000000".into()),
                ..Default::default()
            };
            let l = ts.layout(&spec);
            let spec = TextSpec {
                x: ((w as f32 - l.width) / 2.0).round(),
                y: ((h as f32 - l.height) / 2.0).round(),
                ..spec
            };
            let t = ts.render(&spec, w, h);
            over(px, (w, h), &t.rgba, t.w, (t.x, t.y), 0.3);
        }
        let Some(line) = self.lines.get(n as usize).filter(|l| !l.is_empty()) else {
            return;
        };
        let size = (h as f32 * self.size).max(8.0);
        let spec = TextSpec {
            text: line.clone(),
            font: "sans-serif".into(),
            size,
            color: "#ffffff".into(),
            bold: true,
            line_height: 1.2,
            ..Default::default()
        };
        let l = ts.layout(&spec);
        let pad = (size * 0.4).round();
        let margin = (h as f32 * 0.025).round();
        let (bw, bh) = (l.width + 2.0 * pad, l.height + pad);
        let (fw, fh) = (w as f32, h as f32);
        let bx = match self.place % 3 {
            0 => margin,
            1 => (fw - bw) / 2.0,
            _ => fw - bw - margin,
        };
        let by = if self.place < 3 {
            margin
        } else {
            fh - bh - margin
        };
        shade(
            px,
            (w, h),
            (bx as i32, by as i32, bw.ceil() as i32, bh.ceil() as i32),
            0.6,
        );
        let spec = TextSpec {
            x: (bx + pad).round(),
            y: (by + pad / 2.0).round(),
            ..spec
        };
        let t = ts.render(&spec, w, h);
        over(px, (w, h), &t.rgba, t.w, (t.x, t.y), 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timecodes_count_frames_at_the_rate() {
        assert_eq!(timecode(0, 24), "00:00:00:00");
        assert_eq!(timecode(23, 24), "00:00:00:23");
        assert_eq!(timecode(24, 24), "00:00:01:00");
        assert_eq!(timecode(24 * 61 + 5, 24), "00:01:01:05");
        assert_eq!(timecode(25 * 3600, 25), "01:00:00:00");
        assert_eq!(today().len(), 10);
    }

    #[test]
    fn the_text_lands_where_its_asked_for() {
        let mut ts = Typesetter::own_font_only();
        let (w, h) = (320u32, 180u32);
        let b = Burn {
            lines: vec!["Cut 1  ·  Frame 1".into()],
            watermark: String::new(),
            place: 3,
            size: 0.05,
        };
        let mut px = vec![255u8; (w * h * 4) as usize];
        b.draw(&mut ts, &mut px, (w, h), 0);
        // the bottom-left corner darkened, the top-right left white
        let at = |x: u32, y: u32| px[((y * w + x) * 4) as usize];
        assert!(at(8, h - 8) < 200, "bottom left: {}", at(8, h - 8));
        assert_eq!(at(w - 4, 4), 255);
        // a frame past the lines: nothing
        let mut px2 = vec![255u8; (w * h * 4) as usize];
        b.draw(&mut ts, &mut px2, (w, h), 5);
        assert!(px2.iter().all(|v| *v == 255));
    }
}
