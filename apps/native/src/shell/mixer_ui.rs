//! The colour mixer pad (S14-T07; View › Colour mixer, or the Colour tab's mixer button):
//! a small canvas of its own over the canvas's corner, to mix colours as paint does.
//!
//! - **Paint** puts down blobs of the colour you're painting with; over paint already
//!   there, it mixes in as paint (`colour::pigment`: blue and yellow make green).
//! - **Blend** drags the paint along, mixing what it carries into what it passes.
//! - **Pick** (or Alt with either) takes the colour under the pen as the one you paint with.
//!
//! Clear empties it; Save mix keeps it in one of four slots (click one to bring it back).
//! With **Keep with the project** on, the pad and its slots are saved in the project
//! (`extra.mixer`); otherwise the pad lasts while the app is open.

use std::sync::Arc;

use colour::pigment;
use data_encoding::BASE64;
use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};
use serde_json::{Value, json};

use crate::shell::kit;
use crate::state::State;

/// View's item (✓ while it's open).
pub const ITEM: &str = "Colour mixer";
/// The pad's pixels.
pub const PAD_W: u32 = 260;
pub const PAD_H: u32 = 150;
/// Saved mixes kept.
pub const SLOTS: usize = 4;
const MODES: [&str; 3] = ["Paint", "Blend", "Pick"];

/// The pad: its paint (straight RGBA8, clear where there's none), the tool, slots.
#[derive(Debug, Clone, PartialEq)]
pub struct Mixer {
    pub open: bool,
    pub pad: Arc<Vec<u8>>,
    /// 0 paint, 1 blend, 2 pick
    pub mode: usize,
    /// the blob's radius, pad pixels
    pub size: f32,
    pub slots: Vec<Arc<Vec<u8>>>,
    /// saved with the project
    pub keep: bool,
    /// changes to the pad (its picture's stamp)
    pub stamp: u64,
    /// colours picked from the pad (practice counts them)
    pub picks: u32,
    /// the pen's last point on the pad, and the paint Blend carries
    last: Option<(f32, f32)>,
    carried: Option<[f32; 3]>,
    /// the pad was pressed last pass
    held: bool,
}

impl Default for Mixer {
    fn default() -> Self {
        Mixer {
            open: false,
            pad: Arc::new(vec![0; (PAD_W * PAD_H * 4) as usize]),
            mode: 0,
            size: 14.0,
            slots: Vec::new(),
            keep: true,
            stamp: 1,
            picks: 0,
            last: None,
            carried: None,
            held: false,
        }
    }
}

fn rgb_at(pad: &[u8], x: i32, y: i32) -> Option<[f32; 3]> {
    if x < 0 || y < 0 || x >= PAD_W as i32 || y >= PAD_H as i32 {
        return None;
    }
    let i = ((y as u32 * PAD_W + x as u32) * 4) as usize;
    (pad[i + 3] > 0).then(|| [pad[i], pad[i + 1], pad[i + 2]].map(|v| v as f32 / 255.0))
}

