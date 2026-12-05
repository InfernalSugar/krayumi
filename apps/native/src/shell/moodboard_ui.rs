//! The moodboard (View › Moodboard): a board of its own, over the canvas, for gathering
//! what a picture is going to be before drawing it: reference pictures, notes and colour
//! chips, anywhere, at any size. Drop picture files on it, paste one (Ctrl+V), or Add
//! pictures…; drag to move, the corner to size, empty space to pan, the wheel to zoom.
//! A picture can be flipped and shown grey; Pick colours takes a colour from any picture
//! (or chip) into the one you paint with.
//!
//! It's kept in the project: each picture once, as a reference picture (`references/`,
//! by its hash: the Reference panel has it too), and where everything is on the board in
//! the manifest's `extra.moodboard`. Never part of the drawing or its exports.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::{alpha, hex};
use krayumi_ui::ui::{Frame, Kind, Rect, id};
use serde::{Deserialize, Serialize};

use crate::shell::kit;
use crate::state::State;

/// View's item (✓ while it's open).
pub const ITEM: &str = "Moodboard";
/// The most things a board keeps.
pub const MAX_ITEMS: usize = 300;
/// A picture's longest side on the board when it arrives (board units).
const NEW_PIC: f32 = 280.0;
/// The pictures as the board draws them: at most this many pixels a side.
const SHOWN: u32 = 360;
const BAR_H: f32 = 56.0;
const HANDLE: f32 = 16.0;
const NOTE_BG: [f32; 4] = hex(0xFFE98A);
const ACCENT: [f32; 4] = hex(0xE8492F);

/// One thing on the board, in board units (its top-left and size).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// "picture", "note" or "chip"
    pub kind: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// a picture's file among the reference pictures
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    /// a note's text
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// a chip's colour (straight RGB, 0 to 1)
    #[serde(default)]
    pub colour: [f32; 3],
    #[serde(default)]
    pub flip: bool,
    #[serde(default)]
    pub grey: bool,
}

/// What's dragged on the board.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    /// the board: where the pointer was
    Pan(f32, f32),
    /// an item, grabbed this far from its top-left (board units)
    Move(usize, f32, f32),
    /// an item's corner
    Size(usize),
}

/// The board: what's on it and its view (kept), and what's going on (not kept).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Board {
    pub items: Vec<Item>,
    /// screen px per board unit, and where the board's origin is from the area's centre
    pub zoom: f32,
    pub pan: (f32, f32),
    pub open: bool,
    pub sel: Option<usize>,
    pub pick: bool,
    drag: Option<Drag>,
    /// Add pictures… asked: how many reference pictures there were (new ones go on)
    pub adding: Option<usize>,
    /// where the next picture goes (board units)
    pub next_at: Option<(f32, f32)>,
    /// colours picked from it so far (practice checks it)
    pub picks: u32,
    /// the row new things go in: where it starts, and its tallest so far
    row: Option<f32>,
    row_h: f32,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    items: Vec<Item>,
    zoom: f32,
    pan: (f32, f32),
}

impl Board {
    /// An empty board, open or not (a new project's).
    pub fn empty(open: bool) -> Board {
        Board {
            open,
            ..Default::default()
        }
    }

    fn zoom(&self) -> f32 {
        if self.zoom > 0.0 { self.zoom } else { 1.0 }
    }
}

/// The board as the project file keeps it.
pub fn to_json(b: &Board) -> serde_json::Value {
    serde_json::to_value(Kept {
        items: b.items.clone(),
        zoom: b.zoom(),
        pan: b.pan,
    })
    .unwrap_or(serde_json::Value::Null)
}

/// The board a project file kept (nothing: an empty one).
pub fn from_json(v: Option<&serde_json::Value>) -> Board {
    let Some(k) = v.and_then(|v| serde_json::from_value::<Kept>(v.clone()).ok()) else {
        return Board::default();
    };
    let items = k
        .items
        .into_iter()
        .filter(|i| ["picture", "note", "chip"].contains(&i.kind.as_str()))
        .filter(|i| i.w.is_finite() && i.h.is_finite() && i.w > 0.0 && i.h > 0.0)
        .take(MAX_ITEMS)
        .map(|mut i| {
            i.text = i.text.chars().take(2000).collect();
            i
        })
        .collect();
    Board {
        items,
        zoom: k.zoom.clamp(0.05, 8.0),
        pan: k.pan,
        ..Default::default()
    }
}

