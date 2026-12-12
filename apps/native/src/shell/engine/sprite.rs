//! Game sprites (S19-T15, #644): what pixel art for games needs beyond the pixels, kept
//! with the project (`extra.sprite`) and written into the sprite sheet's JSON the way
//! Aseprite writes it, which Godot's and Unity's importers read.
//!
//! - **Tags:** named frame ranges (an animation each: idle, run…) played forward, in
//!   reverse or ping-pong; shown on the timeline's ruler; the sheet's `meta.frameTags`.
//! - **Slices:** named rectangles (a hit box, a button), each optionally 9-slice (the
//!   middle part that stretches); outlined on the canvas; the sheet's `meta.slices`.
//! - **Tilemaps:** a tilemap layer is painted with tiles from its tileset on a grid. Each
//!   cell holds a tile, flipped or turned as wanted. Painting on the layer with the pixel
//!   pencil edits the tile itself, so **every cell using it changes too**; painting an
//!   empty cell makes a new tile. Exported as the tileset's PNG and a Tiled map (`.tmj`)
//!   beside the sheet.
//!
//! A tilemap's cells use Tiled's numbering: 0 empty, else the tile's number + 1, with the
//! top three bits flipped across ([`FLIP_X`]), down ([`FLIP_Y`]) and diagonally
//! ([`FLIP_D`]).

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Engine;
use crate::state::State;

pub const FLIP_X: u32 = 0x8000_0000;
pub const FLIP_Y: u32 = 0x4000_0000;
pub const FLIP_D: u32 = 0x2000_0000;
const FLAGS: u32 = FLIP_X | FLIP_Y | FLIP_D;

/// The card's item (View menu) and its actions:
/// "Sprite: tag <from> <to> <name>", "Sprite: tag-dir <i> <0|1|2>", "Sprite: tag-del <i>",
/// "Sprite: slice <name>" (from the selection, else the canvas), "Sprite: nine <i> <l> <t> <r> <b>",
/// "Sprite: slice-del <i>", "Sprite: tilemap <size>", "Sprite: tile <i>",
/// "Sprite: flip x|y|turn", "Sprite: place on|off", "Sprite: close".
pub const OPEN: &str = "Game sprite: tags, slices, tiles…";
pub const PREFIX: &str = "Sprite: ";
pub const CLOSE: &str = "Sprite: close";
/// Place tiles on and off (spelt out: practice checks look for it).
pub const PLACE_ON: &str = "Sprite: place on";
pub const PLACE_OFF: &str = "Sprite: place off";
/// The tile sizes offered for a new tilemap (px, square).
pub const TILE_SIZES: [u32; 4] = [8, 16, 32, 64];
/// The ways a tag plays (Aseprite's names).
pub const DIRECTIONS: [&str; 3] = ["forward", "reverse", "pingpong"];

/// A named frame range (0-based, inclusive).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tag {
    pub name: String,
    pub from: u32,
    pub to: u32,
    /// [`DIRECTIONS`]' index
    pub dir: u8,
}

impl Default for Tag {
    fn default() -> Self {
        Tag {
            name: "Tag".into(),
            from: 0,
            to: 0,
            dir: 0,
        }
    }
}

/// A named rectangle (canvas pixels: x, y, w, h), and its 9-slice middle (inside it: x,
/// y, w, h from its corner), if any.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Slice {
    pub name: String,
    pub rect: [u32; 4],
    pub nine: Option<[u32; 4]>,
}

/// A tilemap layer's grid and tileset.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TileMap {
    /// the painter's layer id
    pub layer: u32,
    pub tw: u32,
    pub th: u32,
    pub cols: u32,
    pub rows: u32,
    /// `cols × rows`, row by row (Tiled's numbering)
    pub cells: Vec<u32>,
    /// each tile's pixels (straight RGBA, `tw × th`)
    pub tiles: Vec<Vec<u8>>,
}

/// The project's sprite data, and the card's state (in [`State::sprite`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sprite {
    pub tags: Vec<Tag>,
    pub slices: Vec<Slice>,
    pub maps: Vec<TileMap>,
    /// the card is open, and its tab (0 tags, 1 slices, 2 tiles)
    pub open: bool,
    pub tab: usize,
    /// the tile placed, and its flips
    pub tile: u32,
    pub flags: u32,
    /// clicks on a tilemap layer place the tile (else the pencil edits tiles)
    pub placing: bool,
    /// the tilemaps after each step (`history_done` then), so undo and redo bring them back
    history: Vec<(usize, Vec<TileMap>)>,
    seen: usize,
    /// a drag placing tiles: the layer's pixels before it
    pub(crate) drag: Option<(u32, Vec<u8>)>,
}

