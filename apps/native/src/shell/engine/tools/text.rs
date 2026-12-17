//! Text layers, as the current app's (`text.ts`): what a text is ([`TextSpec`], kept on its
//! layer as JSON, the current app's field names), how its lines are laid out (wrapped to its
//! width, aligned), and drawing it into pixels: the generic families (sans-serif, serif,
//! monospace, cursive), the system's installed fonts, and font files imported into the
//! project; bold, italic, letter spacing, line height, turned about the box's centre. The
//! app's own font, Inter, stands in when a font isn't there.

use cosmic_text::{
    Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Style, SwashCache, SwashContent, Weight,
};
use serde::{Deserialize, Serialize};

const INTER: &[u8] = include_bytes!("../../../../../../crates/ui/fonts/Inter.ttf");

/// The families every system has.
pub const GENERIC_FONTS: [&str; 4] = ["sans-serif", "serif", "monospace", "cursive"];
/// Common system fonts, offered when they're installed.
pub const SYSTEM_FONTS: [&str; 21] = [
    "Arial",
    "Helvetica",
    "Verdana",
    "Tahoma",
    "Trebuchet MS",
    "Segoe UI",
    "Georgia",
    "Times New Roman",
    "Palatino",
    "Garamond",
    "Courier New",
    "Impact",
    "Comic Sans MS",
    "Noto Sans",
    "Noto Serif",
    "DejaVu Sans",
    "DejaVu Serif",
    "Liberation Sans",
    "Liberation Serif",
    "Ubuntu",
    "Cantarell",
];
pub const SIZE_MIN: f32 = 4.0;
pub const SIZE_MAX: f32 = 1000.0;
const MAX_CHARS: usize = 5000;

/// A text, as its layer keeps it (the current app's `TextSpec`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextSpec {
    pub text: String,
    pub font: String,
    /// canvas px
    pub size: f32,
    /// "#rrggbb"
    pub color: String,
    pub bold: bool,
    pub italic: bool,
    /// "left", "center" or "right"
    pub align: String,
    /// times the size
    pub line_height: f32,
    /// after each letter, canvas px
    pub letter_spacing: f32,
    /// the box's top left (before turning)
    pub x: f32,
    pub y: f32,
    /// lines wrap at this width (0: only at line breaks)
    pub width: f32,
    /// degrees clockwise about the box's centre
    pub rotate: f32,
    /// styled runs: from a letter on (counted in characters), a look of their own, each
    /// keeping what earlier runs set unless it sets it again (none: one look for all)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<TextRun>,
    /// a line under the letters
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub underline: bool,
    /// an outline round the letters, canvas px (0: none), in its colour ("#rrggbb")
    #[serde(default, skip_serializing_if = "is_zero")]
    pub outline: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline_color: Option<String>,
    /// set top to bottom, columns right to left, as manga (S19-T17); its wrap width is the
    /// box's height then
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub vertical: bool,
    /// warped into an arc (#403): degrees its line turns from end to end, about the box's
    /// middle (positive arches up, negative sags; 0: straight). One line.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub arc: f32,
    /// along a path (#403): its points (canvas px), the letters standing on it in order
    /// from its start (empty: laid out in the box). One line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<[f32; 2]>,
    /// a flag warp (#403): the text waves up and down once across, -100–100 (% of half
    /// its size); 0: none
    #[serde(default, skip_serializing_if = "is_zero")]
    pub flag: f32,
    /// a bulge warp (#403): the middle of the text taller (positive) or pinched
    /// (negative), -100–100; 0: none
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bulge: f32,
}

/// The action that stands the text being written on the nearest shape layer's outline.
pub const ALONG: &str = "Text: along a shape";
/// `Text: arc <degrees>`: the text bent into an arc.
pub const ARC: &str = "Text: arc ";

/// `Text: flag <-100–100>` and `Text: bulge <-100–100>`: the text warped (#403).
pub const FLAG: &str = "Text: flag ";
pub const BULGE: &str = "Text: bulge ";
/// The flag and bulge warps' limit (either way).
pub const WARP_MAX: f32 = 100.0;

/// Text styles (#403): the look being written saved as a character style or a paragraph
/// style; `Text: style <n>` gives a saved one to the text, `Text: forget style <n>` drops it.
pub const SAVE_CHARACTER: &str = "Text: save character style";
pub const SAVE_PARAGRAPH: &str = "Text: save paragraph style";
pub const USE_STYLE: &str = "Text: style ";
pub const FORGET_STYLE: &str = "Text: forget style ";
/// Most text styles kept.
pub const STYLES_MAX: usize = 40;

/// A saved text style (#403, Settings keeps them for every project): a character style
/// (the letters' look) or a paragraph style (that, and how the lines sit: alignment, line
/// height, letter spacing, wrap width).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SavedStyle {
    pub name: String,
    pub paragraph: bool,
    pub font: String,
    pub size: f32,
    pub color: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub outline: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline_color: Option<String>,
    pub align: String,
    pub line_height: f32,
    pub letter_spacing: f32,
    pub width: f32,
}

impl SavedStyle {
    /// The look of `s` where it's being written (its last letter's, runs and all) saved,
    /// named after it ("Georgia 48 bold", "¶ Georgia 48 centre"), not as one in `taken`.
    pub fn of(s: &TextSpec, paragraph: bool, taken: &[SavedStyle]) -> SavedStyle {
        let n = s.text.chars().count();
        let l = s.look_at(n.saturating_sub(1));
        let mut name = format!("{} {}", l.font, l.size.round());
        if l.bold {
            name.push_str(" bold");
        }
        if l.italic {
            name.push_str(" italic");
        }
        if paragraph {
            let align = match s.align.as_str() {
                "center" => "centre",
                a => a,
            };
            name = format!("¶ {name} {align}");
        }
        let base = name.clone();
        let mut k = 2;
        while taken.iter().any(|t| t.name == name) {
            name = format!("{base} {k}");
            k += 1;
        }
        SavedStyle {
            name,
            paragraph,
            font: l.font,
            size: l.size,
            color: l.color,
            bold: l.bold,
            italic: l.italic,
            underline: l.underline,
            outline: s.outline,
            outline_color: s.outline_color.clone(),
            align: s.align.clone(),
            line_height: s.line_height,
            letter_spacing: s.letter_spacing,
            width: s.width,
        }
    }

    /// Given to the whole of `s`: its letters' look (any styled runs let go), and for a
    /// paragraph style how its lines sit too.
    pub fn apply_whole(&self, s: &mut TextSpec) {
        s.font = self.font.clone();
        s.size = self.size.clamp(SIZE_MIN, SIZE_MAX);
        s.color = self.color.clone();
        s.bold = self.bold;
        s.italic = self.italic;
        s.underline = self.underline;
        s.outline = self.outline.clamp(0.0, 16.0);
        s.outline_color = self.outline_color.clone();
        s.runs.clear();
        if self.paragraph {
            s.align = self.align.clone();
            s.line_height = self.line_height.clamp(0.5, 4.0);
            s.letter_spacing = self.letter_spacing.clamp(-50.0, 200.0);
            s.width = self.width.clamp(0.0, 1e5);
        }
    }

    /// A character style given to what's typed next on (a styled run from the text's end).
    pub fn apply_from_end(&self, s: &mut TextSpec) {
        let st = self.clone();
        s.style_from_end(|r| {
            r.font = Some(st.font.clone());
            r.size = Some(st.size.clamp(SIZE_MIN, SIZE_MAX));
            r.color = Some(st.color.clone());
            r.bold = Some(st.bold);
            r.italic = Some(st.italic);
            r.underline = Some(st.underline);
        });
    }
}

/// Most points a text's path keeps.
pub const PATH_POINTS_MAX: usize = 4000;
/// The arc's limit, degrees.
pub const ARC_MAX: f32 = 359.0;

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

/// A styled run: from letter `from` on, what it changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct TextRun {
    pub from: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
}

/// One letter's look (the text's own, then its runs').
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub size: f32,
    pub color: String,
    pub font: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

impl TextSpec {
    /// The look of letter `i` (counted in characters).
    pub fn look_at(&self, i: usize) -> Look {
        let mut l = Look {
            size: self.size,
            color: self.color.clone(),
            font: self.font.clone(),
            bold: self.bold,
            italic: self.italic,
            underline: self.underline,
        };
        for r in self.runs.iter().filter(|r| r.from <= i) {
            if let Some(v) = r.size {
                l.size = v;
            }
            if let Some(v) = &r.color {
                l.color = v.clone();
            }
            if let Some(v) = &r.font {
                l.font = v.clone();
            }
            if let Some(v) = r.bold {
                l.bold = v;
            }
            if let Some(v) = r.italic {
                l.italic = v;
            }
            if let Some(v) = r.underline {
                l.underline = v;
            }
        }
        l
    }

    /// Drawn with styled runs, an underline, an outline or justified (else the plain way).
    pub fn rich(&self) -> bool {
        !self.runs.is_empty() || self.underline || self.outline > 0.0 || self.align == "justify"
    }

    /// From the end of the text on (what's typed next), `change` set: a run there (or the
    /// one already there changed).
    pub fn style_from_end(&mut self, change: impl FnOnce(&mut TextRun)) {
        let n = self.text.chars().count();
        if self.runs.last().is_none_or(|r| r.from != n) {
            self.runs.push(TextRun {
                from: n,
                ..Default::default()
            });
        }
        if let Some(r) = self.runs.last_mut() {
            change(r);
        }
    }

    /// Runs past the text's end, and empty ones, let go (letters deleted).
    pub fn tidy_runs(&mut self) {
        let n = self.text.chars().count();
        // (one at the very end stays: what's typed next takes it)
        self.runs.retain(|r| r.from <= n);
        self.runs.retain(|r| {
            r.size.is_some()
                || r.color.is_some()
                || r.font.is_some()
                || r.bold.is_some()
                || r.italic.is_some()
                || r.underline.is_some()
        });
        self.runs.sort_by_key(|r| r.from);
        self.runs.dedup_by(|b, a| {
            if a.from == b.from {
                // (the later of two at one place wins where it says)
                a.size = b.size.or(a.size);
                a.color = b.color.take().or(a.color.take());
                a.font = b.font.take().or(a.font.take());
                a.bold = b.bold.or(a.bold);
                a.italic = b.italic.or(a.italic);
                a.underline = b.underline.or(a.underline);
                true
            } else {
                false
            }
        });
    }
}

impl Default for TextSpec {
    fn default() -> TextSpec {
        TextSpec {
            text: String::new(),
            font: "sans-serif".into(),
            size: 64.0,
            color: "#16161a".into(),
            bold: false,
            italic: false,
            align: "left".into(),
            line_height: 1.2,
            letter_spacing: 0.0,
            x: 0.0,
            y: 0.0,
            width: 0.0,
            rotate: 0.0,
            runs: Vec::new(),
            underline: false,
            outline: 0.0,
            outline_color: None,
            vertical: false,
            arc: 0.0,
            path: Vec::new(),
            flag: 0.0,
            bulge: 0.0,
        }
    }
}

