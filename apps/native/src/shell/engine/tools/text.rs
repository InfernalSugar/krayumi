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
            _ => "left".into(),
        },
        line_height: num("lineHeight", 0.5, 4.0, d.line_height),
        letter_spacing: num("letterSpacing", -50.0, 200.0, 0.0),
        x: num("x", -1e5, 1e5, 0.0),
        y: num("y", -1e5, 1e5, 0.0),
        width: num("width", 0.0, 1e5, 0.0),
        rotate: num("rotate", -360.0, 360.0, 0.0),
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

pub struct Typesetter {
    fonts: FontSystem,
    raster: SwashCache,
    /// imported fonts by the name texts use (the file's) → the family the font says
    aliases: std::collections::HashMap<String, String>,
    /// whether the system's fonts are loaded (once, when a text first needs them)
    system: bool,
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
        }
    }

    /// With the app's own font only, the system's never loaded (Help's previews: loading
    /// them takes long, every time a preview starts again).
    pub fn own_font_only() -> Typesetter {
        let mut t = Typesetter::new();
        t.system = true;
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

    /// A string's width (no letter spacing).
    pub fn measure(&mut self, s: &TextSpec, text: &str) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        self.shape(s, text).1
    }

    /// The text's lines and box.
    pub fn layout(&mut self, s: &TextSpec) -> TextLayout {
        let sp = s.clone();
        layout_text(s, &mut |t| self.measure(&sp, t))
    }

    /// Draw a text for a `cw`×`ch` canvas (the current app's `renderText`): nothing (w 0)
    /// when none of it lands there.
    pub fn render(&mut self, s: &TextSpec, cw: u32, ch: u32) -> TextPixels {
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