/// Where tile pixel (u, v) shows in a cell flipped `flags`: the cell's pixel (x, y) reads
/// the tile at the place this returns (Tiled's order: diagonal, then across, then down).
pub fn tile_xy(x: u32, y: u32, tw: u32, th: u32, flags: u32) -> (u32, u32) {
    let (mut u, mut v) = (x, y);
    // (shown flipped across / down: read from the other side)
    let (w, h) = if flags & FLIP_D != 0 {
        (th, tw)
    } else {
        (tw, th)
    };
    if flags & FLIP_X != 0 {
        u = w - 1 - u;
    }
    if flags & FLIP_Y != 0 {
        v = h - 1 - v;
    }
    if flags & FLIP_D != 0 {
        std::mem::swap(&mut u, &mut v);
    }
    (u.min(tw - 1), v.min(th - 1))
}

/// The flips that show a tile turned a quarter clockwise more than `flags` does (square
/// tiles only): found by trying the eight.
pub fn turned(flags: u32, n: u32) -> u32 {
    let n = n.max(2);
    let shown = |f: u32| -> Vec<(u32, u32)> {
        (0..n)
            .flat_map(|y| (0..n).map(move |x| (x, y)))
            .map(|(x, y)| tile_xy(x, y, n, n, f))
            .collect()
    };
    let now = shown(flags & FLAGS);
    // (turned clockwise: the cell's (x, y) shows what (y, n-1-x) showed)
    let mut want = vec![(0, 0); (n * n) as usize];
    for y in 0..n {
        for x in 0..n {
            want[(y * n + x) as usize] = now[((n - 1 - x) * n + y) as usize];
        }
    }
    (0..8u32)
        .map(|k| {
            (if k & 1 != 0 { FLIP_X } else { 0 })
                | (if k & 2 != 0 { FLIP_Y } else { 0 })
                | (if k & 4 != 0 { FLIP_D } else { 0 })
        })
        .find(|f| shown(*f) == want)
        .unwrap_or(flags & FLAGS)
}

impl TileMap {
    pub fn new(layer: u32, tile: u32, canvas: (u32, u32)) -> TileMap {
        let t = tile.clamp(2, 256);
        let (cols, rows) = (canvas.0.div_ceil(t), canvas.1.div_ceil(t));
        TileMap {
            layer,
            tw: t,
            th: t,
            cols,
            rows,
            cells: vec![0; (cols * rows) as usize],
            tiles: Vec::new(),
        }
    }

    /// The cell at canvas pixel (x, y), if it's on the grid.
    pub fn cell_at(&self, x: f32, y: f32) -> Option<usize> {
        if x < 0.0 || y < 0.0 {
            return None;
        }
        let (c, r) = ((x as u32) / self.tw, (y as u32) / self.th);
        (c < self.cols && r < self.rows).then(|| (r * self.cols + c) as usize)
    }

    /// Cell `i`'s pixels as shown (RGBA, tw × th): its tile, flipped; see-through if empty.
    pub fn cell_pixels(&self, i: usize) -> Vec<u8> {
        let (tw, th) = (self.tw, self.th);
        let mut out = vec![0u8; (tw * th * 4) as usize];
        let v = self.cells.get(i).copied().unwrap_or(0);
        let Some(tile) = (v & !FLAGS)
            .checked_sub(1)
            .and_then(|t| self.tiles.get(t as usize))
        else {
            return out;
        };
        for y in 0..th {
            for x in 0..tw {
                let (u, w) = tile_xy(x, y, tw, th, v & FLAGS);
                let s = ((w * tw + u) * 4) as usize;
                let o = ((y * tw + x) * 4) as usize;
                out[o..o + 4].copy_from_slice(&tile[s..s + 4]);
            }
        }
        out
    }

    /// Cell `i` drawn into `layer` (RGBA, `cw` wide, the canvas's).
    pub fn draw_cell(&self, layer: &mut [u8], cw: u32, ch: u32, i: usize) {
        let px = self.cell_pixels(i);
        let (c, r) = (i as u32 % self.cols, i as u32 / self.cols);
        for y in 0..self.th {
            let cy = r * self.th + y;
            if cy >= ch {
                break;
            }
            for x in 0..self.tw {
                let cx = c * self.tw + x;
                if cx >= cw {
                    break;
                }
                let s = ((y * self.tw + x) * 4) as usize;
                let o = ((cy * cw + cx) * 4) as usize;
                layer[o..o + 4].copy_from_slice(&px[s..s + 4]);
            }
        }
    }