/// A text from its JSON (a layer's), filled in and kept in bounds (the current app's
/// `parseText`); None if it isn't one.
pub fn parse_text(json: &str) -> Option<TextSpec> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let o = v.as_object()?;
    let d = TextSpec::default();
    let num = |k: &str, lo: f32, hi: f32, def: f32| {
        o.get(k)
            .and_then(|x| x.as_f64())
            .filter(|x| x.is_finite())
            .map_or(def, |x| (x as f32).clamp(lo, hi))
    };
    let s = |k: &str| o.get(k).and_then(|x| x.as_str());
    let colour = s("color").filter(|c| {
        c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|h| h.is_ascii_hexdigit())
    });
    Some(TextSpec {
        text: s("text").map_or(String::new(), |t| t.chars().take(MAX_CHARS).collect()),
        font: s("font")
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map_or(d.font.clone(), |f| f.chars().take(100).collect()),
        size: num("size", SIZE_MIN, SIZE_MAX, d.size),
        color: colour.map_or(d.color.clone(), str::to_string),
        bold: o.get("bold") == Some(&serde_json::Value::Bool(true)),
        italic: o.get("italic") == Some(&serde_json::Value::Bool(true)),
        align: match s("align") {
            Some("center") => "center".into(),
            Some("right") => "right".into(),
            Some("justify") => "justify".into(),
            _ => "left".into(),
        },
        line_height: num("lineHeight", 0.5, 4.0, d.line_height),
        letter_spacing: num("letterSpacing", -50.0, 200.0, 0.0),
        x: num("x", -1e5, 1e5, 0.0),
        y: num("y", -1e5, 1e5, 0.0),
        width: num("width", 0.0, 1e5, 0.0),
        rotate: num("rotate", -360.0, 360.0, 0.0),
        runs: o
            .get("runs")
            .and_then(|r| serde_json::from_value::<Vec<TextRun>>(r.clone()).ok())
            .map(|mut runs| {
                runs.truncate(500);
                for r in &mut runs {
                    r.size = r
                        .size
                        .filter(|v| v.is_finite())
                        .map(|v| v.clamp(SIZE_MIN, SIZE_MAX));
                    r.color = r.color.take().filter(|c| {
                        c.len() == 7
                            && c.starts_with('#')
                            && c[1..].chars().all(|h| h.is_ascii_hexdigit())
                    });
                    r.font = r.font.take().map(|f| f.chars().take(100).collect());
                }
                runs.sort_by_key(|r| r.from);
                runs
            })
            .unwrap_or_default(),
        underline: o.get("underline") == Some(&serde_json::Value::Bool(true)),
        outline: num("outline", 0.0, 16.0, 0.0),
        outline_color: s("outlineColor")
            .filter(|c| {
                c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|h| h.is_ascii_hexdigit())
            })
            .map(str::to_string),
        vertical: o.get("vertical") == Some(&serde_json::Value::Bool(true)),
        arc: num("arc", -ARC_MAX, ARC_MAX, 0.0),
        flag: num("flag", -WARP_MAX, WARP_MAX, 0.0),
        bulge: num("bulge", -WARP_MAX, WARP_MAX, 0.0),
        path: o
            .get("path")
            .and_then(|v| v.as_array())
            .map(|pts| {
                pts.iter()
                    .take(PATH_POINTS_MAX)
                    .filter_map(|p| {
                        let a = p.as_array()?;
                        let (x, y) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
                        (x.is_finite() && y.is_finite())
                            .then(|| [(x as f32).clamp(-1e5, 1e5), (y as f32).clamp(-1e5, 1e5)])
                    })
                    .collect::<Vec<_>>()
            })
            .filter(|v| v.len() >= 2)
            .unwrap_or_default(),
    })
}

/// The text as its layer keeps it.
pub fn text_json(s: &TextSpec) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

/// A laid-out line: its text, where it starts in the box, its width.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
}

/// The lines and the box (before turning).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextLayout {
    pub lines: Vec<TextLine>,
    pub width: f32,
    pub height: f32,
}

/// Lines of a text, wrapped to its width (words; a word too long is cut) and aligned (the
/// current app's `layoutText`). `measure` gives a string's width without letter spacing.
pub fn layout_text(s: &TextSpec, measure: &mut dyn FnMut(&str) -> f32) -> TextLayout {
    let mut wide = |t: &str| measure(t) + s.letter_spacing * t.chars().count() as f32;
    let mut rows: Vec<String> = Vec::new();
    let push = |line: &str, rows: &mut Vec<String>, wide: &mut dyn FnMut(&str) -> f32| {
        let mut chars: Vec<char> = line.chars().collect();
        while chars.len() > 1 && wide(&chars.iter().collect::<String>()) > s.width {
            let mut n = chars.len() - 1;
            while n > 1 && wide(&chars[..n].iter().collect::<String>()) > s.width {
                n -= 1;
            }
            rows.push(chars[..n].iter().collect());
            chars = chars[n..].to_vec();
        }
        rows.push(chars.into_iter().collect());
    };
    for para in s.text.split('\n') {
        if s.width <= 0.0 {
            rows.push(para.to_string());
            continue;
        }
        let mut line = String::new();
        // (words and the spaces between them, as JS's split(/(\s+)/))
        let mut parts: Vec<String> = Vec::new();
        for c in para.chars() {
            let sp = c.is_whitespace();
            match parts.last_mut() {
                Some(p) if p.chars().next().is_some_and(|x| x.is_whitespace()) == sp => p.push(c),
                _ => parts.push(c.to_string()),
            }
        }
        for word in parts {
            let next = format!("{line}{word}");
            if line.is_empty() || wide(next.trim_end()) <= s.width {
                line = next;
                continue;
            }
            push(line.trim_end(), &mut rows, &mut wide);
            line = if word.trim().is_empty() {
                String::new()
            } else {
                word
            };
        }
        push(&line, &mut rows, &mut wide);
    }
    let widths: Vec<f32> = rows.iter().map(|r| wide(r)).collect();
    let width = if s.width > 0.0 {
        s.width
    } else {
        widths.iter().cloned().fold(0.0, f32::max)
    };
    let step = s.size * s.line_height;
    TextLayout {
        lines: rows
            .into_iter()
            .zip(&widths)
            .enumerate()
            .map(|(i, (text, &w))| TextLine {
                text,
                width: w,
                y: i as f32 * step,
                x: match s.align.as_str() {
                    "center" => (width - w) / 2.0,
                    "right" => width - w,
                    _ => 0.0,
                },
            })
            .collect(),
        width,
        height: widths.len() as f32 * step,
    }
}

/// The box's corners on the canvas (turned): top-left, top-right, bottom-right, bottom-left.
pub fn box_corners(s: &TextSpec, w: f32, h: f32, pad: f32) -> [(f32, f32); 4] {
    let (cx, cy) = (s.x + w / 2.0, s.y + h / 2.0);
    let a = s.rotate.to_radians();
    let (c, sn) = (a.cos(), a.sin());
    let (hw, hh) = (w / 2.0 + pad, h / 2.0 + pad);
    [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)]
        .map(|(x, y)| (cx + x * c - y * sn, cy + x * sn + y * c))
}

/// Whether canvas point (px, py) is in the box (turned), with `pad` px round it.
pub fn in_box(s: &TextSpec, w: f32, h: f32, px: f32, py: f32, pad: f32) -> bool {
    let (cx, cy) = (s.x + w / 2.0, s.y + h / 2.0);
    let a = (-s.rotate).to_radians();
    let (dx, dy) = (px - cx, py - cy);
    let x = dx * a.cos() - dy * a.sin();
    let y = dx * a.sin() + dy * a.cos();
    x.abs() <= w / 2.0 + pad && y.abs() <= h / 2.0 + pad
}

/// A text drawn: straight RGBA `w`×`h` placed at (x, y) on the canvas, and its layout.
#[derive(Debug, Clone, Default)]
pub struct TextPixels {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    pub layout: TextLayout,
}

/// A styled text's glyph: x, y from the box's top, the glyph, its run, its size.
/// (x, y, the glyph, its run, its size, the letter it's of: a char index into the text)
type RichGlyph = (f32, f32, cosmic_text::CacheKey, usize, f32, usize);

/// A shaped line's glyphs (x along it, the glyph, y) and its width and baseline.
type Shaped = (Vec<(f32, cosmic_text::CacheKey, f32)>, f32, f32);

/// A family name from a font file's name, as the current app names one: "My-Hand_Bold.ttf"
/// → "My-Hand Bold".
pub fn family_from_file(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let base = match base.rfind('.') {
        Some(i)
            if base[i + 1..].chars().all(|c| c.is_ascii_alphanumeric()) && i + 1 < base.len() =>
        {
            &base[..i]
        }
        _ => base,
    };
    let mut out = String::new();
    for part in base.split('_').filter(|p| !p.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(part);
    }
    let out: String = out.trim().chars().take(100).collect();
    if out.is_empty() {
        "Imported font".into()
    } else {
        out
    }
}

/// How far below a letter's middle its baseline is, times its size (a line's letters stand
/// on the path with their middle this far above it).
const BASE_BELOW_MID: f32 = 0.33;

/// A line's points with how far along it each is: (x, y, distance from the start).
pub fn baseline_points(pts: &[(f32, f32)]) -> Vec<(f32, f32, f32)> {
    let mut out: Vec<(f32, f32, f32)> = Vec::with_capacity(pts.len());
    for &(x, y) in pts {
        match out.last() {
            Some(&(px, py, d)) => {
                let step = (x - px).hypot(y - py);
                if step > 1e-4 {
                    out.push((x, y, d + step));
                }
            }
            None => out.push((x, y, 0.0)),
        }
    }
    out
}

/// The point `d` along a line ([`baseline_points`]) and its direction there (radians;
/// past either end, carried on straight).
pub fn point_at(line: &[(f32, f32, f32)], d: f32) -> ((f32, f32), f32) {
    if line.len() < 2 {
        return (line.first().map_or((0.0, 0.0), |p| (p.0, p.1)), 0.0);
    }
    let i = line
        .windows(2)
        .position(|w| d <= w[1].2)
        .unwrap_or(line.len() - 2);
    let (a, b) = (line[i], line[i + 1]);
    let seg = (b.2 - a.2).max(1e-6);
    let t = (d - a.2) / seg;
    (
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t),
        (b.1 - a.1).atan2(b.0 - a.0),
    )
}

