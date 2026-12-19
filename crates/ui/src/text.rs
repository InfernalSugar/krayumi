//! Text: shaped and laid out by cosmic-text (right-to-left and complex scripts, fallback
//! fonts, emoji), each glyph drawn once into the GPU's atlas and then reused.
//!
//! The design's fonts come with the app: Inter for the interface, Bricolage Grotesque for
//! headings. Anything they lack (Arabic, emoji…) falls back to the system's fonts.

use std::collections::HashMap;

use cosmic_text::{
    Attrs, Buffer, CacheKey, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, Weight,
};
use krayumi_gpu::{ATLAS_SIZE, Atlas, Quad};

const INTER: &[u8] = include_bytes!("../fonts/Inter.ttf");
const BRICOLAGE: &[u8] = include_bytes!("../fonts/BricolageGrotesque.ttf");

/// Which of the design's fonts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Font {
    /// Inter: the interface
    Body,
    /// Bricolage Grotesque: headings
    Display,
}

/// How a piece of text looks. Sizes are in device pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub font: Font,
    pub size: f32,
    /// 100–900
    pub weight: u16,
    /// straight RGBA, 0–1
    pub color: [f32; 4],
    /// line height as a multiple of the size
    pub line_height: f32,
}

impl Style {
    pub fn body(size: f32, color: [f32; 4]) -> Style {
        Style {
            font: Font::Body,
            size,
            weight: 400,
            color,
            line_height: 1.3,
        }
    }
    pub fn display(size: f32, color: [f32; 4]) -> Style {
        Style {
            font: Font::Display,
            size,
            weight: 700,
            color,
            line_height: 1.1,
        }
    }
    pub fn weight(mut self, w: u16) -> Style {
        self.weight = w;
        self
    }
}

/// Laid-out text: its quads (placed from the origin) and its size.
#[derive(Debug, Clone, Default)]
pub struct Laid {
    pub quads: Vec<Quad>,
    pub width: f32,
    pub height: f32,
    /// the text laid out (for the accessibility tree: what's drawn where)
    pub text: String,
}

impl Laid {
    /// The quads moved to (x, y).
    pub fn at(&self, x: f32, y: f32) -> impl Iterator<Item = Quad> + '_ {
        self.quads.iter().map(move |q| q.moved(x, y))
    }
}

#[derive(Debug, Clone, Copy)]
struct Slot {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    left: i32,
    top: i32,
    color: bool,
}

/// Shelves in the atlas, each glyph put on the first that fits.
#[derive(Default)]
struct Shelves {
    shelves: Vec<(u32, u32, u32)>, // (y, height, x used)
    bottom: u32,
}

impl Shelves {
    /// A place for a `w` × `h` picture with a clear pixel all round it (written clear with
    /// it: [`padded`]), so filtering never reaches a neighbour's pixels, or pixels left in
    /// the atlas from before it started over (#1154). The picture's own corner.
    fn place(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        let at = self.place_box(w + 2, h + 2)?;
        Some((at.0 + 1, at.1 + 1))
    }

    fn place_box(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        for s in &mut self.shelves {
            if s.1 >= h && s.1 <= h + 8 && s.2 + w <= ATLAS_SIZE {
                let at = (s.2, s.0);
                s.2 += w;
                return Some(at);
            }
        }
        if self.bottom + h > ATLAS_SIZE || w > ATLAS_SIZE {
            return None;
        }
        self.shelves.push((self.bottom, h, w));
        let at = (0, self.bottom);
        self.bottom += h;
        Some(at)
    }
}

/// `rgba` (`w` × `h`) inside a clear pixel all round: what goes in the atlas.
fn padded(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let (pw, ph) = (w as usize + 2, h as usize + 2);
    let mut out = vec![0u8; pw * ph * 4];
    for row in 0..h as usize {
        let from = row * w as usize * 4;
        let to = ((row + 1) * pw + 1) * 4;
        out[to..to + w as usize * 4].copy_from_slice(&rgba[from..from + w as usize * 4]);
    }
    out
}

/// Fonts, shaping, and the glyphs already in the atlas.
pub struct Text {
    fonts: FontSystem,
    raster: SwashCache,
    shelves: Shelves,
    glyphs: HashMap<CacheKey, Option<Slot>>,
    body: String,
    display: String,
    /// the system's fonts, loading: the whole font system made with them on that thread too
    /// (making it takes tens of milliseconds; joining is then a swap)
    pending: Option<std::sync::mpsc::Receiver<Box<Text>>>,
    /// text laid out this pass and the one before ([`Text::new_pass`]): the same text in the
    /// same style isn't shaped again while it stays on screen
    laid: HashMap<LaidKey, Laid>,
    laid_before: HashMap<LaidKey, Laid>,
    /// something didn't fit in the atlas: it starts over next pass ([`Text::start_over`])
    pub full: bool,
}

/// What a layout depends on: the text, the style (floats by their bits), the wrap width.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct LaidKey {
    text: String,
    font: Font,
    size: u32,
    weight: u16,
    color: [u32; 4],
    line_height: u32,
    max_width: Option<u32>,
}