    /// Cell `i`'s pixels read from `layer` (RGBA, canvas `cw` × `ch`).
    fn read_cell(&self, layer: &[u8], cw: u32, ch: u32, i: usize) -> Vec<u8> {
        let mut out = vec![0u8; (self.tw * self.th * 4) as usize];
        let (c, r) = (i as u32 % self.cols, i as u32 / self.cols);
        for y in 0..self.th {
            let cy = r * self.th + y;
            for x in 0..self.tw {
                let cx = c * self.tw + x;
                if cx >= cw || cy >= ch {
                    continue;
                }
                let s = ((cy * cw + cx) * 4) as usize;
                let o = ((y * self.tw + x) * 4) as usize;
                out[o..o + 4].copy_from_slice(&layer[s..s + 4]);
            }
        }
        out
    }

    /// The cells painted in (`touched`) taken as edits to their tiles: a cell with a tile
    /// changes the tile (unflipped), so every cell using it is drawn again; an empty cell
    /// with paint in it gets a new tile. `layer` (the canvas's RGBA) is drawn again where
    /// it changes. Whether anything did.
    pub fn learn(&mut self, layer: &mut [u8], cw: u32, ch: u32, touched: &[usize]) -> bool {
        let (tw, th) = (self.tw, self.th);
        let mut changed_tiles: Vec<u32> = Vec::new();
        let mut changed = false;
        for &i in touched {
            if i >= self.cells.len() {
                continue;
            }
            let px = self.read_cell(layer, cw, ch, i);
            let v = self.cells[i];
            if v & !FLAGS == 0 {
                if px.chunks(4).any(|p| p[3] > 0) {
                    self.tiles.push(px);
                    self.cells[i] = self.tiles.len() as u32;
                    changed = true;
                }
                continue;
            }
            if px == self.cell_pixels(i) {
                continue;
            }
            let t = (v & !FLAGS) - 1;
            // (a tile already changed by another cell this time: that edit stands)
            if changed_tiles.contains(&t) {
                continue;
            }
            // (the cell's pixels put back into the tile, unflipped)
            let mut tile = self.tiles[t as usize].clone();
            for y in 0..th {
                for x in 0..tw {
                    let (u, w) = tile_xy(x, y, tw, th, v & FLAGS);
                    let s = ((y * tw + x) * 4) as usize;
                    let o = ((w * tw + u) * 4) as usize;
                    tile[o..o + 4].copy_from_slice(&px[s..s + 4]);
                }
            }
            self.tiles[t as usize] = tile;
            changed_tiles.push(t);
            changed = true;
        }
        if !changed_tiles.is_empty() {
            for i in 0..self.cells.len() {
                let v = self.cells[i];
                if v & !FLAGS != 0 && changed_tiles.contains(&((v & !FLAGS) - 1)) {
                    self.draw_cell(layer, cw, ch, i);
                }
            }
        }
        changed
    }

    /// How many cells use tile `t`.
    pub fn uses(&self, t: u32) -> usize {
        self.cells.iter().filter(|v| **v & !FLAGS == t + 1).count()
    }

    /// The tileset as one picture: the tiles in a row of up to 16 (RGBA, its size).
    pub fn tileset_picture(&self) -> (u32, u32, Vec<u8>) {
        let n = self.tiles.len().max(1) as u32;
        let cols = n.min(16);
        let rows = n.div_ceil(cols);
        let (w, h) = (cols * self.tw, rows * self.th);
        let mut out = vec![0u8; (w * h * 4) as usize];
        for (k, tile) in self.tiles.iter().enumerate() {
            let (cx, cy) = ((k as u32 % cols) * self.tw, (k as u32 / cols) * self.th);
            for y in 0..self.th {
                let s = ((y * self.tw) * 4) as usize;
                let o = (((cy + y) * w + cx) * 4) as usize;
                out[o..o + (self.tw * 4) as usize]
                    .copy_from_slice(&tile[s..s + (self.tw * 4) as usize]);
            }
        }
        (w, h, out)
    }