/// How far a flag warp moves the text at most, times its size per 100.
const FLAG_AMP: f32 = 0.5;
/// How much taller a bulge warp makes the text's middle at most (per 100).
const BULGE_GAIN: f32 = 0.6;

/// A flag's and a bulge's warp across the text: for `u` from its left (0) to its right (1),
/// how far a column moves down (px) and how much it's stretched about the middle.
pub fn warp_at(s: &TextSpec, u: f32) -> (f32, f32) {
    let u = u.clamp(0.0, 1.0);
    let flag = s.flag.clamp(-WARP_MAX, WARP_MAX) / WARP_MAX;
    let bulge = s.bulge.clamp(-WARP_MAX, WARP_MAX) / WARP_MAX;
    let off = -flag * s.size * FLAG_AMP * (std::f32::consts::TAU * u).sin();
    let k = (1.0 + bulge * BULGE_GAIN * (std::f32::consts::PI * u).sin()).max(0.05);
    (off, k)
}

/// A drawn text's picture warped (#403): each column moved up or down and stretched about
/// the line `mid` as [`warp_at`] says, across the text's box (`left`, `width`); kept on a
/// canvas `ch` tall.
fn warp_pixels(
    p: &TextPixels,
    left: f32,
    width: f32,
    mid: f32,
    s: &TextSpec,
    ch: u32,
) -> TextPixels {
    if p.w == 0 || p.h == 0 {
        return p.clone();
    }
    let width = width.max(1.0);
    let kmax = (1.0 + s.bulge.clamp(0.0, WARP_MAX) / WARP_MAX * BULGE_GAIN).max(1.0);
    let amp = s.flag.abs() / WARP_MAX * s.size * FLAG_AMP;
    let top = p.y as f32;
    let bottom = (p.y + p.h as i32) as f32;
    let ny0 = (mid + (top - mid) * kmax - amp).floor().max(0.0) as i32;
    let ny1 = (mid + (bottom - mid) * kmax + amp).ceil().min(ch as f32) as i32;
    if ny1 <= ny0 {
        return p.clone();
    }
    let nh = (ny1 - ny0) as u32;
    let w = p.w;
    // (premultiplied, sampled between rows)
    let get = |x: u32, y: i32| -> [f32; 4] {
        if y < 0 || y >= p.h as i32 {
            return [0.0; 4];
        }
        let i = ((y as u32 * w + x) * 4) as usize;
        let al = p.rgba[i + 3] as f32 / 255.0;
        [
            p.rgba[i] as f32 * al,
            p.rgba[i + 1] as f32 * al,
            p.rgba[i + 2] as f32 * al,
            al,
        ]
    };
    let mut rgba = vec![0u8; (w * nh * 4) as usize];
    for x in 0..w {
        let u = ((p.x + x as i32) as f32 + 0.5 - left) / width;
        let (off, k) = warp_at(s, u);
        for ny in 0..nh {
            // (back from where it lands to where it was drawn)
            let cy = (ny0 + ny as i32) as f32 + 0.5;
            let sy = mid + (cy - off - mid) / k - top - 0.5;
            let y0 = sy.floor();
            let t = sy - y0;
            let (a, b) = (get(x, y0 as i32), get(x, y0 as i32 + 1));
            let c: [f32; 4] = [0, 1, 2, 3].map(|j| a[j] * (1.0 - t) + b[j] * t);
            if c[3] <= 0.0 {
                continue;
            }
            let o = ((ny * w + x) * 4) as usize;
            rgba[o..o + 4].copy_from_slice(&[
                (c[0] / c[3]).round().clamp(0.0, 255.0) as u8,
                (c[1] / c[3]).round().clamp(0.0, 255.0) as u8,
                (c[2] / c[3]).round().clamp(0.0, 255.0) as u8,
                (c[3] * 255.0).round().clamp(0.0, 255.0) as u8,
            ]);
        }
    }
    TextPixels {
        x: p.x,
        y: ny0,
        w,
        h: nh,
        rgba,
        layout: p.layout.clone(),
    }
}

pub struct Typesetter {
    fonts: FontSystem,
    raster: SwashCache,
    /// imported fonts by the name texts use (the file's) → the family the font says
    aliases: std::collections::HashMap<String, String>,
    /// whether the system's fonts are loaded (once, when a text first needs them)
    system: bool,
    /// each letter's opacity (a char index into the text; past the end: whole), for titles
    /// that fade in letter by letter (S23-T18). Set: texts are drawn the rich way, so every
    /// frame of a title is laid out the same.
    pub letter_alpha: Option<Vec<f32>>,
    /// the content packs' fonts (S17-T04): the packs' generation last looked at, the files
    /// loaded, and the names they're offered under
    packs_seen: u64,
    pack_files: std::collections::HashSet<std::path::PathBuf>,
    pub pack_fonts: Vec<String>,
}

impl Default for Typesetter {
    fn default() -> Self {
        Typesetter::new()
    }
}

impl Typesetter {
    pub fn new() -> Typesetter {
        let mut db = cosmic_text::fontdb::Database::new();
        db.load_font_data(INTER.to_vec());
        Typesetter {
            fonts: FontSystem::new_with_locale_and_db("en-GB".into(), db),
            raster: SwashCache::new(),
            aliases: Default::default(),
            system: false,
            letter_alpha: None,
            packs_seen: 0,
            pack_files: Default::default(),
            pack_fonts: Vec::new(),
        }
    }

    /// The fonts in the content packs this person can use, loaded (each file once) and
    /// offered under their names; looked at again when the packs change.
    pub fn add_pack_fonts(&mut self) {
        let generation = crate::packs::generation();
        if self.packs_seen == generation || self.packs_seen == u64::MAX {
            return;
        }
        self.packs_seen = generation;
        let mut names = Vec::new();
        for p in crate::packs::usable(packs::Kind::Fonts) {
            let packs::Items::Fonts(list) = &p.items else {
                continue;
            };
            for it in list {
                let fresh = !self.pack_files.contains(&it.file);
                let ok = !fresh
                    || std::fs::metadata(&it.file).is_ok_and(|m| m.len() <= 16 << 20)
                        && std::fs::read(&it.file).is_ok_and(|b| self.add_font(&it.name, b));
                if ok {
                    self.pack_files.insert(it.file.clone());
                    names.push(it.name.clone());
                }
            }
        }
        self.pack_fonts = names;
    }

    /// With the app's own font only, the system's never loaded (Help's previews: loading
    /// them takes long, every time a preview starts again).
    pub fn own_font_only() -> Typesetter {
        let mut t = Typesetter::new();
        t.system = true;
        // (nor the packs' fonts)
        t.packs_seen = u64::MAX;
        t
    }

    fn system_fonts(&mut self) {
        if !self.system {
            self.system = true;
            // (KRAYUMI_NO_SYSTEM_FONTS: the stand-in only, for checks the same everywhere)
            if std::env::var_os("KRAYUMI_NO_SYSTEM_FONTS").is_none() {
                self.fonts.db_mut().load_system_fonts();
            }
        }
    }

    /// A font file's bytes made usable as `name` (imported, or kept in a project). False if
    /// it isn't a font.
    pub fn add_font(&mut self, name: &str, bytes: Vec<u8>) -> bool {
        let db = self.fonts.db_mut();
        let ids = db.load_font_source(cosmic_text::fontdb::Source::Binary(std::sync::Arc::new(
            bytes,
        )));
        let Some(family) = ids
            .first()
            .and_then(|id| db.face(*id))
            .and_then(|f| f.families.first())
            .map(|(n, _)| n.clone())
        else {
            return false;
        };
        self.aliases.insert(name.to_string(), family);
        true
    }

    /// The file of an installed font a text uses (`family`, its bold and italic face when
    /// there's one), to keep with the project so it opens the same where the font isn't
    /// installed (S23-T18): a name for the file (its hash, its kind) and its bytes. None
    /// for the generic families, an imported font, one that isn't installed, or a file over
    /// 16 MB.
    pub fn font_file(
        &mut self,
        family: &str,
        bold: bool,
        italic: bool,
    ) -> Option<(String, Vec<u8>)> {
        if GENERIC_FONTS.contains(&family) || self.aliases.contains_key(family) {
            return None;
        }
        self.system_fonts();
        let db = self.fonts.db();
        let q = cosmic_text::fontdb::Query {
            families: &[cosmic_text::fontdb::Family::Name(family)],
            weight: if bold {
                cosmic_text::fontdb::Weight::BOLD
            } else {
                cosmic_text::fontdb::Weight::NORMAL
            },
            style: if italic {
                cosmic_text::fontdb::Style::Italic
            } else {
                cosmic_text::fontdb::Style::Normal
            },
            ..Default::default()
        };
        let id = db.query(&q)?;
        let face = db.face(id)?;
        if !face.families.iter().any(|(n, _)| n == family) {
            return None;
        }
        let ext = match &face.source {
            cosmic_text::fontdb::Source::File(p)
            | cosmic_text::fontdb::Source::SharedFile(p, _) => p
                .extension()
                .map(|x| x.to_string_lossy().to_ascii_lowercase())
                .filter(|x| matches!(x.as_str(), "ttf" | "otf" | "ttc"))
                .unwrap_or_else(|| "ttf".into()),
            cosmic_text::fontdb::Source::Binary(_) => return None,
        };
        let bytes = db.with_face_data(id, |data, _| data.to_vec())?;
        if bytes.len() > 16 << 20 {
            return None;
        }
        let hash = blake3::hash(&bytes).to_hex()[..16].to_string();
        Some((format!("{hash}.{ext}"), bytes))
    }

    /// Whether a family is there to draw with (a generic one always is).
    pub fn has_family(&mut self, name: &str) -> bool {
        if GENERIC_FONTS.contains(&name) || self.aliases.contains_key(name) {
            return true;
        }
        self.system_fonts();
        self.fonts
            .db()
            .faces()
            .any(|f| f.families.iter().any(|(n, _)| n == name))
    }

    /// The fonts to offer: the generic ones, the common system fonts installed, `extra`.
    pub fn offered(&mut self, extra: &[String]) -> Vec<String> {
        let mut out: Vec<String> = GENERIC_FONTS.iter().map(|s| s.to_string()).collect();
        for f in SYSTEM_FONTS {
            if self.has_family(f) {
                out.push(f.into());
            }
        }
        for f in extra {
            if !out.contains(f) {
                out.push(f.clone());
            }
        }
        out
    }