fn to_bytes(c: [f32; 3]) -> [u8; 3] {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

impl Mixer {
    /// The paint at a pad point (None: bare pad).
    pub fn colour_at(&self, x: f32, y: f32) -> Option<[f32; 3]> {
        rgb_at(&self.pad, x as i32, y as i32)
    }

    /// A blob of `colour` at (x, y): mixed as paint into what's there, by how close to the
    /// middle (a soft edge).
    pub fn paint(&mut self, x: f32, y: f32, colour: [f32; 3]) {
        let r = self.size;
        let pad = Arc::make_mut(&mut self.pad);
        let paint = pigment::Paint::new(colour);
        let (x0, x1) = ((x - r).floor() as i32, (x + r).ceil() as i32);
        let (y0, y1) = ((y - r).floor() as i32, (y + r).ceil() as i32);
        for py in y0.max(0)..=y1.min(PAD_H as i32 - 1) {
            for px in x0.max(0)..=x1.min(PAD_W as i32 - 1) {
                let d = ((px as f32 + 0.5 - x).powi(2) + (py as f32 + 0.5 - y).powi(2)).sqrt();
                let k = (1.0 - d / r).clamp(0.0, 1.0);
                if k <= 0.0 {
                    continue;
                }
                // (a firm middle, a soft edge)
                let a = (k * 2.0).min(1.0);
                let i = ((py as u32 * PAD_W + px as u32) * 4) as usize;
                let was = pad[i + 3];
                let out = if was == 0 {
                    colour
                } else {
                    let old = [pad[i], pad[i + 1], pad[i + 2]].map(|v| v as f32 / 255.0);
                    pigment::mix(&[(pigment::Paint::new(old), 1.0 - a * 0.6), (paint, a * 0.6)])
                };
                let b = to_bytes(out);
                pad[i..i + 3].copy_from_slice(&b);
                pad[i + 3] = was.max((a * 255.0) as u8);
            }
        }
        self.stamp += 1;
    }

    /// Blend: the paint carried from the last point is mixed into the pad along to (x, y),
    /// and picks up what it passes.
    pub fn blend(&mut self, x: f32, y: f32) {
        let carried = match self.carried {
            Some(c) => c,
            None => match self.colour_at(x, y) {
                Some(c) => c,
                None => return,
            },
        };
        let r = self.size;
        let pad = Arc::make_mut(&mut self.pad);
        let cp = pigment::Paint::new(carried);
        let (x0, x1) = ((x - r).floor() as i32, (x + r).ceil() as i32);
        let (y0, y1) = ((y - r).floor() as i32, (y + r).ceil() as i32);
        for py in y0.max(0)..=y1.min(PAD_H as i32 - 1) {
            for px in x0.max(0)..=x1.min(PAD_W as i32 - 1) {
                let d = ((px as f32 + 0.5 - x).powi(2) + (py as f32 + 0.5 - y).powi(2)).sqrt();
                let k = (1.0 - d / r).clamp(0.0, 1.0) * 0.5;
                if k <= 0.0 {
                    continue;
                }
                let i = ((py as u32 * PAD_W + px as u32) * 4) as usize;
                let out = if pad[i + 3] == 0 {
                    // (spread onto bare pad, thinly)
                    pad[i + 3] = (k * 255.0) as u8;
                    carried
                } else {
                    let old = [pad[i], pad[i + 1], pad[i + 2]].map(|v| v as f32 / 255.0);
                    pad[i + 3] = pad[i + 3].max((k * 255.0) as u8);
                    pigment::mix(&[(pigment::Paint::new(old), 1.0 - k), (cp, k)])
                };
                pad[i..i + 3].copy_from_slice(&to_bytes(out));
            }
        }
        // (what it carries takes on some of where it is)
        if let Some(here) = rgb_at(pad, x as i32, y as i32) {
            self.carried = Some(pigment::mix2(carried, here, 0.35));
        }
        self.stamp += 1;
    }

    /// The pen moved on the pad to (x, y) (pressed: `start` on the first point).
    pub fn stroke(&mut self, x: f32, y: f32, start: bool, colour: [f32; 3]) {
        if start {
            self.last = None;
            self.carried = None;
        }
        // (dabs a third of the size apart along the way)
        let from = self.last.unwrap_or((x, y));
        let dist = ((x - from.0).powi(2) + (y - from.1).powi(2)).sqrt();
        // (held still: no more paint piles up)
        if !start && self.last.is_some() && dist < 0.5 {
            return;
        }
        let n = ((dist / (self.size / 3.0).max(1.0)).ceil() as usize).max(1);
        for k in 1..=n {
            let t = k as f32 / n as f32;
            let (px, py) = (from.0 + (x - from.0) * t, from.1 + (y - from.1) * t);
            if self.mode == 1 {
                self.blend(px, py);
            } else {
                self.paint(px, py, colour);
            }
            if start {
                break;
            }
        }
        self.last = Some((x, y));
    }

    pub fn clear(&mut self) {
        self.pad = Arc::new(vec![0; (PAD_W * PAD_H * 4) as usize]);
        self.stamp += 1;
    }

    /// The pad kept in a slot (the oldest goes when all four are full).
    pub fn save_slot(&mut self) {
        if self.slots.len() >= SLOTS {
            self.slots.remove(0);
        }
        self.slots.push(self.pad.clone());
    }

    /// A slot's mix back on the pad.
    pub fn load_slot(&mut self, i: usize) {
        if let Some(p) = self.slots.get(i) {
            self.pad = p.clone();
            self.stamp += 1;
        }
    }

    /// Whether the pad has any paint.
    pub fn is_empty(&self) -> bool {
        self.pad.as_chunks::<4>().0.iter().all(|p| p[3] == 0)
    }
}

/// The pad's picture as it shows: the paint over the pad's paper.
fn shown(pad: &[u8], paper: [f32; 4]) -> Vec<u8> {
    let p = paper.map(|v| (v * 255.0) as u32);
    let mut out = vec![0u8; pad.len()];
    for (o, s) in out
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(pad.as_chunks::<4>().0)
    {
        let a = s[3] as u32;
        for c in 0..3 {
            o[c] = ((s[c] as u32 * a + p[c] * (255 - a)) / 255) as u8;
        }
        o[3] = 255;
    }
    out
}

/// Open or close it.
pub fn toggle(s: &mut State) {
    s.mixer.open = !s.mixer.open;
}

/// The card's width and padding.
const CARD_W2: f32 = 480.0;
const PADDING: f32 = 28.0;
/// The modes' icons (24 × 24 paths), as [`MODES`] names them.
const MODE_ICONS: [&str; 3] = [
    "M15 3l6 6-9 9H6v-6z M13 5l6 6",
    "M4 15c3-6 6 2 9-4s4 0 7-3 M4 19c3-4 6 1 9-2s4 0 7-1",
    "M16 3l5 5-10 10-5 1 1-5z M6 18l-3 3",
];
/// What each mode does, under the pad.
const MODE_HINTS: [&str; 3] = [
    "Dab colour from your brush onto the pad.",
    "Push the paint around to mix it, like wet paint.",
    "Click the pad to take its colour. Hold Alt to pick in any mode.",
];
/// The parts above and below the pad: title, tabs, hint, size, the saved mixes, the foot.
const ABOVE_PAD: f32 = PADDING + 44.0 + 20.0 + 74.0 + 20.0;
const BELOW_PAD: f32 = 10.0
    + 20.0
    + 22.0
    + 52.0
    + 22.0
    + 1.0
    + 22.0
    + 16.0
    + 14.0
    + 72.0
    + 24.0
    + 1.0
    + 18.0
    + 44.0
    + 24.0;

/// The saved mixes' part (a rule, the caption, the tiles, the gap after).
const SAVED_H: f32 = 22.0 + 1.0 + 22.0 + 16.0 + 14.0 + 72.0;

/// Whether the window is too short for the saved mixes (they step aside; the pad and its
/// controls stay).
fn compact(card: Rect) -> bool {
    card.h - 32.0 < ABOVE_PAD + PAD_H as f32 * 0.8 + BELOW_PAD
}

/// What's under the pad: all of it, or without the saved mixes when the window is short.
fn below_pad(card: Rect) -> f32 {
    if compact(card) {
        BELOW_PAD - SAVED_H
    } else {
        BELOW_PAD
    }
}

/// Where the card goes over the canvas card (bottom left) and its pad: the pad as big as
/// the room lets it be (the pad's own pixels are scaled to it).
pub fn place(card: Rect) -> (Rect, Rect) {
    let pad_w = CARD_W2 - 2.0 * PADDING;
    let tall = pad_w * PAD_H as f32 / PAD_W as f32;
    let below = below_pad(card);
    let room = card.h - 32.0 - ABOVE_PAD - below;
    let pad_h = tall.min(room).max(PAD_H as f32 * 0.5);
    let h = ABOVE_PAD + pad_h + below;
    let w = CARD_W2.min(card.w - 32.0);
    let rect = Rect::new(card.x + 16.0, card.bottom() - h - 16.0, w, h);
    let pad = Rect::new(
        rect.x + PADDING,
        rect.y + ABOVE_PAD,
        w - 2.0 * PADDING,
        pad_h,
    );
    (rect, pad)
}

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    if !s.mixer.open || s.home.shown {
        return;
    }
    let (rect, pad) = place(card);
    if rect.y < card.y + 8.0 {
        return;
    }
    let colour = [s.colour[0], s.colour[1], s.colour[2]];
    let mut picked: Option<[f32; 3]> = None;
    let mut close = false;
    f.overlay(|f| {
        let t = f.theme();
        let m = &mut s.mixer;
        f.block(rect);
        f.put(
            Quad::rect(rect.x + 2.0, rect.y + 8.0, rect.w, rect.h, t.shadow(0.14))
                .radius(28.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(rect.x, rect.y, rect.w, rect.h, t.card)
                .radius(28.0)
                .border(1.0, t.line),
        );
        f.name_rect("mixer", rect);
        f.name_rect("window/Colour mixer", rect);
        let x = rect.x + PADDING;
        let iw = rect.w - 2.0 * PADDING;
        // the title and Close
        let head = f.lay_out(ITEM, &Style::display(26.0, t.ink).weight(800), None);
        f.put_text(&head, x, rect.y + PADDING + (44.0 - head.height) / 2.0);
        let xr = Rect::new(rect.right() - PADDING - 44.0, rect.y + PADDING, 44.0, 44.0);
        if kit::close_button(f, "mixer/close", xr) {
            close = true;
        }
        let short = compact(card);
        let foot = (rect.x, rect.w);
        contents(
            f,
            m,
            x,
            iw,
            rect.y + PADDING + 44.0 + 20.0,
            pad,
            short,
            foot,
            colour,
            &mut picked,
        );
    });
    if let Some(c) = picked {
        let c4 = [c[0], c[1], c[2], 1.0];
        if c4 != s.colour {
            s.colour = c4;
            s.colour_name = crate::shell::panel::hex_name(c4);
        }
    }
    if close {
        s.mixer.open = false;
    }
}

/// The mixer as the Colour card's Mixer page (#1157): its controls `w` wide from (`x`,
/// `y`), the pad as wide as the card. Returns its height.
pub fn page(f: &mut Frame, x: f32, y: f32, w: f32, s: &mut State) -> f32 {
    let colour = [s.colour[0], s.colour[1], s.colour[2]];
    let mut picked = None;
    // (the Colour card's room: the pad a little shorter there than in its window)
    let pad_h = (w * PAD_H as f32 / PAD_W as f32).min(200.0);
    let pad = Rect::new(x, y + 74.0 + 20.0, w, pad_h);
    let end = contents(
        f,
        &mut s.mixer,
        x,
        w,
        y,
        pad,
        false,
        (x, w),
        colour,
        &mut picked,
    );
    if let Some(c) = picked {
        let c4 = [c[0], c[1], c[2], 1.0];
        if c4 != s.colour {
            s.colour = c4;
            s.colour_name = crate::shell::panel::hex_name(c4);
        }
    }
    end - y
}

/// The mixer's own controls (the modes, the pad, what the mode does, the blob's size, the
/// saved mixes unless `short`, Clear and Keep), from `top`, `iw` wide at `x`; the pad at
/// `pad`; the foot's rule across `foot` (x, width). The window and the Colour card's Mixer
/// page both show them (#1157). Returns where they end.
#[allow(clippy::too_many_arguments)]
fn contents(
    f: &mut Frame,
    m: &mut Mixer,
    x: f32,
    iw: f32,
    top: f32,
    pad: Rect,
    short: bool,
    foot: (f32, f32),
    colour: [f32; 3],
    picked: &mut Option<[f32; 3]>,
) -> f32 {
    let t = f.theme();
    // the mode: Paint, Blend, Pick as icon tiles
    let tabs = Rect::new(x, top, iw, 74.0);
    let items: Vec<(&str, &str)> = MODE_ICONS.iter().copied().zip(MODES).collect();
    f.column_in(tabs, 0.0, |f| {
        f.icon_tabs("mixer/mode", &items, &mut m.mode, &[]);
    });
    // the pad
    f.name_rect("mixer/pad", pad);
    let res = f.interact(id("mixer/pad"), pad);
    let p = f.pointer();
    let at = (
        (p.x - pad.x) / pad.w * PAD_W as f32,
        (p.y - pad.y) / pad.h * PAD_H as f32,
    );
    let alt = f.mods().alt;
    if res.held {
        if m.mode == 2 || alt {
            if let Some(c) = m.colour_at(at.0, at.1) {
                *picked = Some(c);
                // (a pick counted once a press)
                if !m.held {
                    m.picks += 1;
                }
            }
        } else {
            m.stroke(at.0, at.1, m.last.is_none(), colour);
        }
    } else {
        m.last = None;
        m.carried = None;
    }
    m.held = res.held;
    let px = shown(&m.pad, t.paper);
    f.picture(
        &format!("mixer/pad/{}", m.stamp % 2),
        PAD_W,
        PAD_H,
        &px,
        pad,
    );
    f.put(
        Quad::rect(pad.x, pad.y, pad.w, pad.h, [0.0; 4])
            .radius(18.0)
            .border(1.0, t.line),
    );
    // the colour picked, at the pad's corner
    let chip = Rect::new(pad.x + 12.0, pad.bottom() - 12.0 - 40.0, 112.0, 40.0);
    f.put(Quad::rect(chip.x, chip.y, chip.w, chip.h, alpha(t.card, 0.9)).radius(12.0));
    f.put(
        Quad::rect(
            chip.x + 6.0,
            chip.y + 6.0,
            28.0,
            28.0,
            [colour[0], colour[1], colour[2], 1.0],
        )
        .radius(8.0)
        .border(1.0, t.line),
    );
    let pl = f.lay_out("Picked", &Style::body(13.0, t.ink).weight(600), None);
    f.put_text(&pl, chip.x + 44.0, chip.y + (40.0 - pl.height) / 2.0);
    // the blob's size under the pointer
    if res.hovered && m.mode != 2 && !alt {
        let r = m.size * pad.w / PAD_W as f32;
        f.put(
            Quad::rect(p.x - r, p.y - r, 2.0 * r, 2.0 * r, [0.0; 4])
                .radius(r)
                .border(1.0, alpha(t.ink, 0.5)),
        );
    }
    // what the mode does
    let mut y = pad.bottom() + 10.0;
    let hint = f.lay_out(
        MODE_HINTS[m.mode.min(2)],
        &Style::body(13.0, kit::subtle()),
        Some(iw),
    );
    f.put_text(&hint, x, y);
    y += 20.0 + 22.0;
    // the blob's size
    kit::put_line(f, "Blob size", x, y, 14.0, t.label, 600, None);
    let v = f.lay_out(
        &format!("{} px", (m.size * 2.0).round()),
        &Style::body(14.0, kit::subtle()).weight(600),
        None,
    );
    f.put_text(&v, x + iw - v.width, y);
    let size_r = Rect::new(x, y + 20.0 + 12.0 - 8.0, iw, 20.0);
    let sres = f.interact(id("mixer/size"), size_r);
    if sres.held {
        let u = ((p.x - size_r.x) / size_r.w).clamp(0.0, 1.0);
        m.size = 4.0 + u * 36.0;
    }
    let u = (m.size - 4.0) / 36.0;
    let cy = size_r.y + size_r.h / 2.0;
    let kx = size_r.x + u * size_r.w;
    f.put(Quad::rect(size_r.x, cy - 2.0, size_r.w, 4.0, t.line).radius(2.0));
    f.put(Quad::rect(size_r.x, cy - 2.0, kx - size_r.x, 4.0, t.ink).radius(2.0));
    f.put(
        Quad::rect(kx - 9.0, cy - 9.0, 18.0, 18.0, t.card)
            .radius(9.0)
            .border(2.0, t.ink),
    );
    y += 52.0;
    if !short {
        y += 22.0;
        f.put(Quad::rect(x, y, iw, 1.0, t.line));
        y += 1.0 + 22.0;
        // the saved mixes: big tiles, the next empty one saves this mix
        let cap = f.lay_out(
            "SAVED MIXES",
            &Style::body(11.0, kit::subtle()).weight(700),
            None,
        );
        f.put_text(&cap, x, y);
        let count = f.lay_out(
            &format!("{} of {SLOTS}", m.slots.len()),
            &Style::body(13.0, kit::subtle()).weight(600),
            None,
        );
        f.put_text(&count, x + iw - count.width, y);
        y += 16.0 + 14.0;
        let sw = (iw - 3.0 * 12.0) / SLOTS as f32;
        let mut load = None;
        let mut save = false;
        for i in 0..SLOTS {
            let r = Rect::new(x + i as f32 * (sw + 12.0), y, sw, 72.0);
            if let Some(slot) = m.slots.get(i) {
                let res = f.interact(id(&format!("mixer/slot/{i}")), r);
                let small = shown(slot, t.paper);
                f.picture(&format!("mixer/slot/{i}"), PAD_W, PAD_H, &small, r);
                f.put(
                    Quad::rect(r.x, r.y, r.w, r.h, [0.0; 4])
                        .radius(14.0)
                        .border(
                            if res.hovered { 2.0 } else { 1.0 },
                            if res.hovered { t.ink } else { t.line },
                        ),
                );
                if res.hovered {
                    f.tooltip(id(&format!("mixer/slot/{i}")), "Bring this mix back", r);
                }
                if res.clicked {
                    load = Some(i);
                }
            } else if i == m.slots.len() {
                let on = !m.is_empty();
                let res = f.interact(id("mixer/save"), r);
                f.describe("mixer/save", krayumi_ui::a11y::Role::Button, "Save mix");
                f.put(
                    Quad::rect(
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        if res.hovered && on {
                            alpha(t.ink, 0.06)
                        } else {
                            [0.0; 4]
                        },
                    )
                    .radius(14.0)
                    .border(1.0, if on { t.subtle } else { t.line }),
                );
                let l = f.lay_out(
                    "+ Save",
                    &Style::body(13.0, if on { t.label } else { t.disabled }).weight(600),
                    None,
                );
                f.put_text(
                    &l,
                    r.x + (r.w - l.width) / 2.0,
                    r.y + (r.h - l.height) / 2.0,
                );
                if res.clicked && on {
                    save = true;
                }
            } else {
                f.put(
                    Quad::rect(r.x, r.y, r.w, r.h, [0.0; 4])
                        .radius(14.0)
                        .border(1.0, t.line),
                );
            }
        }
        if let Some(i) = load {
            m.load_slot(i);
        }
        if save {
            m.save_slot();
        }
        y += 72.0;
    }
    y += 24.0;
    // the foot: Clear the pad, Keep with the project
    f.put(Quad::rect(foot.0, y, foot.1, 1.0, t.line));
    y += 1.0 + 18.0;
    let cw = kit::pill_width(f, "Clear the pad");
    f.name_rect("mixer/clear", Rect::new(x, y, cw, 44.0));
    if kit::pill(
        f,
        "mixer/clear",
        Rect::new(x, y, cw, 44.0),
        "Clear the pad",
        Kind::Secondary,
        !m.is_empty(),
    ) {
        m.clear();
    }
    let sx = x + iw - 51.0;
    // (a narrow card, the Colour card's page: its short name beside Clear; else under it)
    let mut keep = f.lay_out(
        "Keep with the project",
        &Style::body(14.0, t.label).weight(600),
        None,
    );
    if sx - 12.0 - keep.width < x + cw + 12.0 {
        keep = f.lay_out("Keep", &Style::body(14.0, t.label).weight(600), None);
    }
    let lx = sx - 12.0 - keep.width;
    let y = if lx < x + cw + 12.0 {
        y + 44.0 + 12.0
    } else {
        y
    };
    f.name_rect(
        "mixer/keep-label",
        Rect::new(lx, y + (44.0 - keep.height) / 2.0, keep.width, keep.height),
    );
    f.put_text(&keep, lx, y + (44.0 - keep.height) / 2.0);
    f.name_rect("mixer/keep", Rect::new(sx, y + 6.5, 51.0, 31.0));
    kit::switch(
        f,
        "mixer/keep",
        Rect::new(sx, y + 6.5, 51.0, 31.0),
        &mut m.keep,
    );
    y + 44.0
}

/// The pad and its slots as the project keeps them (`extra.mixer`); None when not kept or
/// empty.
pub fn to_json(m: &Mixer) -> Option<Value> {
    if !m.keep || (m.is_empty() && m.slots.is_empty()) {
        return None;
    }
    let enc = |px: &[u8]| BASE64.encode(&miniz_oxide::deflate::compress_to_vec(px, 6));
    Some(json!({
        "width": PAD_W,
        "height": PAD_H,
        "pad": enc(&m.pad),
        "slots": m.slots.iter().map(|s| enc(s)).collect::<Vec<_>>(),
    }))
}

/// The pad read back (its size must match; damaged parts are left out). Keeps whether it's
/// open.
pub fn from_json(v: Option<&Value>, open: bool) -> Mixer {
    let mut m = Mixer {
        open,
        ..Default::default()
    };
    let Some(v) = v else {
        return m;
    };
    if v.get("width").and_then(Value::as_u64) != Some(PAD_W as u64)
        || v.get("height").and_then(Value::as_u64) != Some(PAD_H as u64)
    {
        return m;
    }
    let n = (PAD_W * PAD_H * 4) as usize;
    let dec = |s: &Value| -> Option<Arc<Vec<u8>>> {
        let z = BASE64.decode(s.as_str()?.as_bytes()).ok()?;
        let px = miniz_oxide::inflate::decompress_to_vec_with_limit(&z, n).ok()?;
        (px.len() == n).then(|| Arc::new(px))
    };
    if let Some(p) = v.get("pad").and_then(dec) {
        m.pad = p;
    }
    if let Some(list) = v.get("slots").and_then(Value::as_array) {
        m.slots = list.iter().filter_map(dec).take(SLOTS).collect();
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hue(c: [f32; 3]) -> f32 {
        crate::shell::tools::rgb_to_hsv([c[0], c[1], c[2], 1.0])[0]
    }

    #[test]
    fn blue_and_yellow_mixed_on_the_pad_make_green() {
        let mut m = Mixer::default();
        let (blue, yellow) = ([0.1, 0.25, 0.85], [1.0, 0.88, 0.2]);
        // yellow dabbed into blue: green
        m.stroke(60.0, 75.0, true, blue);
        m.stroke(60.0, 75.0, true, yellow);
        let mid = m.colour_at(60.0, 75.0).expect("paint");
        let h = hue(mid);
        assert!((75.0..=175.0).contains(&h), "green: {mid:?} (hue {h})");
        assert!(mid[1] > mid[0] && mid[1] > mid[2], "{mid:?}");
        // two blobs side by side, blended across where they meet: in-between greens
        m.stroke(160.0, 75.0, true, blue);
        m.stroke(200.0, 75.0, true, yellow);
        m.mode = 1;
        for pass in 0..4 {
            let (from, step) = if pass % 2 == 0 {
                (165.0, 2.5)
            } else {
                (195.0, -2.5)
            };
            m.stroke(from, 75.0, true, blue);
            for k in 1..=12 {
                m.stroke(from + k as f32 * step, 75.0, false, blue);
            }
        }
        let between = m.colour_at(180.0, 75.0).expect("paint between");
        let h = hue(between);
        assert!((60.0..=210.0).contains(&h), "{between:?} (hue {h})");
        // where it wasn't blended, the colours are as they were
        assert!(hue(m.colour_at(150.0, 75.0).unwrap()) > 215.0);
        assert!(hue(m.colour_at(212.0, 75.0).unwrap()) < 60.0);
    }

    #[test]
    fn paint_over_paint_mixes_and_bare_pad_takes_the_colour() {
        let mut m = Mixer::default();
        assert!(m.is_empty());
        m.paint(50.0, 50.0, [1.0, 0.0, 0.0]);
        let c = m.colour_at(50.0, 50.0).unwrap();
        assert!(c[0] > 0.99 && c[1] < 0.01, "{c:?}");
        m.paint(50.0, 50.0, [1.0, 1.0, 1.0]);
        let pink = m.colour_at(50.0, 50.0).unwrap();
        assert!(pink[0] > 0.9 && pink[1] > 0.2, "{pink:?}");
        assert!(m.colour_at(5.0, 5.0).is_none(), "bare pad");
    }

    #[test]
    fn slots_and_the_project_keep_the_mix() {
        let mut m = Mixer::default();
        m.paint(30.0, 30.0, [0.2, 0.5, 0.9]);
        m.save_slot();
        m.clear();
        assert!(m.is_empty());
        m.load_slot(0);
        assert!(!m.is_empty());
        for _ in 0..5 {
            m.save_slot();
        }
        assert_eq!(m.slots.len(), SLOTS);
        let back = from_json(to_json(&m).as_ref(), false);
        assert_eq!(back.pad, m.pad);
        assert_eq!(back.slots.len(), SLOTS);
        m.keep = false;
        assert!(to_json(&m).is_none(), "not kept");
        assert!(from_json(Some(&json!({"width": 1, "height": 1})), true).is_empty());
    }
}