    /// A Tiled map (`.tmj`) of it: one tile layer, the tileset's picture `image`.
    pub fn tiled_json(&self, name: &str, image: &str) -> Value {
        let (iw, ih, _) = self.tileset_picture();
        json!({
            "type": "map",
            "version": "1.10",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "infinite": false,
            "width": self.cols,
            "height": self.rows,
            "tilewidth": self.tw,
            "tileheight": self.th,
            "nextlayerid": 2,
            "nextobjectid": 1,
            "layers": [{
                "id": 1,
                "type": "tilelayer",
                "name": name,
                "width": self.cols,
                "height": self.rows,
                "x": 0,
                "y": 0,
                "opacity": 1,
                "visible": true,
                "data": self.cells,
            }],
            "tilesets": [{
                "firstgid": 1,
                "name": name,
                "image": image,
                "imagewidth": iw,
                "imageheight": ih,
                "tilewidth": self.tw,
                "tileheight": self.th,
                "tilecount": self.tiles.len(),
                "columns": (iw / self.tw.max(1)),
                "margin": 0,
                "spacing": 0,
            }],
        })
    }
}

/// The tags as the sheet's `meta.frameTags` (none: one tag, the whole cut, `stem`).
pub fn frame_tags(sp: &Sprite, stem: &str, n: u32) -> Value {
    if sp.tags.is_empty() {
        return json!([{ "name": stem, "from": 0, "to": n.saturating_sub(1), "direction": "forward" }]);
    }
    Value::Array(
        sp.tags
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "from": t.from.min(n.saturating_sub(1)),
                    "to": t.to.min(n.saturating_sub(1)).max(t.from.min(n.saturating_sub(1))),
                    "direction": DIRECTIONS[(t.dir as usize).min(2)],
                    "color": "#000000ff",
                })
            })
            .collect(),
    )
}

/// The slices as the sheet's `meta.slices`, `k` times bigger (the sheet's scale).
pub fn slices_json(sp: &Sprite, k: u32) -> Value {
    Value::Array(
        sp.slices
            .iter()
            .map(|s| {
                let r = s.rect.map(|v| v * k);
                let mut key = json!({
                    "frame": 0,
                    "bounds": { "x": r[0], "y": r[1], "w": r[2], "h": r[3] },
                });
                if let Some(c) = s.nine {
                    let c = c.map(|v| v * k);
                    key["center"] = json!({ "x": c[0], "y": c[1], "w": c[2], "h": c[3] });
                }
                json!({ "name": s.name, "color": "#0000ffff", "keys": [key] })
            })
            .collect(),
    )
}

/// The tilemaps written beside the sheet `png`: each tileset as `<stem>-tiles-<n>.png` and
/// its map as `<stem>-map-<n>.tmj`. The files written.
pub fn write_tilemaps(
    sp: &Sprite,
    png: &std::path::Path,
    names: impl Fn(u32) -> String,
) -> Result<Vec<std::path::PathBuf>, String> {
    let stem = png
        .file_stem()
        .map(|x| x.to_string_lossy().to_string())
        .unwrap_or_else(|| "sprite".into());
    let dir = png.parent().unwrap_or(std::path::Path::new("."));
    let mut out = Vec::new();
    for (k, m) in sp.maps.iter().enumerate() {
        if m.tiles.is_empty() {
            continue;
        }
        let n = k + 1;
        let tiles = format!("{stem}-tiles-{n}.png");
        let (w, h, px) = m.tileset_picture();
        image::save_buffer(dir.join(&tiles), &px, w, h, image::ColorType::Rgba8)
            .map_err(|e| e.to_string())?;
        let map = dir.join(format!("{stem}-map-{n}.tmj"));
        let text = serde_json::to_string_pretty(&m.tiled_json(&names(m.layer), &tiles))
            .unwrap_or_default();
        std::fs::write(&map, text).map_err(|e| e.to_string())?;
        out.push(dir.join(tiles));
        out.push(map);
    }
    Ok(out)
}

/// The project's sprite data as the file keeps it (`extra.sprite`; layers by the file's
/// ids); None when there's none.
pub fn to_json(sp: &Sprite, fid: impl Fn(u32) -> Option<u32>) -> Option<Value> {
    use base64::Engine as _;
    if sp.tags.is_empty() && sp.slices.is_empty() && sp.maps.is_empty() {
        return None;
    }
    let b64 = base64::engine::general_purpose::STANDARD;
    let maps: Vec<Value> = sp
        .maps
        .iter()
        .filter_map(|m| {
            Some(json!({
                "layer": fid(m.layer)?,
                "tileWidth": m.tw,
                "tileHeight": m.th,
                "columns": m.cols,
                "rows": m.rows,
                "cells": m.cells,
                "tiles": m.tiles.iter().map(|t| b64.encode(t)).collect::<Vec<_>>(),
            }))
        })
        .collect();
    Some(json!({ "tags": sp.tags, "slices": sp.slices, "tilemaps": maps }))
}