/// Board point → screen, in `area`.
fn to_screen(b: &Board, area: Rect, x: f32, y: f32) -> (f32, f32) {
    let z = b.zoom();
    (
        area.x + area.w / 2.0 + b.pan.0 + x * z,
        area.y + area.h / 2.0 + b.pan.1 + y * z,
    )
}

fn to_board(b: &Board, area: Rect, sx: f32, sy: f32) -> (f32, f32) {
    let z = b.zoom();
    (
        (sx - area.x - area.w / 2.0 - b.pan.0) / z,
        (sy - area.y - area.h / 2.0 - b.pan.1) / z,
    )
}

fn item_rect(b: &Board, area: Rect, i: &Item) -> Rect {
    let (x, y) = to_screen(b, area, i.x, i.y);
    let z = b.zoom();
    Rect::new(x, y, i.w * z, i.h * z)
}

/// Where a new thing goes: beside the last one added, or the view's middle.
fn place_new(b: &mut Board, w: f32, h: f32) -> (f32, f32) {
    let at = b.next_at.unwrap_or_else(|| {
        let z = b.zoom();
        (-b.pan.0 / z - w / 2.0, -b.pan.1 / z - h / 2.0)
    });
    // (a row at most about four pictures wide, then the next under it)
    let row0 = b.row.unwrap_or(at.0);
    b.row = Some(row0);
    let tall = b.row_h.max(h);
    if at.0 + w + 24.0 > row0 + 1300.0 {
        b.next_at = Some((row0, at.1 + tall + 24.0));
        b.row_h = 0.0;
    } else {
        b.next_at = Some((at.0 + w + 24.0, at.1));
        b.row_h = tall;
    }
    at
}