impl Default for Text {
    fn default() -> Self {
        Self::new()
    }
}

impl Text {
    /// The design's fonts at once; the system's (for Arabic, emoji and the rest) load in the
    /// background and join when ready ([`Text::poll_fonts`]), so starting stays quick.
    pub fn new() -> Text {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("system fonts".into())
            .spawn(move || {
                let mut db = cosmic_text::fontdb::Database::new();
                db.load_system_fonts();
                let _ = tx.send(Box::new(Text::with_db(db)));
            })
            .ok();
        let mut t = Text::with_db(cosmic_text::fontdb::Database::new());
        t.pending = Some(rx);
        t
    }

    fn with_db(mut db: cosmic_text::fontdb::Database) -> Text {
        db.load_font_data(INTER.to_vec());
        db.load_font_data(BRICOLAGE.to_vec());
        let family = |i: usize| {
            db.faces()
                .nth(db.len() - 2 + i)
                .and_then(|f| f.families.first())
                .map(|(n, _)| n.clone())
        };
        let body = family(0).unwrap_or_else(|| "Inter".into());
        let display = family(1).unwrap_or_else(|| "Bricolage Grotesque".into());
        let locale = std::env::var("LANG")
            .ok()
            .and_then(|l| l.split('.').next().map(|l| l.replace('_', "-")))
            .filter(|l| !l.is_empty() && l != "C")
            .unwrap_or_else(|| "en-US".into());
        Text {
            fonts: FontSystem::new_with_locale_and_db(locale, db),
            raster: SwashCache::new(),
            shelves: Shelves::default(),
            glyphs: HashMap::new(),
            body,
            display,
            pending: None,
            laid: HashMap::new(),
            laid_before: HashMap::new(),
            full: false,
        }
    }

    /// Empties the atlas (every glyph and picture is put in again as it's next used).
    pub fn start_over(&mut self) {
        self.shelves = Shelves::default();
        self.glyphs.clear();
        self.laid.clear();
        self.laid_before.clear();
        self.full = false;
    }