/// The sprite data from the file (layers to the painter's ids; Aseprite's slices, as an
/// imported file keeps them, if there's no sprite data yet).
pub fn from_json(
    v: Option<&Value>,
    aseprite: Option<&Value>,
    pid: impl Fn(u32) -> Option<u32>,
) -> Sprite {
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::STANDARD;
    let mut sp = Sprite::default();
    if let Some(v) = v {
        sp.tags = v
            .get("tags")
            .and_then(|x| serde_json::from_value(x.clone()).ok())
            .unwrap_or_default();
        sp.slices = v
            .get("slices")
            .and_then(|x| serde_json::from_value(x.clone()).ok())
            .unwrap_or_default();
        for m in v
            .get("tilemaps")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let n = |k: &str| m.get(k).and_then(Value::as_u64).unwrap_or(0) as u32;
            let Some(layer) = pid(n("layer")) else {
                continue;
            };
            let (tw, th, cols, rows) = (n("tileWidth"), n("tileHeight"), n("columns"), n("rows"));
            if tw == 0 || th == 0 || tw > 256 || th > 256 || cols * rows > 1 << 20 {
                continue;
            }
            let mut cells: Vec<u32> = m
                .get("cells")
                .and_then(|x| serde_json::from_value(x.clone()).ok())
                .unwrap_or_default();
            cells.resize((cols * rows) as usize, 0);
            let tiles: Vec<Vec<u8>> = m
                .get("tiles")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|t| b64.decode(t.as_str()?).ok())
                .filter(|t| t.len() == (tw * th * 4) as usize)
                .collect();
            // (a cell naming a tile that isn't there: empty)
            for c in &mut cells {
                if (*c & !FLAGS) as usize > tiles.len() {
                    *c = 0;
                }
            }
            sp.maps.push(TileMap {
                layer,
                tw,
                th,
                cols,
                rows,
                cells,
                tiles,
            });
        }
    } else if let Some(a) = aseprite.and_then(Value::as_array) {
        for s in a {
            let name = s.get("name").and_then(Value::as_str).unwrap_or("Slice");
            let Some(k) = s
                .get("keys")
                .and_then(Value::as_array)
                .and_then(|k| k.first())
                .and_then(|k| k.as_array())
            else {
                continue;
            };
            let Some(b) = k.get(1).and_then(Value::as_array) else {
                continue;
            };
            let v: Vec<u32> = b
                .iter()
                .map(|x| x.as_i64().unwrap_or(0).max(0) as u32)
                .collect();
            if v.len() == 4 {
                sp.slices.push(Slice {
                    name: name.chars().take(60).collect(),
                    rect: [v[0], v[1], v[2], v[3]],
                    nine: None,
                });
            }
        }
    }
    sp
}

/// The tilemap of the layer `id`, if it's one.
pub fn map_of(s: &State, id: u32) -> Option<usize> {
    s.sprite.maps.iter().position(|m| m.layer == id)
}

/// After each step: the tilemaps kept for undo; after an undo or a redo, the tilemaps as
/// they were then.
pub fn tick(_e: &mut Engine, s: &mut State) {
    let now = s.tooling.history_done;
    if now == s.sprite.seen {
        return;
    }
    s.sprite.seen = now;
    if s.sprite.history.is_empty() {
        return;
    }
    if let Some((_, maps)) = s.sprite.history.iter().rev().find(|(k, _)| *k <= now) {
        s.sprite.maps = maps.clone();
    }
}

/// The tilemaps as they are now kept as the step `history_done` (later ones, undone, go).
fn remember(s: &mut State) {
    let now = s.tooling.history_done;
    s.sprite.history.retain(|(k, _)| *k < now);
    s.sprite.history.push((now, s.sprite.maps.clone()));
    // (the last 64 steps)
    let extra = s.sprite.history.len().saturating_sub(64);
    s.sprite.history.drain(..extra);
    s.sprite.seen = now;
}