    /// One line shaped: its glyphs and its width (no letter spacing) and baseline.
    fn shape(&mut self, s: &TextSpec, text: &str) -> Shaped {
        self.system_fonts();
        let size = s.size.max(1.0);
        let known = GENERIC_FONTS.contains(&s.font.as_str()) || self.has_family(&s.font);
        let real = self.aliases.get(&s.font).cloned();
        let font = real.as_deref().unwrap_or(&s.font);
        let family = match font {
            "serif" => Family::Serif,
            "monospace" => Family::Monospace,
            "cursive" => Family::Cursive,
            f if known && f != "sans-serif" => Family::Name(f),
            _ => Family::SansSerif,
        };
        let mut attrs = Attrs::new().family(family);
        if s.bold {
            attrs = attrs.weight(Weight::BOLD);
        }
        if s.italic {
            attrs = attrs.style(Style::Italic);
        }
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, size));
        buffer.set_size(None, None);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        let mut glyphs = Vec::new();
        let mut width = 0f32;
        let mut base = size * 0.8;
        // (letter spacing: after each letter, as a canvas spaces them)
        let starts: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        for run in buffer.layout_runs() {
            width = width.max(run.line_w);
            base = run.line_y - run.line_top;
            for g in run.glyphs {
                let k = starts.partition_point(|&i| i < g.start) as f32;
                let p = g.physical((k * s.letter_spacing, 0.0), 1.0);
                glyphs.push((p.x as f32, p.cache_key, p.y as f32));
            }
        }
        (glyphs, width, base)
    }

    /// A text with styled runs (or underlined, outlined, justified) laid out by cosmic-text:
    /// each run its own size, colour, font and weight, the lines wrapped and aligned, the
    /// tallest letters setting a line's height. The lines as [`TextLayout`] keeps them, the
    /// glyphs (x, y from the box's top, the glyph, its run) and each line's baseline.
    fn shape_rich(&mut self, s: &TextSpec) -> (TextLayout, Vec<RichGlyph>) {
        self.system_fonts();
        // the text cut where the look changes (run starts, as byte places)
        let chars: Vec<(usize, char)> = s.text.char_indices().collect();
        let byte = |i: usize| chars.get(i).map_or(s.text.len(), |c| c.0);
        let mut cuts: Vec<usize> = vec![0];
        cuts.extend(
            s.runs
                .iter()
                .map(|r| r.from)
                .filter(|&f| f > 0 && f < chars.len()),
        );
        cuts.sort_unstable();
        cuts.dedup();
        let looks: Vec<Look> = cuts.iter().map(|&i| s.look_at(i)).collect();
        let reals: Vec<Option<String>> = looks
            .iter()
            .map(|l| self.aliases.get(&l.font).cloned())
            .collect();
        let fams: Vec<Family<'_>> = looks
            .iter()
            .zip(&reals)
            .map(|(l, r)| {
                // (borrow of `self` only for the lookup)
                let known = GENERIC_FONTS.contains(&l.font.as_str())
                    || r.is_some()
                    || self
                        .fonts
                        .db()
                        .faces()
                        .any(|f| f.families.iter().any(|(n, _)| *n == l.font));
                let f = r.as_deref().unwrap_or(&l.font);
                match f {
                    "serif" => Family::Serif,
                    "monospace" => Family::Monospace,
                    "cursive" => Family::Cursive,
                    f if known && f != "sans-serif" => Family::Name(f),
                    _ => Family::SansSerif,
                }
            })
            .collect();
        let spans: Vec<(&str, Attrs<'_>)> = cuts
            .iter()
            .enumerate()
            .map(|(k, &from)| {
                let to = cuts.get(k + 1).copied().unwrap_or(chars.len());
                let l = &looks[k];
                let mut a = Attrs::new()
                    .family(fams[k])
                    .metrics(Metrics::new(
                        l.size.max(1.0),
                        l.size.max(1.0) * s.line_height,
                    ))
                    .metadata(k);
                if l.bold {
                    a = a.weight(Weight::BOLD);
                }
                if l.italic {
                    a = a.style(Style::Italic);
                }
                (&s.text[byte(from)..byte(to)], a)
            })
            .collect();
        let base = s.size.max(1.0);
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(base, base * s.line_height));
        // (letter spacing widens every line: the wrap allows for it, a letter every half em)
        let per_letter = s.letter_spacing / (base * 0.5).max(1.0);
        buffer.set_size(
            (s.width > 0.0).then(|| (s.width / (1.0 + per_letter.max(-0.9))).max(1.0)),
            None,
        );
        let align = match s.align.as_str() {
            "center" => cosmic_text::Align::Center,
            "right" => cosmic_text::Align::Right,
            "justify" => cosmic_text::Align::Justified,
            _ => cosmic_text::Align::Left,
        };
        buffer.set_rich_text(
            spans,
            &Attrs::new().family(Family::SansSerif),
            Shaping::Advanced,
            Some(align),
        );
        buffer.shape_until_scroll(&mut self.fonts, false);
        let mut lines = Vec::new();
        let mut glyphs = Vec::new();
        let (mut width, mut height) = (0f32, 0f32);
        // (each paragraph's first byte in the whole text: a glyph's letter from its place)
        let mut para_at = vec![0usize];
        for (i, c) in s.text.char_indices() {
            if c == '\n' {
                para_at.push(i + 1);
            }
        }
        let char_of = |line: usize, byte: usize| {
            let b = para_at.get(line).copied().unwrap_or(0) + byte;
            chars.partition_point(|c| c.0 < b)
        };
        for run in buffer.layout_runs() {
            // (the visual line: its glyphs' span of the paragraph)
            let (from, to) = (
                run.glyphs.iter().map(|g| g.start).min().unwrap_or(0),
                run.glyphs.iter().map(|g| g.end).max().unwrap_or(0),
            );
            let text = run.text.get(from..to).unwrap_or("");
            let n = text.chars().count() as f32;
            let spaced = run.line_w + s.letter_spacing * n;
            width = width.max(spaced);
            height = height.max(run.line_top + run.line_height);
            let x0 = run.glyphs.first().map_or(0.0, |g| g.x);
            for (k, g) in run.glyphs.iter().enumerate() {
                // (letter spacing: after each letter of the line)
                let p = g.physical((k as f32 * s.letter_spacing, 0.0), 1.0);
                glyphs.push((
                    p.x as f32,
                    run.line_y + p.y as f32,
                    p.cache_key,
                    g.metadata,
                    g.font_size,
                    char_of(run.line_i, g.start),
                ));
            }
            lines.push(TextLine {
                text: text.to_string(),
                x: x0,
                y: run.line_top,
                width: spaced,
            });
        }
        let width = if s.width > 0.0 { s.width } else { width };
        (
            TextLayout {
                lines,
                width,
                height,
            },
            glyphs,
        )
    }

    /// [`Typesetter::render`] for a text with styled runs: each letter in its run's colour,
    /// underlines, an outline under the letters.
    fn render_rich(&mut self, s: &TextSpec, cw: u32, ch: u32) -> TextPixels {
        let (layout, glyphs) = self.shape_rich(s);
        let biggest = s.runs.iter().filter_map(|r| r.size).fold(s.size, f32::max);
        let corners = box_corners(s, layout.width, layout.height, biggest * 0.6 + s.outline);
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (x, y) in corners {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let x = x0.floor().max(0.0) as i32;
        let y = y0.floor().max(0.0) as i32;
        let w = (x1.ceil().min(cw as f32) as i32 - x).max(0);
        let h = (y1.ceil().min(ch as f32) as i32 - y).max(0);
        let none = TextPixels {
            layout: layout.clone(),
            ..Default::default()
        };
        if w <= 0 || h <= 0 || s.text.trim().is_empty() {
            return none;
        }
        let m = (biggest * 0.6 + s.outline).ceil();
        let (uw, uh) = (
            (layout.width + 2.0 * m).ceil() as usize,
            (layout.height + 2.0 * m).ceil() as usize,
        );
        // (a cap tied to the canvas: a huge text never builds a buffer past it)
        let room = (cw as usize + 4 * m as usize) * (ch as usize + 4 * m as usize) * 4;
        if uw * uh > (16usize << 20).min(room.max(1 << 16)) {
            return none;
        }
        // each run's colour (straight, 0–1)
        let chars: Vec<(usize, char)> = s.text.char_indices().collect();
        let mut cuts: Vec<usize> = vec![0];
        cuts.extend(
            s.runs
                .iter()
                .map(|r| r.from)
                .filter(|&f| f > 0 && f < chars.len()),
        );
        cuts.sort_unstable();
        cuts.dedup();
        let looks: Vec<Look> = cuts.iter().map(|&i| s.look_at(i)).collect();
        let hex = |c: &str| {
            let n = u32::from_str_radix(c.trim_start_matches('#'), 16).unwrap_or(0);
            [
                (n >> 16) as f32 / 255.0,
                ((n >> 8) & 255) as f32 / 255.0,
                (n & 255) as f32 / 255.0,
            ]
        };
        // upright, premultiplied: the letters, and their coverage (for the outline)
        let mut px = vec![[0f32; 4]; uw * uh];
        let mut cov = vec![0f32; uw * uh];
        let put =
            |px: &mut Vec<[f32; 4]>, cov: &mut Vec<f32>, xx: i32, yy: i32, a: f32, c: [f32; 3]| {
                if xx < 0 || yy < 0 || xx >= uw as i32 || yy >= uh as i32 || a <= 0.0 {
                    return;
                }
                let i = yy as usize * uw + xx as usize;
                let d = &mut px[i];
                for k in 0..3 {
                    d[k] = c[k] * a + d[k] * (1.0 - a);
                }
                d[3] = a + d[3] * (1.0 - a);
                cov[i] = cov[i].max(a);
            };
        for (gi, &(gx, gy, key, run, size, letter)) in glyphs.iter().enumerate() {
            let l = &looks[run.min(looks.len() - 1)];
            let c = hex(&l.color);
            // (titles that animate, S23-T18: each letter as faded in as it is)
            let fade = self.letter_alpha.as_ref().map_or(1.0, |v| {
                v.get(letter).copied().unwrap_or(1.0).clamp(0.0, 1.0)
            });
            if fade <= 0.0 {
                continue;
            }
            if let Some(img) = self.raster.get_image_uncached(&mut self.fonts, key) {
                let (gw, gh) = (img.placement.width as usize, img.placement.height as usize);
                let data: Vec<u8> = match img.content {
                    SwashContent::Mask => img.data.clone(),
                    SwashContent::Color => img.data.chunks(4).map(|c| c[3]).collect(),
                    SwashContent::SubpixelMask => Vec::new(),
                };
                if !data.is_empty() {
                    let ox = (m + gx).round() as i32 + img.placement.left;
                    let oy = (m + gy).round() as i32 - img.placement.top;
                    for yy in 0..gh {
                        for xx in 0..gw {
                            let a = data[yy * gw + xx] as f32 / 255.0 * fade;
                            put(&mut px, &mut cov, ox + xx as i32, oy + yy as i32, a, c);
                        }
                    }
                }
            }
            // its underline: under the letter, a fifteenth of its size thick
            if l.underline {
                let adv = glyphs
                    .get(gi + 1)
                    .filter(|o| o.1 == gy && o.0 > gx)
                    .map_or(size * 0.55, |o| o.0 - gx);
                let t = (size / 15.0).max(1.0);
                let uy = (m + gy + size * 0.12).round() as i32;
                for yy in 0..t.ceil() as i32 {
                    for xx in 0..adv.ceil() as i32 {
                        put(
                            &mut px,
                            &mut cov,
                            (m + gx).round() as i32 + xx,
                            uy + yy,
                            fade,
                            c,
                        );
                    }
                }
            }
        }
        // the outline: the letters' coverage spread by its width, under them
        if s.outline > 0.0 {
            let r = s.outline.ceil() as i32;
            let oc = hex(s.outline_color.as_deref().unwrap_or("#ffffff"));
            let mut spread = vec![0f32; uw * uh];
            // the disc once: its offsets and their edge softness
            let mut disc = Vec::new();
            for dy in -r..=r {
                for dx in -r..=r {
                    let d = ((dx * dx + dy * dy) as f32).sqrt();
                    let f = (s.outline + 0.5 - d).clamp(0.0, 1.0);
                    if f > 0.0 {
                        disc.push((dx, dy, f));
                    }
                }
            }
            // stamped from the letters' edge pixels only: the inside is under the letters
            let at = |x: i32, y: i32| {
                if x < 0 || y < 0 || x >= uw as i32 || y >= uh as i32 {
                    0.0
                } else {
                    cov[y as usize * uw + x as usize]
                }
            };
            for yy in 0..uh as i32 {
                for xx in 0..uw as i32 {
                    let c = at(xx, yy);
                    if c <= 0.0 {
                        continue;
                    }
                    let inner = c >= 1.0
                        && at(xx - 1, yy) >= 1.0
                        && at(xx + 1, yy) >= 1.0
                        && at(xx, yy - 1) >= 1.0
                        && at(xx, yy + 1) >= 1.0;
                    if inner {
                        spread[yy as usize * uw + xx as usize] = 1.0;
                        continue;
                    }
                    for &(dx, dy, f) in &disc {
                        let (sx, sy) = (xx + dx, yy + dy);
                        if sx < 0 || sy < 0 || sx >= uw as i32 || sy >= uh as i32 {
                            continue;
                        }
                        let o = &mut spread[sy as usize * uw + sx as usize];
                        *o = o.max(c * f);
                    }
                }
            }
            for (i, d) in px.iter_mut().enumerate() {
                let a = spread[i];
                // (the outline under: the letters over it)
                let under = [oc[0] * a, oc[1] * a, oc[2] * a, a];
                for k in 0..4 {
                    d[k] += under[k] * (1.0 - d[3]);
                }
            }
        }
        // placed on the canvas, turned about the box's centre (sampled back)
        let (cx, cy) = (s.x + layout.width / 2.0, s.y + layout.height / 2.0);
        let a = s.rotate.to_radians();
        let (ca, sa) = (a.cos(), a.sin());
        let get = |x: i32, y: i32| -> [f32; 4] {
            if x < 0 || y < 0 || x >= uw as i32 || y >= uh as i32 {
                [0.0; 4]
            } else {
                px[y as usize * uw + x as usize]
            }
        };
        let (w, h) = (w as u32, h as u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for py in 0..h {
            for pxx in 0..w {
                let dx = x as f32 + pxx as f32 + 0.5 - cx;
                let dy = y as f32 + py as f32 + 0.5 - cy;
                let ux = dx * ca + dy * sa + layout.width / 2.0 + m;
                let uy = -dx * sa + dy * ca + layout.height / 2.0 + m;
                let v = if a == 0.0 {
                    get(ux.floor() as i32, uy.floor() as i32)
                } else {
                    let (fx, fy) = (ux - 0.5, uy - 0.5);
                    let (ix, iy) = (fx.floor() as i32, fy.floor() as i32);
                    let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
                    let mix = |p: [f32; 4], q: [f32; 4], t: f32| {
                        [0, 1, 2, 3].map(|k| p[k] * (1.0 - t) + q[k] * t)
                    };
                    mix(
                        mix(get(ix, iy), get(ix + 1, iy), tx),
                        mix(get(ix, iy + 1), get(ix + 1, iy + 1), tx),
                        ty,
                    )
                };
                if v[3] > 0.0 {
                    let i = ((py * w + pxx) * 4) as usize;
                    let al = v[3].clamp(0.0, 1.0);
                    rgba[i..i + 4].copy_from_slice(&[
                        (v[0] / al * 255.0).round().clamp(0.0, 255.0) as u8,
                        (v[1] / al * 255.0).round().clamp(0.0, 255.0) as u8,
                        (v[2] / al * 255.0).round().clamp(0.0, 255.0) as u8,
                        (al * 255.0).round() as u8,
                    ]);
                }
            }
        }
        TextPixels {
            x,
            y,
            w,
            h,
            rgba,
            layout,
        }
    }

    /// A piece of a vertical text as its own horizontal text: its letters' look, at the
    /// top left of its own small canvas (a margin round it).
    fn piece(s: &TextSpec, unit: &super::vertical::Unit, letter: usize, pad: f32) -> TextSpec {
        use super::vertical::Unit;
        let l = s.look_at(letter);
        let mut size = l.size;
        let text = match unit {
            Unit::Sideways(t) => t.clone(),
            u => u.text().to_string(),
        };
        if matches!(unit, Unit::Across(_)) {
            // (narrow digits: the run fits across one em)
            size *= match text.chars().count() {
                1 => 1.0,
                2 => 0.9,
                _ => 0.7,
            };
        }
        TextSpec {
            text,
            font: l.font,
            size,
            color: l.color,
            bold: l.bold,
            italic: l.italic,
            align: "left".into(),
            line_height: 1.0,
            letter_spacing: if matches!(unit, Unit::Sideways(_)) {
                s.letter_spacing
            } else {
                0.0
            },
            x: pad,
            y: pad,
            width: 0.0,
            rotate: 0.0,
            runs: Vec::new(),
            underline: false,
            outline: s.outline,
            outline_color: s.outline_color.clone(),
            vertical: false,
            arc: 0.0,
            path: Vec::new(),
            flag: 0.0,
            bulge: 0.0,
        }
    }

    /// The line a text on a path or an arc stands on (canvas px, from its start): its path,
    /// or for an arc a circle's arc as long as the line is wide, its top (or bottom) at the
    /// box's middle.
    pub fn baseline_of(&mut self, s: &TextSpec) -> Vec<(f32, f32)> {
        if s.path.len() >= 2 {
            return s.path.iter().map(|p| (p[0], p[1])).collect();
        }
        let flat = TextSpec {
            arc: 0.0,
            path: Vec::new(),
            ..s.clone()
        };
        let lay = self.layout(&flat);
        let len = lay.width.max(1.0);
        let (cx, cy) = (
            s.x + lay.width / 2.0,
            s.y + lay.height / 2.0 + s.size * BASE_BELOW_MID,
        );
        let theta = s.arc.clamp(-ARC_MAX, ARC_MAX).to_radians();
        if theta.abs() < 1e-3 {
            return vec![(cx - len / 2.0, cy), (cx + len / 2.0, cy)];
        }
        let r = len / theta.abs();
        let n = 96;
        (0..=n)
            .map(|i| {
                let u = -theta.abs() / 2.0 + theta.abs() * i as f32 / n as f32;
                (cx + r * u.sin(), cy + theta.signum() * r * (1.0 - u.cos()))
            })
            .collect()
    }

    /// [`Typesetter::render`] for a text on a path or warped into an arc: each letter drawn
    /// upright, then stood on the line where its middle falls, turned with it.
    fn render_on_path(&mut self, s: &TextSpec, cw: u32, ch: u32) -> TextPixels {
        let flat = TextSpec {
            arc: 0.0,
            path: Vec::new(),
            ..s.clone()
        };
        let layout = self.layout(&flat);
        let none = TextPixels {
            layout: layout.clone(),
            ..Default::default()
        };
        let line = baseline_points(&self.baseline_of(s));
        let total_len = line.last().map_or(0.0, |p| p.2);
        if s.text.trim().is_empty() || line.len() < 2 {
            return none;
        }
        // each letter: its own little upright text, and how far along it goes
        let pad = (s.size * 0.6 + s.outline).ceil();
        let mut pieces: Vec<(TextPixels, f32, f32, usize)> = Vec::new();
        let mut at = 0.0f32;
        let chars: Vec<char> = s
            .text
            .chars()
            .map(|c| if c == '\n' { ' ' } else { c })
            .collect();
        let mut placed: Vec<(usize, f32, f32)> = Vec::new();
        for (i, c) in chars.iter().enumerate() {
            let l = s.look_at(i);
            let spec = TextSpec {
                text: c.to_string(),
                font: l.font,
                size: l.size,
                color: l.color,
                bold: l.bold,
                italic: l.italic,
                underline: l.underline,
                align: "left".into(),
                line_height: 1.0,
                letter_spacing: 0.0,
                x: pad,
                y: pad,
                width: 0.0,
                rotate: 0.0,
                runs: Vec::new(),
                outline: s.outline,
                outline_color: s.outline_color.clone(),
                vertical: false,
                arc: 0.0,
                path: Vec::new(),
                flag: 0.0,
                bulge: 0.0,
            };
            let adv = self.measure(&spec, &spec.text) + s.letter_spacing;
            placed.push((i, at + adv / 2.0, l.size));
            at += adv;
            if c.is_whitespace() {
                continue;
            }
            let lay = self.layout(&spec);
            let (sw, sh) = (
                (lay.width + 2.0 * pad).ceil() as u32 + 1,
                (lay.height + 2.0 * pad).ceil() as u32 + 1,
            );
            let pic = self.render(&spec, sw, sh);
            if pic.w == 0 || pic.h == 0 {
                continue;
            }
            // (the letter's box's middle, in its picture)
            let (mx, my) = (
                pad + lay.width / 2.0 - pic.x as f32,
                pad + lay.height / 2.0 - pic.y as f32,
            );
            pieces.push((pic, mx, my, i));
        }
        // where the line starts the letters: by the text's alignment along it
        let start = match s.align.as_str() {
            "center" => (total_len - at) / 2.0,
            "right" => total_len - at,
            _ => 0.0,
        };
        // each letter's middle on the canvas and its turn
        let mut stood: Vec<(usize, (f32, f32), f32)> = Vec::new();
        for (pi, piece) in pieces.iter().enumerate() {
            let Some(&(_, mid, size)) = placed.iter().find(|p| p.0 == piece.3) else {
                continue;
            };
            let ((px, py), a) = point_at(&line, start + mid);
            // (stood on the line: its middle above it, as a line's letters sit on their
            // baseline)
            let up = (a.sin(), -a.cos());
            let lift = size * BASE_BELOW_MID;
            stood.push((pi, (px + up.0 * lift, py + up.1 * lift), a));
        }
        // the box round them all
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for &(pi, (cx, cy), _) in &stood {
            let (pic, _, _, _) = &pieces[pi];
            let r = ((pic.w * pic.w + pic.h * pic.h) as f32).sqrt();
            (x0, y0, x1, y1) = (
                x0.min(cx - r),
                y0.min(cy - r),
                x1.max(cx + r),
                y1.max(cy + r),
            );
        }
        let x = x0.floor().max(0.0) as i32;
        let y = y0.floor().max(0.0) as i32;
        let w = (x1.ceil().min(cw as f32) as i32 - x).max(0);
        let h = (y1.ceil().min(ch as f32) as i32 - y).max(0);
        if w <= 0 || h <= 0 || (w as usize) * (h as usize) > 64 << 20 {
            return none;
        }
        let (w, h) = (w as u32, h as u32);
        // premultiplied, each letter over the ones before (sampled back through its turn)
        let mut px = vec![[0f32; 4]; (w * h) as usize];
        for &(pi, (cx, cy), a) in &stood {
            let (pic, mx, my, _) = &pieces[pi];
            let (ca, sa) = (a.cos(), a.sin());
            let r = ((pic.w * pic.w + pic.h * pic.h) as f32).sqrt();
            let get = |xx: i32, yy: i32| -> [f32; 4] {
                if xx < 0 || yy < 0 || xx >= pic.w as i32 || yy >= pic.h as i32 {
                    return [0.0; 4];
                }
                let i = ((yy as u32 * pic.w + xx as u32) * 4) as usize;
                let al = pic.rgba[i + 3] as f32 / 255.0;
                [
                    pic.rgba[i] as f32 / 255.0 * al,
                    pic.rgba[i + 1] as f32 / 255.0 * al,
                    pic.rgba[i + 2] as f32 / 255.0 * al,
                    al,
                ]
            };
            let (bx0, by0) = (
                ((cx - r).floor() as i32).max(x),
                ((cy - r).floor() as i32).max(y),
            );
            let (bx1, by1) = (
                ((cx + r).ceil() as i32).min(x + w as i32),
                ((cy + r).ceil() as i32).min(y + h as i32),
            );
            for qy in by0..by1 {
                for qx in bx0..bx1 {
                    let (dx, dy) = (qx as f32 + 0.5 - cx, qy as f32 + 0.5 - cy);
                    // (into the letter's own picture: turned back)
                    let u = dx * ca + dy * sa + mx - 0.5;
                    let v = -dx * sa + dy * ca + my - 0.5;
                    let (ix, iy) = (u.floor() as i32, v.floor() as i32);
                    let (tx, ty) = (u - u.floor(), v - v.floor());
                    let mix = |p: [f32; 4], q: [f32; 4], t: f32| {
                        [0, 1, 2, 3].map(|k| p[k] * (1.0 - t) + q[k] * t)
                    };
                    let c = mix(
                        mix(get(ix, iy), get(ix + 1, iy), tx),
                        mix(get(ix, iy + 1), get(ix + 1, iy + 1), tx),
                        ty,
                    );
                    if c[3] <= 0.0 {
                        continue;
                    }
                    let d = &mut px[((qy - y) as u32 * w + (qx - x) as u32) as usize];
                    let keep = 1.0 - c[3];
                    for (dk, ck) in d.iter_mut().zip(c) {
                        *dk = ck + *dk * keep;
                    }
                }
            }
        }
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for (i, v) in px.iter().enumerate() {
            let al = v[3].clamp(0.0, 1.0);
            if al <= 0.0 {
                continue;
            }
            rgba[i * 4..i * 4 + 4].copy_from_slice(&[
                (v[0] / al * 255.0).round().clamp(0.0, 255.0) as u8,
                (v[1] / al * 255.0).round().clamp(0.0, 255.0) as u8,
                (v[2] / al * 255.0).round().clamp(0.0, 255.0) as u8,
                (al * 255.0).round() as u8,
            ]);
        }
        TextPixels {
            x,
            y,
            w,
            h,
            rgba,
            layout,
        }
    }

    /// A vertical text's layout: its columns (right to left, as lines), the box, and each
    /// piece placed.
    pub fn vertical(&mut self, s: &TextSpec) -> (TextLayout, Vec<super::vertical::Placed>) {
        use super::vertical::{Unit, place};
        let size = s.size.max(1.0);
        let mut extent = |u: &Unit, letter: usize| -> f32 {
            match u {
                Unit::Sideways(t) if t.trim().is_empty() => size * 0.5,
                Unit::Sideways(_) => {
                    let p = Self::piece(s, u, letter, 0.0);
                    let txt = p.text.clone();
                    self.measure(&p, &txt) + s.letter_spacing * txt.chars().count() as f32
                }
                _ => s.look_at(letter).size.max(1.0),
            }
        };
        let (placed, width, height) = place(
            &s.text,
            size,
            s.line_height,
            s.letter_spacing.max(-size * 0.5),
            s.width,
            &mut extent,
        );
        let pitch = size * s.line_height.max(0.5);
        let cols = (width / pitch).round() as usize;
        let lines = (0..cols)
            .map(|c| TextLine {
                text: placed
                    .iter()
                    .filter(|p| p.col == c)
                    .map(|p| p.unit.text())
                    .collect(),
                x: width - (c as f32 + 1.0) * pitch,
                y: 0.0,
                width: pitch,
            })
            .collect();
        (
            TextLayout {
                lines,
                width,
                height,
            },
            placed,
        )
    }

    /// [`Typesetter::render`] for a vertical text: each piece drawn as a little horizontal
    /// text (upright, turned or across), put in its column, then the box placed and turned.
    fn render_vertical(&mut self, s: &TextSpec, cw: u32, ch: u32) -> TextPixels {
        use super::vertical::Unit;
        let (layout, placed) = self.vertical(s);
        let none = TextPixels {
            layout: layout.clone(),
            ..Default::default()
        };
        if s.text.trim().is_empty() {
            return none;
        }
        let m = (s.size * 0.6 + s.outline).ceil();
        let (uw, uh) = (
            (layout.width + 2.0 * m).ceil() as usize,
            (layout.height + 2.0 * m).ceil() as usize,
        );
        if uw * uh > 16 << 20 {
            return none;
        }
        // upright, premultiplied
        let mut px = vec![[0f32; 4]; uw * uh];
        for p in &placed {
            if p.unit.text().trim().is_empty() {
                continue;
            }
            let pad = (s.size * 0.6 + s.outline).ceil();
            let spec = Self::piece(s, &p.unit, p.letter, pad);
            let lay = self.layout(&spec);
            let (bw, bh) = (lay.width, lay.height);
            let small_w = (bw + 2.0 * pad).ceil() as u32 + 1;
            let small_h = (bh + 2.0 * pad).ceil() as u32 + 1;
            let pic = self.render(&spec, small_w, small_h);
            if pic.w == 0 || pic.h == 0 {
                continue;
            }
            // (the piece's box's top left, in its picture)
            let (ox, oy) = (pad - pic.x as f32, pad - pic.y as f32);
            let turn = matches!(p.unit, Unit::Sideways(_) | Unit::Turned(_));
            // where the piece's box goes, upright in the column
            let (bx, by) = if turn {
                (m + p.cx - bh / 2.0, m + p.y + (p.len - bw).max(0.0) / 2.0)
            } else if matches!(p.unit, Unit::Corner(_)) {
                // (、。 sit low left across, so high right down)
                (
                    m + p.cx - bw / 2.0 + p.len * 0.55,
                    m + p.y + (p.len - bh) / 2.0 - p.len * 0.55,
                )
            } else {
                (m + p.cx - bw / 2.0, m + p.y + (p.len - bh) / 2.0)
            };
            for yy in 0..pic.h as i32 {
                for xx in 0..pic.w as i32 {
                    let i = ((yy as u32 * pic.w + xx as u32) * 4) as usize;
                    let a = pic.rgba[i + 3] as f32 / 255.0;
                    if a <= 0.0 {
                        continue;
                    }
                    // the pixel in the piece's box, then turned a quarter clockwise
                    let (u, v) = (xx as f32 - ox, yy as f32 - oy);
                    let (dx, dy) = if turn { (bh - 1.0 - v, u) } else { (u, v) };
                    let (tx, ty) = ((bx + dx).round() as i32, (by + dy).round() as i32);
                    if tx < 0 || ty < 0 || tx >= uw as i32 || ty >= uh as i32 {
                        continue;
                    }
                    let d = &mut px[ty as usize * uw + tx as usize];
                    for k in 0..3 {
                        d[k] = pic.rgba[i + k] as f32 / 255.0 * a + d[k] * (1.0 - a);
                    }
                    d[3] = a + d[3] * (1.0 - a);
                }
            }
        }
        // placed on the canvas, turned about the box's centre (sampled back)
        let corners = box_corners(s, layout.width, layout.height, m);
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (x, y) in corners {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let x = x0.floor().max(0.0) as i32;
        let y = y0.floor().max(0.0) as i32;
        let w = (x1.ceil().min(cw as f32) as i32 - x).max(0);
        let h = (y1.ceil().min(ch as f32) as i32 - y).max(0);
        if w <= 0 || h <= 0 {
            return none;
        }
        let (cx, cy) = (s.x + layout.width / 2.0, s.y + layout.height / 2.0);
        let a = s.rotate.to_radians();
        let (ca, sa) = (a.cos(), a.sin());
        let get = |x: i32, y: i32| -> [f32; 4] {
            if x < 0 || y < 0 || x >= uw as i32 || y >= uh as i32 {
                [0.0; 4]
            } else {
                px[y as usize * uw + x as usize]
            }
        };
        let (w, h) = (w as u32, h as u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for py in 0..h {
            for pxx in 0..w {
                let dx = x as f32 + pxx as f32 + 0.5 - cx;
                let dy = y as f32 + py as f32 + 0.5 - cy;
                let ux = dx * ca + dy * sa + layout.width / 2.0 + m;
                let uy = -dx * sa + dy * ca + layout.height / 2.0 + m;
                let v = if a == 0.0 {
                    get(ux.floor() as i32, uy.floor() as i32)
                } else {
                    let (fx, fy) = (ux - 0.5, uy - 0.5);
                    let (ix, iy) = (fx.floor() as i32, fy.floor() as i32);
                    let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
                    let mix = |p: [f32; 4], q: [f32; 4], t: f32| {
                        [0, 1, 2, 3].map(|k| p[k] * (1.0 - t) + q[k] * t)
                    };
                    mix(
                        mix(get(ix, iy), get(ix + 1, iy), tx),
                        mix(get(ix, iy + 1), get(ix + 1, iy + 1), tx),
                        ty,
                    )
                };
                if v[3] > 0.0 {
                    let i = ((py * w + pxx) * 4) as usize;
                    let al = v[3].clamp(0.0, 1.0);
                    rgba[i..i + 4].copy_from_slice(&[
                        (v[0] / al * 255.0).round().clamp(0.0, 255.0) as u8,
                        (v[1] / al * 255.0).round().clamp(0.0, 255.0) as u8,
                        (v[2] / al * 255.0).round().clamp(0.0, 255.0) as u8,
                        (al * 255.0).round() as u8,
                    ]);
                }
            }
        }
        TextPixels {
            x,
            y,
            w,
            h,
            rgba,
            layout,
        }
    }

    /// A string's width (no letter spacing).
    pub fn measure(&mut self, s: &TextSpec, text: &str) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        self.shape(s, text).1
    }

    /// The text's lines and box.
    pub fn layout(&mut self, s: &TextSpec) -> TextLayout {
        if s.vertical {
            return self.vertical(s).0;
        }
        if s.rich() {
            return self.shape_rich(s).0;
        }
        let sp = s.clone();
        layout_text(s, &mut |t| self.measure(&sp, t))
    }

    /// Draw a text for a `cw`×`ch` canvas (the current app's `renderText`): nothing (w 0)
    /// when none of it lands there.
    pub fn render(&mut self, s: &TextSpec, cw: u32, ch: u32) -> TextPixels {
        if s.vertical {
            return self.render_vertical(s, cw, ch);
        }
        if s.path.len() >= 2 || s.arc.abs() >= 0.5 {
            return self.render_on_path(s, cw, ch);
        }
        if s.flag.abs() >= 0.5 || s.bulge.abs() >= 0.5 {
            let flat = TextSpec {
                flag: 0.0,
                bulge: 0.0,
                ..s.clone()
            };
            let pic = self.render(&flat, cw, ch);
            let mid = s.y + pic.layout.height / 2.0;
            return warp_pixels(&pic, s.x, pic.layout.width, mid, s, ch);
        }
        if s.rich() || self.letter_alpha.is_some() {
            return self.render_rich(s, cw, ch);
        }
        let layout = self.layout(s);
        let corners = box_corners(s, layout.width, layout.height, s.size * 0.6);
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (x, y) in corners {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let x = x0.floor().max(0.0) as i32;
        let y = y0.floor().max(0.0) as i32;
        let w = (x1.ceil().min(cw as f32) as i32 - x).max(0);
        let h = (y1.ceil().min(ch as f32) as i32 - y).max(0);
        let none = TextPixels {
            layout: layout.clone(),
            ..Default::default()
        };
        if w <= 0 || h <= 0 || s.text.trim().is_empty() {
            return none;
        }
        // upright first: the box and a margin (letters reach past their lines)
        let m = (s.size * 0.6).ceil();
        let (uw, uh) = (
            (layout.width + 2.0 * m).ceil() as usize,
            (layout.height + 2.0 * m).ceil() as usize,
        );
        if uw * uh > 64 << 20 {
            return none;
        }
        let mut cov = vec![0u8; uw * uh];
        let step = s.size * s.line_height;
        for line in &layout.lines {
            if line.text.is_empty() {
                continue;
            }
            let (glyphs, _, base) = self.shape(s, &line.text);
            // (the em box's middle on the line's middle, as a canvas's "middle" baseline)
            let mid = line.y + step / 2.0;
            let baseline = mid - s.size / 2.0 + base;
            for (gx, key, gy) in glyphs {
                let Some(img) = self.raster.get_image_uncached(&mut self.fonts, key) else {
                    continue;
                };
                let (gw, gh) = (img.placement.width as usize, img.placement.height as usize);
                let data: Vec<u8> = match img.content {
                    SwashContent::Mask => img.data.clone(),
                    SwashContent::Color => img.data.chunks(4).map(|c| c[3]).collect(),
                    SwashContent::SubpixelMask => continue,
                };
                let ox = (m + line.x + gx).round() as i32 + img.placement.left;
                let oy = (m + baseline + gy).round() as i32 - img.placement.top;
                for yy in 0..gh {
                    for xx in 0..gw {
                        let (px, py) = (ox + xx as i32, oy + yy as i32);
                        if px < 0 || py < 0 || px >= uw as i32 || py >= uh as i32 {
                            continue;
                        }
                        let c = &mut cov[py as usize * uw + px as usize];
                        *c = (*c).max(data[yy * gw + xx]);
                    }
                }
            }
        }
        // placed on the canvas, turned about the box's centre (sampled back, smoothed)
        let rgb = u32::from_str_radix(s.color.trim_start_matches('#'), 16).unwrap_or(0);
        let [r, g, b] = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
        let (cx, cy) = (s.x + layout.width / 2.0, s.y + layout.height / 2.0);
        let a = s.rotate.to_radians();
        let (ca, sa) = (a.cos(), a.sin());
        let get = |x: i32, y: i32| -> f32 {
            if x < 0 || y < 0 || x >= uw as i32 || y >= uh as i32 {
                0.0
            } else {
                cov[y as usize * uw + x as usize] as f32
            }
        };
        let smooth = |ux: f32, uy: f32| -> f32 {
            let (fx, fy) = (ux - 0.5, uy - 0.5);
            let (ix, iy) = (fx.floor(), fy.floor());
            let (tx, ty) = (fx - ix, fy - iy);
            let (ix, iy) = (ix as i32, iy as i32);
            let top = get(ix, iy) * (1.0 - tx) + get(ix + 1, iy) * tx;
            let bot = get(ix, iy + 1) * (1.0 - tx) + get(ix + 1, iy + 1) * tx;
            top * (1.0 - ty) + bot * ty
        };
        let (w, h) = (w as u32, h as u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for py in 0..h {
            for px in 0..w {
                // canvas pixel centre → upright box (turned back)
                let dx = x as f32 + px as f32 + 0.5 - cx;
                let dy = y as f32 + py as f32 + 0.5 - cy;
                let ux = dx * ca + dy * sa + layout.width / 2.0 + m;
                let uy = -dx * sa + dy * ca + layout.height / 2.0 + m;
                let v = if a == 0.0 {
                    get(ux.floor() as i32, uy.floor() as i32)
                } else {
                    smooth(ux, uy)
                };
                if v > 0.0 {
                    let i = ((py * w + px) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&[r, g, b, v.round().clamp(0.0, 255.0) as u8]);
                }
            }
        }
        TextPixels {
            x,
            y,
            w,
            h,
            rgba,
            layout,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(text: &str) -> TextSpec {
        TextSpec {
            text: text.into(),
            x: 10.0,
            y: 10.0,
            size: 24.0,
            ..Default::default()
        }
    }

    #[test]
    fn lays_out_as_the_current_app() {
        // (text.test.ts) a measure of 10 px a letter
        let mut m = |t: &str| t.chars().count() as f32 * 10.0;
        let s = TextSpec {
            text: "one two three".into(),
            width: 75.0,
            size: 10.0,
            line_height: 1.5,
            ..Default::default()
        };
        let l = layout_text(&s, &mut m);
        let rows: Vec<&str> = l.lines.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(rows, ["one two", "three"]);
        assert_eq!((l.width, l.height), (75.0, 30.0));
        // a word too long is cut
        let s = TextSpec {
            text: "abcdefghij".into(),
            width: 35.0,
            ..s
        };
        let rows: Vec<String> = layout_text(&s, &mut m)
            .lines
            .into_iter()
            .map(|x| x.text)
            .collect();
        assert_eq!(rows, ["abc", "def", "ghi", "j"]);
        // aligned, no wrap
        let s = TextSpec {
            text: "ab\nabcd".into(),
            width: 0.0,
            align: "right".into(),
            ..s
        };
        let l = layout_text(&s, &mut m);
        assert_eq!((l.width, l.lines[0].x, l.lines[1].x), (40.0, 20.0, 0.0));
        // letter spacing counts per letter
        let s = TextSpec {
            letter_spacing: 2.0,
            align: "left".into(),
            ..s
        };
        assert_eq!(layout_text(&s, &mut m).width, 48.0);
    }

    #[test]
    fn parses_and_keeps_in_bounds() {
        let s = parse_text(
            r##"{"text":"hi","size":5000,"color":"#abcdef","align":"center","bold":true,"lineHeight":9}"##,
        )
        .unwrap();
        assert_eq!(
            (
                s.size,
                s.color.as_str(),
                s.align.as_str(),
                s.bold,
                s.line_height
            ),
            (1000.0, "#abcdef", "center", true, 4.0)
        );
        assert_eq!(parse_text("[1]"), None);
        assert_eq!(parse_text(&text_json(&s)).unwrap(), s);
        assert!(text_json(&s).contains("\"lineHeight\""));
    }

    #[test]
    fn text_styles_are_saved_and_given_to_texts() {
        let a = TextSpec {
            font: "Georgia".into(),
            size: 48.0,
            bold: true,
            align: "center".into(),
            line_height: 1.6,
            color: "#e8492f".into(),
            ..spec("Title")
        };
        let ch = SavedStyle::of(&a, false, &[]);
        assert_eq!(ch.name, "Georgia 48 bold");
        let para = SavedStyle::of(&a, true, &[]);
        assert_eq!(para.name, "¶ Georgia 48 bold centre");
        // a second with the same look gets its own name
        assert_eq!(
            SavedStyle::of(&a, false, std::slice::from_ref(&ch)).name,
            "Georgia 48 bold 2"
        );
        // kept in Settings as JSON and back
        let back: SavedStyle =
            serde_json::from_str(&serde_json::to_string(&para).unwrap()).unwrap();
        assert_eq!(back, para);
        // a character style leaves how the lines sit alone
        let mut b = spec("Body text");
        b.runs.push(TextRun {
            from: 2,
            size: Some(10.0),
            ..Default::default()
        });
        ch.apply_whole(&mut b);
        assert_eq!((b.font.as_str(), b.size, b.bold), ("Georgia", 48.0, true));
        assert_eq!((b.align.as_str(), b.line_height), ("left", 1.2));
        assert!(b.runs.is_empty());
        // a paragraph style sets them too
        para.apply_whole(&mut b);
        assert_eq!((b.align.as_str(), b.line_height), ("center", 1.6));
        // from here on: a run at the end with the style's look
        let mut c = spec("Hi");
        ch.apply_from_end(&mut c);
        let r = c.runs.last().unwrap();
        assert_eq!((r.from, r.size, r.bold), (2, Some(48.0), Some(true)));
        assert_eq!(c.size, 24.0);
    }

    #[test]
    fn flag_and_bulge_warp_the_text() {
        let mut t = Typesetter::new();
        let ink = |p: &TextPixels| p.rgba.chunks(4).filter(|c| c[3] > 128).count();
        let flat = t.render(&spec("Wave the flag"), 600, 600);
        assert!(flat.w > 0 && ink(&flat) > 50);
        // a flag: taller (the letters go up and down), about as much ink
        let flag = t.render(
            &TextSpec {
                flag: 100.0,
                ..spec("Wave the flag")
            },
            600,
            600,
        );
        assert!(flag.h > flat.h, "{} vs {}", flag.h, flat.h);
        let (a, b) = (ink(&flag) as f32, ink(&flat) as f32);
        assert!(a > b * 0.7 && a < b * 1.4, "{a} vs {b}");
        // the left of a flag rises and its right falls
        assert!(
            warp_at(
                &TextSpec {
                    flag: 100.0,
                    ..spec("x")
                },
                0.25
            )
            .0 < 0.0
        );
        assert!(
            warp_at(
                &TextSpec {
                    flag: 100.0,
                    ..spec("x")
                },
                0.75
            )
            .0 > 0.0
        );
        // a bulge: the middle taller, the ends as they were; a pinch: shorter
        let big = TextSpec {
            bulge: 100.0,
            ..spec("x")
        };
        assert!(warp_at(&big, 0.5).1 > 1.5 && (warp_at(&big, 0.0).1 - 1.0).abs() < 1e-4);
        let pinch = TextSpec {
            bulge: -100.0,
            ..spec("x")
        };
        assert!(warp_at(&pinch, 0.5).1 < 0.5);
        let bulged = t.render(
            &TextSpec {
                bulge: 100.0,
                ..spec("Wave the flag")
            },
            600,
            600,
        );
        assert!(bulged.h > flat.h && ink(&bulged) > ink(&flat));
        // kept with the text
        let st = TextSpec {
            flag: 40.0,
            bulge: -20.0,
            ..spec("x")
        };
        let back = parse_text(&text_json(&st)).unwrap();
        assert_eq!((back.flag, back.bulge), (40.0, -20.0));
        // out of bounds: held to ±100
        let wild = parse_text(r#"{"text":"x","flag":900,"bulge":-900}"#).unwrap();
        assert_eq!((wild.flag, wild.bulge), (100.0, -100.0));
    }

    #[test]
    fn text_follows_a_path_and_bends_into_an_arc() {
        let mut t = Typesetter::new();
        let ink = |p: &TextPixels| p.rgba.chunks(4).filter(|c| c[3] > 128).count();
        let flat = t.render(&spec("Along the way"), 600, 600);
        // a path straight down: the letters go down it, turned (taller than wide)
        let down = t.render(
            &TextSpec {
                path: vec![[300.0, 20.0], [300.0, 500.0]],
                ..spec("Along the way")
            },
            600,
            600,
        );
        // (the words cover the start of the path: taller than wide, where a straight line
        // of them is wider than tall)
        assert!(down.h > down.w, "{}×{}", down.w, down.h);
        assert!(flat.w > flat.h, "{}×{}", flat.w, flat.h);
        assert!(
            ink(&down) as f32 > ink(&flat) as f32 * 0.7,
            "{} {}",
            ink(&down),
            ink(&flat)
        );
        // it starts where the path does
        assert!(
            down.x < 300 && down.x + down.w as i32 > 300 && down.y <= 30,
            "{} {} {}",
            down.x,
            down.w,
            down.y
        );
        // an arc: the line bends, so the letters take up more height than a straight line
        let arched = t.render(
            &TextSpec {
                arc: 180.0,
                ..spec("Along the way")
            },
            600,
            600,
        );
        assert!(
            arched.h as f32 > flat.h as f32 * 1.8,
            "{} vs {}",
            arched.h,
            flat.h
        );
        assert!(ink(&arched) > 0);
        // the arc's line: as long as the text is wide, its ends lower than its middle
        let line = baseline_points(&t.baseline_of(&TextSpec {
            arc: 90.0,
            ..spec("Along the way")
        }));
        let len = line.last().unwrap().2;
        assert!((len - flat.layout.width).abs() < flat.layout.width * 0.02);
        assert!(line[0].1 > line[line.len() / 2].1);
        // kept in the layer's text, and read back
        let st = TextSpec {
            arc: -40.0,
            path: vec![[1.0, 2.0], [3.0, 4.0]],
            ..spec("x")
        };
        let back = parse_text(&text_json(&st)).unwrap();
        assert_eq!((back.arc, back.path), (-40.0, vec![[1.0, 2.0], [3.0, 4.0]]));
    }

    #[test]
    fn draws_turns_and_spaces() {
        let mut t = Typesetter::new();
        let ink = |p: &TextPixels| p.rgba.chunks(4).filter(|c| c[3] > 128).count();
        let a = t.render(&spec("Hello"), 400, 300);
        assert!(a.w > 40 && a.h > 20);
        assert!(ink(&a) > 60, "{}", ink(&a));
        let b = t.render(
            &TextSpec {
                size: 48.0,
                ..spec("Hello")
            },
            400,
            300,
        );
        assert!(b.layout.width > a.layout.width * 1.5);
        let wide = t.render(
            &TextSpec {
                letter_spacing: 10.0,
                ..spec("Hello")
            },
            400,
            300,
        );
        assert!(wide.layout.width > a.layout.width + 45.0);
        // turned a quarter: taller than wide
        let turned = t.render(
            &TextSpec {
                rotate: 90.0,
                ..spec("Hello there")
            },
            400,
            300,
        );
        assert!(turned.h > turned.w, "{}×{}", turned.w, turned.h);
        assert!(ink(&turned) > 60);
        // two lines are taller; nothing for nothing
        let two = t.render(&spec("Hello\nthere"), 400, 300);
        assert!(two.layout.height > a.layout.height * 1.5);
        assert_eq!(t.render(&spec("  "), 400, 300).w, 0);
        assert!(in_box(&spec("Hi"), 50.0, 30.0, 20.0, 20.0, 0.0));
        assert!(!in_box(&spec("Hi"), 50.0, 30.0, 80.0, 20.0, 0.0));
    }
}

#[cfg(test)]
mod font_names {
    #[test]
    fn named_after_the_file_as_the_current_app() {
        assert_eq!(super::family_from_file("My-Hand_Bold.ttf"), "My-Hand Bold");
        assert_eq!(
            super::family_from_file("/a/b/Comic__Sans.otf"),
            "Comic Sans"
        );
        assert_eq!(super::family_from_file(".ttf"), "Imported font");
    }
}

#[cfg(test)]
mod run_tests {
    use super::*;

    fn spec(text: &str) -> TextSpec {
        TextSpec {
            text: text.into(),
            ..Default::default()
        }
    }

    /// S18-T40: one text, two sizes and two colours (styled runs), underlined, outlined,
    /// justified; the runs read back from the layer's JSON.
    #[test]
    fn styled_runs_mix_sizes_and_colours() {
        let mut t = Typesetter::own_font_only();
        let mut st = TextSpec {
            size: 32.0,
            color: "#000000".into(),
            ..spec("Hello world")
        };
        // "world" red and twice as big
        st.runs.push(TextRun {
            from: 6,
            size: Some(64.0),
            color: Some("#ff0000".into()),
            ..Default::default()
        });
        assert_eq!(st.look_at(2).color, "#000000");
        assert_eq!(st.look_at(7).size, 64.0);
        let p = t.render(&st, 1200, 400);
        let red = p
            .rgba
            .chunks(4)
            .filter(|c| c[3] > 200 && c[0] > 200 && c[1] < 60)
            .count();
        let black = p
            .rgba
            .chunks(4)
            .filter(|c| c[3] > 200 && c[0] < 60 && c[1] < 60)
            .count();
        assert!(red > 100 && black > 50, "red {red}, black {black}");
        // the big run makes the line taller than the small size alone
        assert!(p.layout.height > 64.0, "{}", p.layout.height);
        // the red letters are taller than the black ones
        let rows = |f: &dyn Fn(&[u8]) -> bool| {
            let w = p.w as usize;
            let ys: Vec<usize> = p
                .rgba
                .chunks(4)
                .enumerate()
                .filter(|(_, c)| f(c))
                .map(|(i, _)| i / w)
                .collect();
            ys.iter().max().unwrap_or(&0) - ys.iter().min().unwrap_or(&0)
        };
        let (rh, bh) = (
            rows(&|c| c[3] > 200 && c[0] > 200 && c[1] < 60),
            rows(&|c| c[3] > 200 && c[0] < 60 && c[1] < 60),
        );
        assert!(rh > bh, "red {rh} rows, black {bh}");
        // underlined: more ink; outlined: white round the letters
        let ink = |p: &TextPixels| p.rgba.chunks(4).filter(|c| c[3] > 128).count();
        let plain = t.render(
            &TextSpec {
                runs: Vec::new(),
                ..st.clone()
            },
            1200,
            400,
        );
        let under = t.render(
            &TextSpec {
                underline: true,
                runs: Vec::new(),
                ..st.clone()
            },
            1200,
            400,
        );
        assert!(ink(&under) > ink(&plain) + 50);
        let outlined = t.render(
            &TextSpec {
                outline: 3.0,
                outline_color: Some("#ffffff".into()),
                ..st.clone()
            },
            1200,
            400,
        );
        let white = outlined
            .rgba
            .chunks(4)
            .filter(|c| c[3] > 200 && c[0] > 230 && c[1] > 230 && c[2] > 230)
            .count();
        assert!(white > 200, "{white}");
        // kept in the layer and read back
        let back = parse_text(&text_json(&outlined_spec(&st))).unwrap();
        assert_eq!(back.runs, st.runs);
        assert!(back.underline && back.outline == 3.0 && back.align == "justify");
        // a run past the end after letters are deleted goes; an empty one goes
        let mut cut = st.clone();
        cut.text = "Hell".into();
        cut.runs.push(TextRun {
            from: 2,
            ..Default::default()
        });
        cut.tidy_runs();
        assert!(cut.runs.is_empty(), "{:?}", cut.runs);
        // a run at the end stays (what's typed next takes it)
        let mut end = TextSpec {
            text: "Hi".into(),
            ..Default::default()
        };
        end.style_from_end(|r| r.size = Some(90.0));
        end.tidy_runs();
        assert_eq!(end.runs.len(), 1);
        end.text.push('!');
        assert_eq!(end.look_at(2).size, 90.0);
    }

    fn outlined_spec(st: &TextSpec) -> TextSpec {
        TextSpec {
            underline: true,
            outline: 3.0,
            outline_color: Some("#ffffff".into()),
            align: "justify".into(),
            ..st.clone()
        }
    }
}