/// The view that shows everything on the board in `area`.
pub fn fit_all(b: &mut Board, area: Rect) {
    if b.items.is_empty() {
        b.zoom = 1.0;
        b.pan = (0.0, 0.0);
        return;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for i in &b.items {
        x0 = x0.min(i.x);
        y0 = y0.min(i.y);
        x1 = x1.max(i.x + i.w);
        y1 = y1.max(i.y + i.h);
    }
    let m = 48.0;
    let z = ((area.w - 2.0 * m).max(40.0) / (x1 - x0).max(1.0))
        .min((area.h - 2.0 * m - 64.0).max(40.0) / (y1 - y0).max(1.0))
        .clamp(0.05, 2.0);
    b.zoom = z;
    b.pan = (-(x0 + x1) / 2.0 * z, -(y0 + y1) / 2.0 * z - 24.0);
}

/// Puts reference picture `file` (`w` × `h` pixels) on the board.
pub fn add_picture(b: &mut Board, file: &str, w: u32, h: u32) {
    if b.items.len() >= MAX_ITEMS {
        return;
    }
    let k = NEW_PIC / w.max(h).max(1) as f32;
    let (iw, ih) = (w as f32 * k, h as f32 * k);
    let (x, y) = place_new(b, iw, ih);
    b.items.push(Item {
        kind: "picture".into(),
        x,
        y,
        w: iw,
        h: ih,
        file: file.into(),
        text: String::new(),
        colour: [0.0; 3],
        flip: false,
        grey: false,
    });
    b.sel = Some(b.items.len() - 1);
}

pub fn add_note(b: &mut Board) {
    if b.items.len() >= MAX_ITEMS {
        return;
    }
    let (x, y) = place_new(b, 200.0, 140.0);
    b.items.push(Item {
        kind: "note".into(),
        x,
        y,
        w: 200.0,
        h: 140.0,
        file: String::new(),
        text: String::new(),
        colour: [0.0; 3],
        flip: false,
        grey: false,
    });
    b.sel = Some(b.items.len() - 1);
}

pub fn add_chip(b: &mut Board, c: [f32; 3]) {
    if b.items.len() >= MAX_ITEMS {
        return;
    }
    let (x, y) = place_new(b, 96.0, 96.0);
    b.items.push(Item {
        kind: "chip".into(),
        x,
        y,
        w: 96.0,
        h: 96.0,
        file: String::new(),
        text: String::new(),
        colour: c,
        flip: false,
        grey: false,
    });
    b.sel = Some(b.items.len() - 1);
}

/// Picture bytes dropped or pasted on the open board: kept as a reference picture (once:
/// the same bytes again are the same picture) and put on the board.
pub fn take_picture(s: &mut State, name: &str, bytes: Vec<u8>) -> Result<(), String> {
    let before = s.tooling.refs.pics.len();
    s.tooling.refs.add(name, bytes.clone())?;
    let pic = if s.tooling.refs.pics.len() > before {
        s.tooling.refs.pics.last().cloned()
    } else {
        crate::shell::refs::read(name, None, bytes).and_then(|p| {
            s.tooling
                .refs
                .pics
                .iter()
                .find(|q| q.file == p.file)
                .cloned()
        })
    };
    if let Some(p) = pic {
        add_picture(&mut s.board, &p.file, p.w, p.h);
        s.project.unsaved = true;
    }
    Ok(())
}

/// Files dropped while the board is open: the pictures go on it. Whether it took them.
pub fn dropped(s: &mut State, paths: &[std::path::PathBuf]) -> bool {
    if !s.board.open {
        return false;
    }
    let mut any = false;
    for p in paths {
        let ext = p
            .extension()
            .map(|x| x.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if !["png", "jpg", "jpeg", "webp", "gif", "bmp"].contains(&ext.as_str()) {
            continue;
        }
        let name = p
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        match std::fs::read(p) {
            Ok(bytes) => match take_picture(s, &name, bytes) {
                Ok(()) => any = true,
                Err(why) => s.project.note = why,
            },
            Err(err) => s.project.note = format!("Couldn’t read {name}: {err}"),
        }
    }
    any
}

/// A picture as the board shows it (small, maybe grey and mirrored), made once.
fn shown(pic: &crate::shell::refs::RefPic, grey: bool, flip: bool) -> (u32, u32, Arc<Vec<u8>>) {
    type Cache = Mutex<HashMap<(String, bool, bool), (u32, u32, Arc<Vec<u8>>)>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let key = (pic.file.clone(), grey, flip);
    let cache = CACHE.get_or_init(Default::default);
    if let Some(v) = cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
        return v;
    }
    let src = match (grey, flip) {
        (false, false) => &pic.rgba,
        (true, false) => &pic.grey,
        (false, true) => &pic.rgba_flip,
        (true, true) => &pic.grey_flip,
    };
    let (w, h) = (pic.w, pic.h);
    let v = if w.max(h) <= SHOWN {
        (w, h, src.clone())
    } else {
        let k = w.max(h).div_ceil(SHOWN);
        let (tw, th) = (w.div_ceil(k), h.div_ceil(k));
        let mut out = vec![0u8; (tw * th * 4) as usize];
        for y in 0..th {
            for x in 0..tw {
                let (sx, sy) = ((x * k).min(w - 1), (y * k).min(h - 1));
                let i = ((sy * w + sx) * 4) as usize;
                let o = ((y * tw + x) * 4) as usize;
                out[o..o + 4].copy_from_slice(&src[i..i + 4]);
            }
        }
        (tw, th, Arc::new(out))
    };
    if let Ok(mut c) = cache.lock() {
        if c.len() > 600 {
            c.clear();
        }
        c.insert(key, v.clone());
    }
    v
}

/// The colour of a picture at (u, v) (0 to 1 across it, as it shows: mirrored too).
fn colour_at(pic: &crate::shell::refs::RefPic, u: f32, v: f32, flip: bool, grey: bool) -> [f32; 3] {
    let u = if flip { 1.0 - u } else { u };
    let x = ((u * pic.w as f32) as u32).min(pic.w - 1);
    let y = ((v * pic.h as f32) as u32).min(pic.h - 1);
    let src = if grey { &pic.grey } else { &pic.rgba };
    let i = ((y * pic.w + x) * 4) as usize;
    [
        src[i] as f32 / 255.0,
        src[i + 1] as f32 / 255.0,
        src[i + 2] as f32 / 255.0,
    ]
}

fn hex_of(c: [f32; 3]) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02X}{:02X}{:02X}", b(c[0]), b(c[1]), b(c[2]))
}