/// The pixel pencil finished a stroke on a tilemap layer (its pixels in the layer now,
/// over `bounds`: x0, y0, x1, y1): the tiles learn the edit. Returns the layer's pixels
/// with every use of the edited tiles drawn again, if anything changed (the caller puts
/// them in place of the stroke, as one step).
pub fn after_stroke(e: &mut Engine, s: &mut State, bounds: [i32; 4]) -> Option<Vec<u8>> {
    let id = e.painter.active_layer();
    let mi = map_of(s, id)?;
    let (cw, ch) = (e.painter.width(), e.painter.height());
    let mut px = e.painter.layer_rgba(id);
    if px.len() != (cw * ch * 4) as usize {
        return None;
    }
    let m = &mut s.sprite.maps[mi];
    let (c0, r0) = (
        (bounds[0].max(0) as u32) / m.tw,
        (bounds[1].max(0) as u32) / m.th,
    );
    let (c1, r1) = (
        ((bounds[2].max(0) as u32) / m.tw).min(m.cols.saturating_sub(1)),
        ((bounds[3].max(0) as u32) / m.th).min(m.rows.saturating_sub(1)),
    );
    let mut touched = Vec::new();
    for r in r0..=r1 {
        for c in c0..=c1 {
            touched.push((r * m.cols + c) as usize);
        }
    }
    if !m.learn(&mut px, cw, ch, &touched) {
        return None;
    }
    Some(px)
}

/// Called once the stroke's step is in place: the tilemaps kept for undo.
pub fn stroke_done(s: &mut State) {
    remember(s);
}

/// The pen on a tilemap layer while placing tiles: the tile (flipped as set) put in the
/// cell under it; a drag places along the way, and is one step when it ends.
pub fn place(e: &mut Engine, s: &mut State, phase: super::Phase, x: f32, y: f32) -> bool {
    let id = e.painter.active_layer();
    let Some(mi) = map_of(s, id) else {
        return false;
    };
    let (cw, ch) = (e.painter.width(), e.painter.height());
    if phase == super::Phase::Down {
        s.sprite.drag = Some((id, e.painter.layer_rgba(id)));
    }
    let tile = s.sprite.tile;
    let flags = s.sprite.flags & FLAGS;
    let m = &mut s.sprite.maps[mi];
    if (tile as usize) < m.tiles.len()
        && let Some(i) = m.cell_at(x, y)
    {
        let v = (tile + 1) | flags;
        if m.cells[i] != v {
            m.cells[i] = v;
            let px = m.cell_pixels(i);
            let (c, r) = (i as u32 % m.cols, i as u32 / m.cols);
            e.painter.replace_layer_box(
                id,
                (c * m.tw) as i32,
                (r * m.th) as i32,
                m.tw as usize,
                m.th as usize,
                &px,
                false,
            );
        }
    }
    if phase == super::Phase::Up
        && let Some((layer, before)) = s.sprite.drag.take()
    {
        let after = e.painter.layer_rgba(layer);
        if after != before && after.len() == (cw * ch * 4) as usize {
            // (one step: back to before, then the whole drag)
            e.painter.replace_layer_rgba(layer, &before, false);
            if e.painter.replace_layer_rgba(layer, &after, true) {
                s.tooling.history_done += 1;
                s.project.unsaved = true;
                super::frames::adopt(e, s, layer);
                remember(s);
            }
        }
    }
    true
}

/// A new tilemap layer, `size` px tiles, over the canvas; it's made the active layer.
fn new_tilemap(e: &mut Engine, s: &mut State, size: u32) {
    let n = s.sprite.maps.len() + 1;
    let id = e.painter.add_layer(&format!("Tilemap {n}"));
    if id == 0 {
        s.project.note = "No more layers can be added.".into();
        return;
    }
    super::tools::colour::activate(e, s, id);
    super::frames::sync(e, s);
    // (one map all cut long: a static layer)
    if let Some(t) = s.sheet.tracks.iter_mut().find(|t| t.layer == id) {
        t.kind = 'S';
    }
    let (w, h) = (e.painter.width(), e.painter.height());
    s.sprite.maps.push(TileMap::new(id, size, (w, h)));
    s.sprite.tile = 0;
    s.sprite.flags = 0;
    s.sprite.tab = 2;
    s.project.unsaved = true;
    s.project.note = format!(
        "Tilemap {n}: paint a {size} × {size} cell with the pixel pencil to make a tile, then turn on Place tiles to stamp it."
    );
    remember(s);
}