    /// Take the system's fonts once they've loaded. True when they just did: text laid out
    /// before should be laid out again (it may have glyphs it lacked).
    pub fn poll_fonts(&mut self) -> bool {
        let Some(t) = self.pending.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return false;
        };
        // a new font system: glyphs are keyed by font, so the atlas starts over
        *self = *t;
        true
    }

    /// Wait for the system's fonts (tests, and anything that must have them now).
    pub fn wait_for_fonts(&mut self) {
        if let Some(t) = self.pending.take().and_then(|rx| rx.recv().ok()) {
            *self = *t;
        }
    }

    /// Whether the system's fonts are still loading.
    pub fn fonts_loading(&self) -> bool {
        self.pending.is_some()
    }

    /// Lay `text` out in `style`, wrapped at `max_width` (device pixels; None: a line per
    /// paragraph). New glyphs go into the renderer's atlas.
    pub fn lay_out(
        &mut self,
        r: &mut dyn Atlas,
        text: &str,
        style: &Style,
        max_width: Option<f32>,
    ) -> Laid {
        let key = LaidKey {
            text: text.to_string(),
            font: style.font,
            size: style.size.to_bits(),
            weight: style.weight,
            color: style.color.map(f32::to_bits),
            line_height: style.line_height.to_bits(),
            max_width: max_width.map(f32::to_bits),
        };
        if let Some(l) = self.laid.get(&key) {
            return l.clone();
        }
        if let Some(l) = self.laid_before.remove(&key) {
            self.laid.insert(key, l.clone());
            return l;
        }
        let l = self.shape(r, text, style, max_width);
        self.laid.insert(key, l.clone());
        l
    }

    /// A new pass begins: layouts not used in the pass before are let go.
    pub fn new_pass(&mut self) {
        self.laid_before = std::mem::take(&mut self.laid);
    }

    fn shape(
        &mut self,
        r: &mut dyn Atlas,
        text: &str,
        style: &Style,
        max_width: Option<f32>,
    ) -> Laid {
        let metrics = Metrics::new(style.size, (style.size * style.line_height).ceil());
        let mut buffer = Buffer::new(&mut self.fonts, metrics);
        buffer.set_size(max_width, None);
        let family = match style.font {
            Font::Body => self.body.clone(),
            Font::Display => self.display.clone(),
        };
        let attrs = Attrs::new()
            .family(Family::Name(&family))
            .weight(Weight(style.weight));
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        let mut out = Laid::default();
        let runs: Vec<_> = buffer
            .layout_runs()
            .map(|run| {
                let glyphs: Vec<_> = run
                    .glyphs
                    .iter()
                    .map(|g| g.physical((0.0, run.line_y), 1.0))
                    .collect();
                (run.line_w, run.line_top + run.line_height, glyphs)
            })
            .collect();
        for (w, bottom, glyphs) in runs {
            out.width = out.width.max(w);
            out.height = out.height.max(bottom);
            for p in glyphs {
                let Some(slot) = self.glyph(r, p.cache_key) else {
                    continue;
                };
                let (x, y) = ((p.x + slot.left) as f32, (p.y - slot.top) as f32);
                let s = ATLAS_SIZE as f32;
                let uv = [
                    slot.x as f32 / s,
                    slot.y as f32 / s,
                    (slot.x + slot.w) as f32 / s,
                    (slot.y + slot.h) as f32 / s,
                ];
                out.quads.push(if slot.color {
                    Quad::image(x, y, slot.w as f32, slot.h as f32, uv, style.color[3])
                } else {
                    Quad::glyph(x, y, slot.w as f32, slot.h as f32, uv, style.color)
                });
            }
        }
        out
    }

    /// Put a picture (premultiplied RGBA8, `w` × `h`) into the atlas; its texture
    /// coordinates. (The atlas starts over when the system's fonts join: pictures put
    /// before then are put again.)
    pub fn place(&mut self, r: &mut dyn Atlas, w: u32, h: u32, rgba: &[u8]) -> Option<[f32; 4]> {
        let Some((x, y)) = self.shelves.place(w, h) else {
            self.full = true;
            return None;
        };
        r.atlas_put(x - 1, y - 1, w + 2, h + 2, &padded(w, h, rgba));
        let s = ATLAS_SIZE as f32;
        Some([
            x as f32 / s,
            y as f32 / s,
            (x + w) as f32 / s,
            (y + h) as f32 / s,
        ])
    }

    /// A glyph's place in the atlas, drawing it there the first time.
    fn glyph(&mut self, r: &mut dyn Atlas, key: CacheKey) -> Option<Slot> {
        if let Some(s) = self.glyphs.get(&key) {
            return *s;
        }
        let slot = self
            .raster
            .get_image_uncached(&mut self.fonts, key)
            .and_then(|img| {
                let (w, h) = (img.placement.width, img.placement.height);
                if w == 0 || h == 0 {
                    return None;
                }
                let (rgba, color) = match img.content {
                    // coverage: white, premultiplied
                    SwashContent::Mask => (
                        img.data
                            .iter()
                            .flat_map(|&a| [a, a, a, a])
                            .collect::<Vec<u8>>(),
                        false,
                    ),
                    // emoji and other colour glyphs: premultiplied here
                    SwashContent::Color => (
                        img.data
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .flat_map(|p| {
                                let a = p[3] as u32;
                                [
                                    (p[0] as u32 * a / 255) as u8,
                                    (p[1] as u32 * a / 255) as u8,
                                    (p[2] as u32 * a / 255) as u8,
                                    p[3],
                                ]
                            })
                            .collect(),
                        true,
                    ),
                    // (never asked for: whole-pixel masks are)
                    SwashContent::SubpixelMask => return None,
                };
                let Some((x, y)) = self.shelves.place(w, h) else {
                    self.full = true;
                    return None;
                };
                r.atlas_put(x - 1, y - 1, w + 2, h + 2, &padded(w, h, &rgba));
                Some(Slot {
                    x,
                    y,
                    w,
                    h,
                    left: img.placement.left,
                    top: img.placement.top,
                    color,
                })
            });
        self.glyphs.insert(key, slot);
        slot
    }
}

#[cfg(test)]
mod atlas_tests {
    use super::{Shelves, padded};

    /// #1154: each glyph goes in with a clear pixel all round it, written with it, and no
    /// two glyphs' boxes (border and all) touch: filtering at a glyph's edge only ever
    /// samples its own clear border.
    #[test]
    fn glyphs_go_in_with_a_clear_border_and_never_touch() {
        let px = vec![255u8; 3 * 2 * 4];
        let out = padded(3, 2, &px);
        assert_eq!(out.len(), 5 * 4 * 4);
        let at = |x: usize, y: usize| out[(y * 5 + x) * 4 + 3];
        for x in 0..5 {
            assert_eq!((at(x, 0), at(x, 3)), (0, 0), "top and bottom rows clear");
        }
        for y in 0..4 {
            assert_eq!((at(0, y), at(4, y)), (0, 0), "left and right columns clear");
        }
        assert_eq!(at(1, 1), 255);
        assert_eq!(at(3, 2), 255);
        // boxes of many glyphs: none overlap
        let mut sh = Shelves::default();
        let mut boxes = Vec::new();
        for (w, h) in [(7, 12), (5, 14), (9, 9), (3, 16), (7, 12), (12, 4)] {
            let (x, y) = sh.place(w, h).unwrap();
            boxes.push((x - 1, y - 1, w + 2, h + 2));
        }
        for (i, a) in boxes.iter().enumerate() {
            for b in &boxes[i + 1..] {
                let apart =
                    a.0 + a.2 <= b.0 || b.0 + b.2 <= a.0 || a.1 + a.3 <= b.1 || b.1 + b.3 <= a.1;
                assert!(apart, "{a:?} and {b:?} overlap");
            }
        }
    }
}