/// Toggles the board.
pub fn toggle(s: &mut State) {
    s.board.open = !s.board.open;
    s.board.drag = None;
    s.board.pick = false;
}

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    if !s.board.open || s.home.shown {
        return;
    }
    // new reference pictures from Add pictures…: on the board
    if let Some(before) = s.board.adding
        && s.tooling.refs.pics.len() > before
    {
        let new: Vec<_> = s.tooling.refs.pics[before..]
            .iter()
            .map(|p| (p.file.clone(), p.w, p.h))
            .collect();
        for (file, w, h) in new {
            add_picture(&mut s.board, &file, w, h);
        }
        s.board.adding = None;
        s.project.unsaved = true;
    }
    let rect = card;
    let area = Rect::new(rect.x, rect.y + BAR_H, rect.w, rect.h - BAR_H);
    let pics: HashMap<String, crate::shell::refs::RefPic> = s
        .tooling
        .refs
        .pics
        .iter()
        .map(|p| (p.file.clone(), p.clone()))
        .collect();
    let mut changed = false;
    let mut close = false;
    let mut add = false;
    let mut from_refs = false;
    let mut note = false;
    let mut chip = false;
    let mut fit = false;
    let mut picked: Option<[f32; 3]> = None;
    let mut remove: Option<usize> = None;
    let mut front: Option<usize> = None;
    let colour = [s.colour[0], s.colour[1], s.colour[2]];
    let ref_count = s.tooling.refs.pics.len();
    let on_board = |file: &str, b: &Board| b.items.iter().any(|i| i.file == file);
    let not_on: usize = s
        .tooling
        .refs
        .pics
        .iter()
        .filter(|p| !on_board(&p.file, &s.board))
        .count();
    let b = &mut s.board;
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
        f.name_rect("moodboard", rect);
        let desk = krayumi_ui::theme::current().desk;
        f.put(Quad::rect(rect.x, rect.y, rect.w, rect.h, t.card).radius(24.0).shadow(16.0));
        f.put(Quad::rect(area.x + 8.0, area.y, area.w - 16.0, area.h - 8.0, desk).radius(18.0));
        // the top bar
        f.row_in(
            Rect::new(rect.x + 16.0, rect.y + 8.0, rect.w - 32.0, BAR_H - 12.0),
            8.0,
            |f| {
                let h = f.lay_out(ITEM, &Style::display(18.0, t.ink).weight(800), None);
                let r = f.alloc(h.width + 8.0, BAR_H - 12.0);
                f.put_text(&h, r.x, r.y + (r.h - h.height) / 2.0);
                if f.button("board/add", "Add pictures…", Kind::Secondary).clicked {
                    add = true;
                }
                if not_on > 0
                    && f.button("board/refs", &format!("The reference pictures ({not_on})"), Kind::Ghost)
                        .clicked
                {
                    from_refs = true;
                }
                if f.button("board/note", "Note", Kind::Ghost).clicked {
                    note = true;
                }
                if f.button("board/chip", "Colour chip", Kind::Ghost).clicked {
                    chip = true;
                }
                if !b.items.is_empty() && f.button("board/fit", "Fit", Kind::Ghost).clicked {
                    fit = true;
                }
                let pk = if b.pick { Kind::Primary } else { Kind::Ghost };
                if f.button("board/pick", "Pick colours", pk).clicked {
                    b.pick = !b.pick;
                }
                if f.button("board/close", "Done", Kind::Primary).clicked {
                    close = true;
                }
            },
        );
        let clip = [area.x + 8.0, area.y, area.right() - 8.0, area.bottom() - 8.0];
        let mark = f.here();
        // what's on it, back to front
        for (i, it) in b.items.iter().enumerate() {
            let r = item_rect(b, area, it);
            if r.right() < area.x || r.x > area.right() || r.bottom() < area.y || r.y > area.bottom() {
                continue;
            }
            match it.kind.as_str() {
                "picture" => match pics.get(&it.file) {
                    Some(p) => {
                        let (w, h, px) = shown(p, it.grey, it.flip);
                        let key = format!("board/{}/{}/{}", it.file, it.grey as u8, it.flip as u8);
                        f.put(Quad::rect(r.x + 2.0, r.y + 4.0, r.w, r.h, alpha(t.ink, 0.16)).radius(4.0).shadow(8.0));
                        f.picture_kept(&key, w, h, &px, r);
                    }
                    None => {
                        f.put(Quad::rect(r.x, r.y, r.w, r.h, kit::well()).radius(6.0));
                        let l = f.lay_out("Picture missing", &Style::body(12.0, kit::subtle()), None);
                        f.put_text(&l, r.x + 8.0, r.y + 8.0);
                    }
                },
                "note" => {
                    f.put(Quad::rect(r.x, r.y, r.w, r.h, NOTE_BG).radius(10.0).shadow(6.0));
                    let size = (14.0 * b.zoom()).clamp(6.0, 40.0);
                    let text = if it.text.is_empty() { "A note…" } else { &it.text };
                    let fg = if it.text.is_empty() { alpha(t.ink, 0.45) } else { hex(0x16161A) };
                    let pad = 10.0 * b.zoom();
                    let l = f.lay_out(text, &Style::body(size, fg).weight(600), Some((r.w - 2.0 * pad).max(8.0)));
                    f.put_text(&l, r.x + pad, r.y + pad);
                }
                _ => {
                    let c = it.colour;
                    f.put(Quad::rect(r.x, r.y, r.w, r.h, [c[0], c[1], c[2], 1.0]).radius(14.0).border(1.0, t.line));
                    let lum = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
                    let fg = if lum > 0.55 { hex(0x16161A) } else { [1.0; 4] };
                    let size = (12.0 * b.zoom()).clamp(6.0, 30.0);
                    let l = f.lay_out(&hex_of(c), &Style::body(size, fg).weight(700), None);
                    if l.width < r.w - 8.0 {
                        f.put_text(&l, r.x + (r.w - l.width) / 2.0, r.bottom() - l.height - 8.0);
                    }
                }
            }
            if b.sel == Some(i) {
                f.put(Quad::rect(r.x - 3.0, r.y - 3.0, r.w + 6.0, r.h + 6.0, [0.0; 4]).radius(8.0).border(2.0, ACCENT));
                f.put(Quad::rect(r.right() - HANDLE / 2.0, r.bottom() - HANDLE / 2.0, HANDLE, HANDLE, ACCENT).radius(HANDLE / 2.0));
            }
        }
        f.clip_from(mark, Rect::new(clip[0], clip[1], clip[2] - clip[0], clip[3] - clip[1]));
        if b.items.is_empty() {
            let l = f.lay_out(
                "Drop pictures here, paste one (Ctrl+V), or press Add pictures…. Notes and colour chips go anywhere.",
                &Style::body(14.0, kit::subtle()).weight(600),
                Some(420.0),
            );
            f.put_text(&l, area.x + (area.w - l.width) / 2.0, area.y + (area.h - l.height) / 2.0);
        }
        // the pointer on the board (the selected thing's bar is over it: not there)
        let bar = Rect::new(area.x + (area.w - 640.0).max(0.0) / 2.0, area.bottom() - 64.0, area.w.min(640.0), 48.0);
        let p = f.pointer();
        let res = f.interact(id("board/area"), area);
        let over_bar = b.sel.is_some() && bar.contains(p.x, p.y);
        if res.hovered && p.scroll != 0.0 && !over_bar {
            let k = (1.0 - p.scroll * 0.0015).clamp(0.5, 2.0);
            let before = to_board(b, area, p.x, p.y);
            b.zoom = (b.zoom() * k).clamp(0.05, 8.0);
            let now = to_screen(b, area, before.0, before.1);
            b.pan.0 += p.x - now.0;
            b.pan.1 += p.y - now.1;
            changed = true;
        }
        if p.pressed && res.held && !over_bar {
            let hit = b.items.iter().enumerate().rev().find_map(|(i, it)| {
                let r = item_rect(b, area, it);
                let corner = Rect::new(r.right() - HANDLE, r.bottom() - HANDLE, HANDLE * 1.5, HANDLE * 1.5);
                if b.sel == Some(i) && corner.contains(p.x, p.y) {
                    Some((i, true))
                } else {
                    r.contains(p.x, p.y).then_some((i, false))
                }
            });
            b.drag = match hit {
                Some((i, _)) if b.pick => {
                    let it = &b.items[i];
                    let r = item_rect(b, area, it);
                    picked = match it.kind.as_str() {
                        "picture" => pics.get(&it.file).map(|pic| {
                            colour_at(pic, (p.x - r.x) / r.w, (p.y - r.y) / r.h, it.flip, it.grey)
                        }),
                        "chip" => Some(it.colour),
                        _ => None,
                    };
                    None
                }
                Some((i, true)) => Some(Drag::Size(i)),
                Some((i, false)) => {
                    b.sel = Some(i);
                    let at = to_board(b, area, p.x, p.y);
                    Some(Drag::Move(i, at.0 - b.items[i].x, at.1 - b.items[i].y))
                }
                None => {
                    b.sel = None;
                    Some(Drag::Pan(p.x, p.y))
                }
            };
        } else if p.down && res.held {
            match b.drag {
                Some(Drag::Pan(x, y)) => {
                    b.pan.0 += p.x - x;
                    b.pan.1 += p.y - y;
                    b.drag = Some(Drag::Pan(p.x, p.y));
                    changed = true;
                }
                Some(Drag::Move(i, gx, gy)) if i < b.items.len() => {
                    let at = to_board(b, area, p.x, p.y);
                    b.items[i].x = at.0 - gx;
                    b.items[i].y = at.1 - gy;
                    changed = true;
                }
                Some(Drag::Size(i)) if i < b.items.len() => {
                    let at = to_board(b, area, p.x, p.y);
                    let it = &mut b.items[i];
                    let w = (at.0 - it.x).max(24.0);
                    if it.kind == "picture" {
                        // (a picture keeps its shape)
                        let k = w / it.w;
                        it.w = w;
                        it.h *= k;
                    } else {
                        it.w = w;
                        it.h = (at.1 - it.y).max(24.0);
                    }
                    changed = true;
                }
                _ => {}
            }
        } else if !p.down {
            b.drag = None;
        }
        // the selected thing's bar
        if let Some(i) = b.sel.filter(|&i| i < b.items.len()) {
            f.block(bar);
            f.put(Quad::rect(bar.x, bar.y, bar.w, bar.h, t.card).radius(24.0).shadow(12.0));
            f.row_in(bar.inset(6.0), 6.0, |f| {
                let it = &mut b.items[i];
                match it.kind.as_str() {
                    "picture" => {
                        if f.button("board/flip", "Flip", Kind::Ghost).clicked {
                            it.flip = !it.flip;
                            changed = true;
                        }
                        let g = if it.grey { "Colour" } else { "Grey" };
                        if f.button("board/grey", g, Kind::Ghost).clicked {
                            it.grey = !it.grey;
                            changed = true;
                        }
                    }
                    "note" => {
                        let before = it.text.clone();
                        f.text_field("board/note-text", &mut it.text, "Write the note…", (bar.w - 260.0).max(120.0));
                        changed |= it.text != before;
                    }
                    _ => {
                        if f.button("board/use", "Paint with it", Kind::Secondary).clicked {
                            picked = Some(it.colour);
                        }
                    }
                }
                if f.button("board/front", "To the front", Kind::Ghost).clicked {
                    front = Some(i);
                }
                if f.button("board/remove", "Remove", Kind::Ghost).clicked {
                    remove = Some(i);
                }
            });
        }
    });
    let b = &mut s.board;
    // Delete takes the selected thing off (not while typing its note)
    if let Some(i) = b.sel
        && !f.typing()
        && (f.take_key("Delete", false) || f.take_key("BackSpace", false))
    {
        remove = Some(i);
    }
    if f.take_key("Escape", false) {
        if b.pick {
            b.pick = false;
        } else {
            close = true;
        }
    }
    if let Some(i) = front
        && i < b.items.len()
    {
        let it = b.items.remove(i);
        b.items.push(it);
        b.sel = Some(b.items.len() - 1);
        changed = true;
    }
    if let Some(i) = remove
        && i < b.items.len()
    {
        b.items.remove(i);
        b.sel = None;
        changed = true;
    }
    if note {
        add_note(b);
        changed = true;
    }
    if chip {
        add_chip(b, colour);
        changed = true;
    }
    if from_refs {
        let new: Vec<_> = s
            .tooling
            .refs
            .pics
            .iter()
            .filter(|p| !s.board.items.iter().any(|i| i.file == p.file))
            .map(|p| (p.file.clone(), p.w, p.h))
            .collect();
        for (file, w, h) in new {
            add_picture(&mut s.board, &file, w, h);
        }
        changed = true;
    }
    if add {
        s.board.adding = Some(ref_count);
        s.actions.push(crate::state::Action::File(
            crate::shell::engine::files::REF_ADD.into(),
        ));
    }
    if let Some(c) = picked {
        s.colour = [c[0], c[1], c[2], 1.0];
        s.colour_name = hex_of(c);
        s.board.pick = false;
        s.board.picks = s.board.picks.wrapping_add(1);
    }
    if fit {
        fit_all(&mut s.board, area);
    }
    if changed {
        s.project.unsaved = true;
    }
    if close {
        toggle(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32, c: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba(c));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_picture_dropped_on_the_board_is_kept_once() {
        let mut s = State::blank(Default::default());
        s.board.open = true;
        let bytes = png(64, 32, [200, 40, 30, 255]);
        take_picture(&mut s, "red.png", bytes.clone()).unwrap();
        take_picture(&mut s, "red again.png", bytes).unwrap();
        assert_eq!(s.tooling.refs.pics.len(), 1, "the same picture once");
        assert_eq!(s.board.items.len(), 2, "on the board twice");
        let it = &s.board.items[0];
        assert_eq!(it.kind, "picture");
        assert!((it.w / it.h - 2.0).abs() < 0.01, "its shape kept");
        assert!(s.project.unsaved);
    }

    #[test]
    fn the_board_goes_round_through_the_file() {
        let mut b = Board::default();
        add_picture(&mut b, "abc.png", 100, 50);
        add_note(&mut b);
        b.items[1].text = "Warm light from the left".into();
        add_chip(&mut b, [0.9, 0.3, 0.2]);
        b.items[0].flip = true;
        b.zoom = 1.5;
        b.pan = (10.0, -20.0);
        let back = from_json(Some(&to_json(&b)));
        assert_eq!(back.items, b.items);
        assert_eq!(back.zoom, 1.5);
        assert_eq!(back.pan, (10.0, -20.0));
        // damaged: nothing silly comes back
        let bad = serde_json::json!({"items": [{"kind": "rocket", "x": 0, "y": 0, "w": 1, "h": 1}], "zoom": 1e9, "pan": [0, 0]});
        let back = from_json(Some(&bad));
        assert!(back.items.is_empty());
        assert_eq!(back.zoom, 8.0);
    }

    #[test]
    fn a_colour_comes_from_where_the_picture_is_clicked() {
        let mut s = State::blank(Default::default());
        let mut img = image::RgbaImage::from_pixel(10, 10, image::Rgba([0, 0, 255, 255]));
        for y in 0..10 {
            for x in 0..5 {
                img.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
            }
        }
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        take_picture(&mut s, "half.png", out.into_inner()).unwrap();
        let pic = &s.tooling.refs.pics[0];
        assert_eq!(colour_at(pic, 0.2, 0.5, false, false), [1.0, 0.0, 0.0]);
        assert_eq!(colour_at(pic, 0.8, 0.5, false, false), [0.0, 0.0, 1.0]);
        // mirrored: the other side
        assert_eq!(colour_at(pic, 0.2, 0.5, true, false), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn fit_shows_everything() {
        let mut b = Board::default();
        for _ in 0..9 {
            add_picture(&mut b, "a.png", 300, 200);
        }
        let area = Rect::new(0.0, 0.0, 1000.0, 700.0);
        fit_all(&mut b, area);
        for i in &b.items {
            let r = item_rect(&b, area, i);
            assert!(
                r.x >= 0.0 && r.right() <= 1000.0 && r.y >= 0.0 && r.bottom() <= 700.0,
                "{r:?}"
            );
        }
        // (rows: not all nine in one line)
        assert!(b.items.iter().any(|i| i.y > b.items[0].y));
    }

    #[test]
    fn new_things_go_beside_each_other() {
        let mut b = Board::default();
        add_note(&mut b);
        add_note(&mut b);
        assert!(b.items[1].x >= b.items[0].x + b.items[0].w);
    }
}