/// The card's actions. Whether `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        s.sprite.open = true;
        return true;
    }
    let Some(op) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let (k, rest) = op.split_once(' ').unwrap_or((op, ""));
    let nums: Vec<i64> = rest
        .split_whitespace()
        .map_while(|w| w.parse().ok())
        .collect();
    let at = |i: usize| nums.get(i).copied().unwrap_or(0).max(0) as u32;
    let last = s.frames.saturating_sub(1);
    match k {
        "close" => s.sprite.open = false,
        "tag" => {
            let words: Vec<&str> = rest.split_whitespace().collect();
            let name = words.get(2..).map(|w| w.join(" ")).unwrap_or_default();
            let (a, b) = (at(0).min(last), at(1).min(last));
            let n = s.sprite.tags.len() + 1;
            s.sprite.tags.push(Tag {
                name: if name.trim().is_empty() {
                    format!("Tag {n}")
                } else {
                    name.chars().take(60).collect()
                },
                from: a.min(b),
                to: a.max(b),
                dir: 0,
            });
        }
        "tag-dir" => {
            if let Some(t) = s.sprite.tags.get_mut(at(0) as usize) {
                t.dir = (at(1) as u8).min(2);
            }
        }
        "tag-del" => {
            let i = at(0) as usize;
            if i < s.sprite.tags.len() {
                s.sprite.tags.remove(i);
            }
        }
        "slice" => {
            let (w, h) = (e.painter.width(), e.painter.height());
            let r = match s.tooling.selection {
                Some(b) => {
                    let x0 = b[0].min(b[2]).floor().clamp(0.0, w as f32) as u32;
                    let y0 = b[1].min(b[3]).floor().clamp(0.0, h as f32) as u32;
                    let x1 = b[0].max(b[2]).ceil().clamp(0.0, w as f32) as u32;
                    let y1 = b[1].max(b[3]).ceil().clamp(0.0, h as f32) as u32;
                    [x0, y0, (x1 - x0).max(1), (y1 - y0).max(1)]
                }
                None => [0, 0, w, h],
            };
            let n = s.sprite.slices.len() + 1;
            let name = rest.trim();
            s.sprite.slices.push(Slice {
                name: if name.is_empty() {
                    format!("Slice {n}")
                } else {
                    name.chars().take(60).collect()
                },
                rect: r,
                nine: None,
            });
        }
        "nine" => {
            if let Some(sl) = s.sprite.slices.get_mut(at(0) as usize) {
                let [_, _, w, h] = sl.rect;
                let (l, t, r, b) = (at(1), at(2), at(3), at(4));
                sl.nine = (l + r < w && t + b < h && (l, t, r, b) != (0, 0, 0, 0))
                    .then(|| [l, t, w - l - r, h - t - b]);
            }
        }
        "slice-del" => {
            let i = at(0) as usize;
            if i < s.sprite.slices.len() {
                s.sprite.slices.remove(i);
            }
        }
        "tilemap" => {
            let size = at(0);
            new_tilemap(e, s, if size == 0 { 16 } else { size });
            return true;
        }
        "tile" => s.sprite.tile = at(0),
        "flip" => {
            let f = s.sprite.flags;
            s.sprite.flags = match rest.trim() {
                "x" => f ^ FLIP_X,
                "y" => f ^ FLIP_Y,
                _ => {
                    let id = e.painter.active_layer();
                    match map_of(s, id).map(|i| &s.sprite.maps[i]) {
                        Some(m) if m.tw == m.th => turned(f, m.tw),
                        _ => f,
                    }
                }
            };
            return true;
        }
        "place" => {
            s.sprite.placing = rest.trim() == "on";
            return true;
        }
        _ => return true,
    }
    s.project.unsaved = true;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map_with_tile() -> TileMap {
        let mut m = TileMap::new(1, 2, (4, 2));
        // a 2 × 2 tile: red, green / blue, white
        m.tiles.push(vec![
            255, 0, 0, 255, 0, 255, 0, 255, //
            0, 0, 255, 255, 255, 255, 255, 255,
        ]);
        m
    }

    #[test]
    fn flips_read_the_tile_from_the_other_side() {
        assert_eq!(tile_xy(0, 0, 2, 2, 0), (0, 0));
        assert_eq!(tile_xy(0, 0, 2, 2, FLIP_X), (1, 0));
        assert_eq!(tile_xy(0, 0, 2, 2, FLIP_Y), (0, 1));
        assert_eq!(tile_xy(1, 0, 2, 2, FLIP_D), (0, 1));
    }

    #[test]
    fn four_turns_come_back_round() {
        let mut f = 0;
        let mut seen = Vec::new();
        for _ in 0..4 {
            f = turned(f, 4);
            seen.push(f);
        }
        assert_eq!(f, 0, "{seen:x?}");
        // (each quarter turn is different)
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), 4);
        // a quarter turn clockwise: the tile's top-left shows at the top-right
        let q = turned(0, 2);
        assert_eq!(tile_xy(1, 0, 2, 2, q), (0, 0));
    }

    #[test]
    fn editing_one_cell_changes_every_use_of_its_tile() {
        let mut m = map_with_tile();
        m.cells = vec![1, 1 | FLIP_X];
        let (cw, ch) = (4, 2);
        let mut layer = vec![0u8; 4 * 2 * 4];
        m.draw_cell(&mut layer, cw, ch, 0);
        m.draw_cell(&mut layer, cw, ch, 1);
        // the second cell is the tile flipped: its top-left is the tile's top-right (green)
        assert_eq!(&layer[8..12], &[0, 255, 0, 255]);
        // paint the first cell's top-left yellow, as the pencil would
        layer[0..4].copy_from_slice(&[255, 255, 0, 255]);
        assert!(m.learn(&mut layer, cw, ch, &[0]));
        assert_eq!(&m.tiles[0][0..4], &[255, 255, 0, 255]);
        // the flipped cell shows it at its top-right
        let o = 12;
        assert_eq!(&layer[o..o + 4], &[255, 255, 0, 255]);
    }

    #[test]
    fn painting_an_empty_cell_makes_a_tile() {
        let mut m = map_with_tile();
        let (cw, ch) = (4, 2);
        let mut layer = vec![0u8; 4 * 2 * 4];
        let o = ((cw + 3) * 4) as usize;
        layer[o..o + 4].copy_from_slice(&[9, 9, 9, 255]);
        assert!(m.learn(&mut layer, cw, ch, &[1]));
        assert_eq!(m.tiles.len(), 2);
        assert_eq!(m.cells[1], 2);
        assert_eq!(m.uses(1), 1);
        // (nothing painted: nothing made)
        assert!(!m.learn(&mut layer, cw, ch, &[0]));
    }

    #[test]
    fn tags_and_slices_go_in_the_sheet_json_as_aseprite_writes_them() {
        let sp = Sprite {
            tags: vec![
                Tag {
                    name: "idle".into(),
                    from: 0,
                    to: 3,
                    dir: 0,
                },
                Tag {
                    name: "run".into(),
                    from: 4,
                    to: 9,
                    dir: 2,
                },
            ],
            slices: vec![Slice {
                name: "button".into(),
                rect: [2, 3, 20, 10],
                nine: Some([4, 3, 12, 4]),
            }],
            ..Default::default()
        };
        let tags = frame_tags(&sp, "hero", 10);
        assert_eq!(tags[1]["name"], "run");
        assert_eq!(tags[1]["direction"], "pingpong");
        assert_eq!(tags[1]["to"], 9);
        let sl = slices_json(&sp, 2);
        assert_eq!(sl[0]["keys"][0]["bounds"]["w"], 40);
        assert_eq!(sl[0]["keys"][0]["center"]["x"], 8);
        // (no tags: the whole cut, as before)
        let one = frame_tags(&Sprite::default(), "hero", 10);
        assert_eq!(one[0]["to"], 9);
    }

    #[test]
    fn kept_with_the_project() {
        let mut m = map_with_tile();
        m.cells = vec![1, 1 | FLIP_Y];
        let sp = Sprite {
            tags: vec![Tag::default()],
            maps: vec![m.clone()],
            ..Default::default()
        };
        let v = to_json(&sp, |id| Some(id + 100)).expect("saved");
        assert_eq!(v["tilemaps"][0]["layer"], 101);
        let back = from_json(Some(&v), None, |f| Some(f - 100));
        assert_eq!(back.maps, vec![m]);
        assert_eq!(back.tags, sp.tags);
        assert!(to_json(&Sprite::default(), Some).is_none());
    }

    #[test]
    fn aseprite_slices_come_in() {
        let a = json!([{ "name": "hit", "keys": [[0, [1, 2, 3, 4]]] }]);
        let sp = from_json(None, Some(&a), Some);
        assert_eq!(sp.slices[0].rect, [1, 2, 3, 4]);
    }

    #[test]
    fn a_tiled_map_names_its_tileset() {
        let mut m = map_with_tile();
        m.cells = vec![1, 0];
        let v = m.tiled_json("Ground", "hero-tiles-1.png");
        assert_eq!(v["tilesets"][0]["image"], "hero-tiles-1.png");
        assert_eq!(v["layers"][0]["data"][0], 1);
        assert_eq!(v["tilewidth"], 2);
    }
}
